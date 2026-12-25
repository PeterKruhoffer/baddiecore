//! Webhooks: changes to live content for the site, and news of reviews for people,
//! each to its own address. A change records a delivery row in the same locked
//! transaction, so an event exists exactly when its change commits.
//! `AppState::deliver_webhooks` then signs and POSTs each row with no transaction
//! open, retrying failures with backoff. Rows stay in `webhook_deliveries` for
//! 30 days as the admin's delivery log.
use std::{collections::BTreeSet, sync::Arc, time::Duration};

use axum::{
    Extension,
    extract::{Path, State},
    http::header,
};
use hmac::{Hmac, Mac};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::Notify;

use crate::{
    AppState, ItemId, Json, PageId, Result, auth, cache,
    db::{Locked, db_error, json, parse, require_page},
    history, path_id,
    schedule::now,
    workflow::member_name,
};

/// How long a failing delivery is retried: an app that is down over a weekend still hears
/// which pages it must no longer show.
const RETRY_SECONDS: i64 = 3 * 24 * 60 * 60;
/// How long an instance owns a delivery it is sending; longer than the request timeout.
const CLAIM_SECONDS: i64 = 60;
const TIMEOUT: Duration = Duration::from_secs(10);
const KEEP_SECONDS: i64 = 30 * 24 * 60 * 60;

#[derive(Clone, Default)]
pub struct Webhooks {
    /// Hears about changes to live content, so that a site can refresh itself.
    site: Option<Arc<Target>>,
    /// Hears about submissions and decisions, so that a chat can show them.
    reviews: Option<Arc<Target>>,
    wake: Arc<Notify>,
}

struct Target {
    url: url::Url,
    /// A review address may do without, because chats give each channel a secret address.
    secret: Option<Vec<u8>>,
    client: reqwest::Client,
}

impl Target {
    /// The address without credentials or query, which may hold secrets.
    fn shown(&self) -> String {
        format!(
            "{}{}",
            self.url.origin().ascii_serialization(),
            self.url.path()
        )
    }
}

fn web_url(name: &str, value: &str) -> std::result::Result<url::Url, String> {
    url::Url::parse(value)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        .ok_or(format!("{name} must be an http or https URL"))
}

impl Webhooks {
    /// `url` hears about live content and needs `secret`: at least 32 non-whitespace
    /// ASCII bytes. `review_url` hears about reviews, signed when there is a secret.
    /// Both are http(s) URLs. Missing or empty values disable them.
    /// When enabled, installs ring as the process's rustls provider unless one
    /// is already installed, so any host that delivers has TLS.
    pub fn new(
        url: Option<String>,
        secret: Option<String>,
        review_url: Option<String>,
    ) -> std::result::Result<Self, String> {
        let [url, secret, review_url] =
            [url, secret, review_url].map(|value| value.filter(|v| !v.is_empty()));
        match (&url, &secret, &review_url) {
            (None, None, None) => return Ok(Self::default()),
            (Some(_), None, _) | (None, Some(_), None) => {
                return Err(
                    "set both BADDIE_WEBHOOK_URL and BADDIE_WEBHOOK_SECRET, or neither".into(),
                );
            }
            _ => {}
        }
        let url = url
            .map(|url| web_url("BADDIE_WEBHOOK_URL", &url))
            .transpose()?;
        let review_url = review_url
            .map(|url| web_url("BADDIE_REVIEW_WEBHOOK_URL", &url))
            .transpose()?;
        if secret.as_ref().is_some_and(|secret| {
            secret.len() < 32 || !secret.bytes().all(|b| b.is_ascii_graphic())
        }) {
            return Err(
                "BADDIE_WEBHOOK_SECRET must contain at least 32 non-whitespace ASCII bytes".into(),
            );
        }
        let client = http_client(reqwest::redirect::Policy::none())
            .map_err(|e| format!("could not create the webhook client: {e}"))?;
        let target = |url| {
            Arc::new(Target {
                url,
                secret: secret.clone().map(String::into_bytes),
                client: client.clone(),
            })
        };
        Ok(Self {
            site: url.map(target),
            reviews: review_url.map(target),
            wake: Arc::default(),
        })
    }

    /// Records `event` for delivery when its address is configured. Call it in the
    /// transaction that changes the live content or the review.
    pub(crate) fn enqueue(&self, db: &mut Locked<'_>, event: Event) -> Result<()> {
        let review = event.review.is_some();
        if (if review { &self.reviews } else { &self.site }).is_none() {
            return Ok(());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let occurred_at = now();
        let body = json(&Payload {
            id: id.clone(),
            occurred_at,
            event,
        })?;
        db.exec_drop(
            "INSERT INTO webhook_deliveries(id,created_at,body,attempts,next_attempt_at,review) VALUES(?,?,?,0,?,?)",
            (id, occurred_at, body, occurred_at, review),
        )
        .map_err(db_error)
    }

    /// Starts a delivery run now instead of at the next 15-second check.
    pub(crate) fn wake(&self) {
        if self.is_on() {
            self.wake.notify_one();
        }
    }

    fn is_on(&self) -> bool {
        self.site.is_some() || self.reviews.is_some()
    }
}

/// A client for requests to the connected site, which has to answer within `TIMEOUT`.
pub(crate) fn http_client(
    redirects: reqwest::redirect::Policy,
) -> reqwest::Result<reqwest::Client> {
    // The client takes TLS from the process-wide provider. Install ring here,
    // not only with a cloud media store, so it exists before the first request.
    // An error means a provider is already installed, which is fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(redirects)
        .build()
}

/// Why the site gave no answer, without its URL, which may hold credentials.
pub(crate) fn no_answer(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".to_owned()
    } else if error.is_connect() {
        "could not connect".to_owned()
    } else {
        format!("request failed: {}", error.without_url())
    }
}

/// What changed on the live site, or in a review. `paths` holds every path whose
/// response changed: the published slug and aliases before and after, sorted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    /// `page.published`, `page.unpublished`, `component.unpublished`,
    /// `item.published`, `item.unpublished`, `review.submitted`, `review.approved`
    /// or `review.changes_requested`.
    pub event: String,
    /// Set on page and component events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<PageId>,
    /// Set on item events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<ItemId>,
    /// The live revision, or null once unpublished. The submitted one of a review.
    pub revision: Option<i64>,
    /// The live slug, or null once unpublished. The submitted one of a page's review.
    pub slug: Option<String>,
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_id: Option<String>,
    /// Set on review events.
    #[serde(flatten)]
    pub review: Option<ReviewNews>,
}

impl Event {
    pub(crate) fn new(event: &str, page_id: &PageId, paths: Vec<String>) -> Self {
        let mut paths = paths;
        paths.sort();
        paths.dedup();
        Self {
            event: event.into(),
            page_id: Some(page_id.clone()),
            item_id: None,
            revision: None,
            slug: None,
            paths,
            component_id: None,
            review: None,
        }
    }

    /// `paths` are those of the live pages that show the item. Listings and
    /// layouts that fetch it themselves are unknown to the CMS.
    pub(crate) fn item(event: &str, item_id: &ItemId, mut paths: Vec<String>) -> Self {
        paths.sort();
        paths.dedup();
        Self {
            event: event.into(),
            page_id: None,
            item_id: Some(item_id.clone()),
            revision: None,
            slug: None,
            paths,
            component_id: None,
            review: None,
        }
    }
}

/// A submission or a decision, for people to read. The body is also a message that
/// Microsoft Teams posts as it is, and `text` is what Slack and Mattermost show.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewNews {
    /// The page's title or the item's name.
    pub title: String,
    /// The member who submitted or decided.
    pub by: String,
    pub submitted_by: String,
    /// The message of a submission or the feedback of a decision.
    pub message: String,
    /// When an approved or submitted page goes live, in Unix seconds, if not at once.
    pub publish_at: Option<i64>,
    pub text: String,
    /// Always `message`, which Teams requires.
    pub r#type: String,
    pub attachments: serde_json::Value,
}

/// The most characters of a message to pass on. Teams refuses bodies above 28 KB.
const MESSAGE_CHARS: usize = 2000;

/// A submission or decision to tell people about.
pub(crate) struct News<'a> {
    pub event: &'a history::Event,
    pub title: &'a str,
    pub revision: i64,
    /// IDs of the member who submitted or decided, and of the one who submitted.
    pub by: &'a str,
    pub submitted_by: &'a str,
    /// The message or the feedback.
    pub message: &'a str,
    pub publish_at: Option<i64>,
    /// The CMS's public address, when it is known.
    pub origin: Option<&'a str>,
}

impl Webhooks {
    /// Records news of a review. `about` names the page or item it is on.
    pub(crate) fn tell(&self, db: &mut Locked<'_>, about: Event, news: News<'_>) -> Result<()> {
        if self.reviews.is_none() {
            return Ok(());
        }
        let by = member_name(db, news.by)?;
        let title = news.title;
        let from = if news.by == news.submitted_by {
            String::new()
        } else {
            format!(" from {}", member_name(db, news.submitted_by)?)
        };
        let (event, sentence) = match news.event {
            history::Event::Submitted => (
                "review.submitted",
                format!("{by} submitted “{title}” for review."),
            ),
            history::Event::Approved if news.publish_at.is_some() => (
                "review.approved",
                format!(
                    "{by} approved “{title}”{from}. It goes live at the time that was asked for."
                ),
            ),
            history::Event::Approved => (
                "review.approved",
                format!("{by} approved “{title}”{from}. It is live now."),
            ),
            _ => (
                "review.changes_requested",
                format!("{by} asked for changes to “{title}”{from}."),
            ),
        };
        let mut message = news.message.trim().to_owned();
        if let Some((end, _)) = message.char_indices().nth(MESSAGE_CHARS) {
            message.truncate(end);
            message.push('…');
        }
        let admin = news.origin.map(|origin| format!("{origin}/admin"));
        let block = |text: &str, weight: &str| serde_json::json!({"type": "TextBlock", "text": text, "weight": weight, "wrap": true});
        let mut body = vec![block(&sentence, "Bolder")];
        if !message.is_empty() {
            body.push(block(&message, "Default"));
        }
        let actions: Vec<_> = admin
            .iter()
            .map(|url| serde_json::json!({"type": "Action.OpenUrl", "title": "Open Baddiecore", "url": url}))
            .collect();
        let text = [
            Some(sentence),
            (!message.is_empty()).then(|| message.clone()),
            admin,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
        let review = ReviewNews {
            title: title.into(),
            by: news.by.into(),
            submitted_by: news.submitted_by.into(),
            message,
            publish_at: news.publish_at,
            text,
            r#type: "message".into(),
            attachments: serde_json::json!([{
                "contentType": "application/vnd.microsoft.card.adaptive",
                "contentUrl": null,
                "content": {
                    "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                    "type": "AdaptiveCard",
                    "version": "1.2",
                    "body": body,
                    "actions": actions,
                },
            }]),
        };
        self.enqueue(
            db,
            Event {
                event: event.into(),
                revision: Some(news.revision),
                review: Some(review),
                ..about
            },
        )
    }
}

/// The published slugs and aliases that currently serve `pages`.
pub(crate) fn paths_of(db: &mut impl Queryable, pages: &BTreeSet<String>) -> Result<Vec<String>> {
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; pages.len()].join(",");
    db.exec(
        format!(
            "SELECT slug FROM snapshots WHERE page_id IN ({marks}) UNION ALL SELECT slug FROM member_snapshots WHERE page_id IN ({marks}) UNION ALL SELECT slug FROM route_aliases WHERE page_id IN ({marks})"
        ),
        pages.iter().chain(pages).chain(pages).collect::<Vec<_>>(),
    )
    .map_err(db_error)
}

/// The JSON body of each POST.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payload {
    /// Stays the same across retries; deduplicate on it.
    pub id: String,
    /// Unix seconds.
    pub occurred_at: i64,
    #[serde(flatten)]
    pub event: Event,
}

/// The published slug and aliases that currently serve the page.
pub(crate) fn live_paths(db: &mut impl Queryable, page_id: &PageId) -> Result<Vec<String>> {
    db.exec(
        "SELECT slug FROM snapshots WHERE page_id=? UNION ALL SELECT slug FROM member_snapshots WHERE page_id=? UNION ALL SELECT slug FROM route_aliases WHERE page_id=?",
        (page_id, page_id, page_id),
    )
    .map_err(db_error)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub payload: Payload,
    pub attempts: i64,
    /// Unix seconds; null once delivered or failed for good.
    pub next_attempt_at: Option<i64>,
    pub delivered_at: Option<i64>,
    /// Why the latest attempt failed.
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeliveryLog {
    /// The configured URL without credentials or query, or null when webhooks are off.
    pub url: Option<String>,
    /// The server that hears about reviews, without the rest of its address.
    #[serde(default)]
    pub review_url: Option<String>,
    /// The latest 50, newest first.
    pub deliveries: Vec<Delivery>,
}

type DeliveryRow = (String, i64, Option<i64>, Option<i64>, Option<String>);

impl Delivery {
    fn from_row(
        (body, attempts, next_attempt_at, delivered_at, error): DeliveryRow,
    ) -> Result<Self> {
        Ok(Self {
            payload: parse(&body)?,
            attempts,
            next_attempt_at,
            delivered_at,
            error,
        })
    }
}

/// Whether the connected site has heard about a page's latest live change.
#[derive(Debug, Serialize, Deserialize)]
pub struct PageDelivery {
    /// Whether webhooks are on. Without them the CMS tells the site nothing.
    pub enabled: bool,
    pub delivery: Option<Delivery>,
}

/// The latest delivery about one page, for every member who can edit it.
pub(crate) async fn of_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Path(id): Path<String>,
) -> Result<Json<PageDelivery>> {
    let enabled = state.webhooks.site.is_some();
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let row: Option<DeliveryRow> = db
                .exec_first(
                    "SELECT body,attempts,next_attempt_at,delivered_at,error FROM webhook_deliveries WHERE page_id=? AND NOT review ORDER BY seq DESC LIMIT 1",
                    (&page.id,),
                )
                .map_err(db_error)?;
            let delivery = row.map(Delivery::from_row).transpose()?;
            Ok(Json(PageDelivery { enabled, delivery }))
        })
        .await
}

pub(crate) async fn log(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<DeliveryLog>> {
    let url = state.webhooks.site.as_ref().map(|site| site.shown());
    // The path of a chat address is often all it takes to post there.
    let review_url =
        (state.webhooks.reviews.as_ref()).map(|chat| chat.url.origin().ascii_serialization());
    state
        .read_as(editor, move |db, access| {
            access.admin()?;
            let rows: Vec<DeliveryRow> = db
                .query("SELECT body,attempts,next_attempt_at,delivered_at,error FROM webhook_deliveries ORDER BY seq DESC LIMIT 50")
                .map_err(db_error)?;
            let deliveries = rows
                .into_iter()
                .map(Delivery::from_row)
                .collect::<Result<_>>()?;
            Ok(Json(DeliveryLog {
                url,
                review_url,
                deliveries,
            }))
        })
        .await
}

impl Target {
    /// POSTs the body, with an HMAC-SHA256 signature of `{timestamp}.{body}`.
    async fn send(&self, id: &str, body: String) -> std::result::Result<(), String> {
        let timestamp = now().to_string();
        let mut request = self
            .client
            .post(self.url.clone())
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-baddiecore-delivery", id)
            .header("x-baddiecore-timestamp", &timestamp);
        if let Some(secret) = &self.secret {
            let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC takes any key");
            mac.update(timestamp.as_bytes());
            mac.update(b".");
            mac.update(body.as_bytes());
            let signature: String = mac
                .finalize()
                .into_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            request = request.header("x-baddiecore-signature", format!("sha256={signature}"));
        }
        let response = request.body(body).send().await.map_err(no_answer)?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("HTTP {}", status.as_u16()))
        }
    }
}

/// Seconds to wait after the given failed attempt: 30 s, doubling, at most ten minutes,
/// which is also how far behind an app can be once it is back.
fn backoff(attempts: i64) -> i64 {
    (15 << attempts.clamp(1, 6)).min(600)
}

impl AppState {
    pub fn with_webhooks(mut self, webhooks: Webhooks) -> Self {
        self.webhooks = webhooks;
        self
    }

    /// Sends each address its due deliveries in the order their changes committed,
    /// stopping at the first failure, and returns how many succeeded. Each instance claims
    /// a row before sending it, so several may share a database.
    /// Database jobs here are short and lock-free; requests run between them.
    pub async fn deliver_due_webhooks(&self) -> std::result::Result<usize, String> {
        // One address being down or slow never holds back the other.
        let (site, reviews) = tokio::join!(
            self.deliver_due_to(&self.webhooks.site, false),
            self.deliver_due_to(&self.webhooks.reviews, true)
        );
        Ok(site? + reviews?)
    }

    async fn deliver_due_to(
        &self,
        target: &Option<Arc<Target>>,
        review: bool,
    ) -> std::result::Result<usize, String> {
        let Some(target) = target else {
            return Ok(0);
        };
        let started = now();
        let due: Vec<String> = self
            .db
            .unlocked(move |db| {
                db.exec(
                    "SELECT id FROM webhook_deliveries WHERE next_attempt_at<=? AND review=? ORDER BY seq LIMIT 50",
                    (started, review),
                )
                .map_err(db_error)
            })
            .await
            .map_err(|e| e.1)?;
        if !due.is_empty() {
            // This run may find a delivery the moment its change commits. The receiver may
            // read the content at once, from a server that still trusts the old version.
            tokio::time::sleep(cache::VERSION_AGE).await;
        }
        let mut delivered = 0;
        for id in due {
            let claim = id.clone();
            let claimed: Option<(String, i64, i64)> = self
                .db
                .unlocked(move |db| {
                    let now = now();
                    db.exec_drop(
                        "UPDATE webhook_deliveries SET attempts=attempts+1, next_attempt_at=? WHERE id=? AND next_attempt_at<=?",
                        (now + CLAIM_SECONDS, &claim, now),
                    )
                    .map_err(db_error)?;
                    if db.affected_rows() == 0 {
                        return Ok(None);
                    }
                    db.exec_first(
                        "SELECT body,attempts,created_at FROM webhook_deliveries WHERE id=?",
                        (&claim,),
                    )
                    .map_err(db_error)
                })
                .await
                .map_err(|e| e.1)?;
            let Some((body, attempts, created_at)) = claimed else {
                continue;
            };
            let result = target.send(&id, body).await;
            let finished = now();
            let (next, delivered_at, error) = match result {
                Ok(()) => {
                    delivered += 1;
                    (None, Some(finished), None)
                }
                Err(error) => {
                    eprintln!("webhook delivery {id} attempt {attempts} failed: {error}");
                    let next = (finished - created_at < RETRY_SECONDS)
                        .then(|| finished + backoff(attempts));
                    (next, None, Some(error))
                }
            };
            let failed = error.is_some();
            self.db
                .unlocked(move |db| {
                    db.exec_drop(
                        "UPDATE webhook_deliveries SET next_attempt_at=?, delivered_at=?, error=? WHERE id=?",
                        (next, delivered_at, error, id),
                    )
                    .map_err(db_error)
                })
                .await
                .map_err(|e| e.1)?;
            // The endpoint is likely down; later deliveries wait for the next run.
            if failed {
                break;
            }
        }
        self.db
            .unlocked(move |db| {
                db.exec_drop(
                    "DELETE FROM webhook_deliveries WHERE next_attempt_at IS NULL AND created_at<?",
                    (started - KEEP_SECONDS,),
                )
                .map_err(db_error)
            })
            .await
            .map_err(|e| e.1)?;
        Ok(delivered)
    }

    /// Calls `deliver_due_webhooks` after each editorial write and at least
    /// every 15 seconds. Returns at once when webhooks are off. Servers spawn
    /// this once alongside the router.
    pub async fn deliver_webhooks(self) {
        if !self.webhooks.is_on() {
            return;
        }
        loop {
            match self.deliver_due_webhooks().await {
                // One run sends at most 50, so there may be more.
                Ok(1..) => continue,
                Ok(0) => {}
                Err(error) => eprintln!("webhook delivery failed: {error}"),
            }
            tokio::select! {
                _ = self.webhooks.wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(15)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_needs_both_values_a_web_url_and_a_strong_secret() {
        // Building the client also proves `new` installs a TLS provider: without
        // one, reqwest's rustls-no-provider build panics.
        let secret = || Some("s".repeat(32));
        let hook = || Some("https://app.example/hook".to_owned());
        assert!(Webhooks::new(None, Some(String::new()), None).is_ok());
        assert!(Webhooks::new(hook(), None, None).is_err());
        assert!(Webhooks::new(hook(), None, hook()).is_err());
        assert!(Webhooks::new(None, secret(), None).is_err());
        assert!(Webhooks::new(Some("ftp://app.example/hook".into()), secret(), None).is_err());
        // Reviews may go to a chat alone, whose address is its own secret.
        assert!(Webhooks::new(None, None, hook()).is_ok());
        assert!(Webhooks::new(None, secret(), hook()).is_ok());
        assert!(Webhooks::new(None, None, Some("teams".into())).is_err());
        assert!(Webhooks::new(hook(), Some("s".repeat(31)), None).is_err());
        assert!(Webhooks::new(Some("http://app:3000/hook".into()), secret(), None).is_ok());
    }

    #[test]
    fn retries_back_off_from_thirty_seconds_to_ten_minutes() {
        assert_eq!(
            (1..=8).map(backoff).collect::<Vec<_>>(),
            [30, 60, 120, 240, 480, 600, 600, 600]
        );
    }
}
