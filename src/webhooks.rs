//! Publication webhooks. A change to a page's live content records a delivery
//! row in the same locked transaction, so an event exists exactly when its
//! change commits. `AppState::deliver_webhooks` then signs and POSTs each row
//! with no transaction open, retrying failures with backoff. Rows stay in
//! `webhook_deliveries` for 30 days as the admin's delivery log.
use std::{collections::BTreeSet, sync::Arc, time::Duration};

use axum::{Extension, extract::State, http::header};
use hmac::{Hmac, Mac};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::Notify;

use crate::{
    AppState, ItemId, Json, PageId, Result, auth, cache,
    db::{Locked, db_error, json, parse},
    schedule::now,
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
    target: Option<Arc<Target>>,
    wake: Arc<Notify>,
}

struct Target {
    url: url::Url,
    secret: Vec<u8>,
    client: reqwest::Client,
}

impl Webhooks {
    /// Both values or neither: an http(s) URL, and a secret of at least 32
    /// non-whitespace ASCII bytes. Missing or empty values disable webhooks.
    /// When enabled, installs ring as the process's rustls provider unless one
    /// is already installed, so any host that delivers has TLS.
    pub fn new(url: Option<String>, secret: Option<String>) -> std::result::Result<Self, String> {
        let (url, secret) = match (
            url.filter(|v| !v.is_empty()),
            secret.filter(|v| !v.is_empty()),
        ) {
            (None, None) => return Ok(Self::default()),
            (Some(url), Some(secret)) => (url, secret),
            _ => {
                return Err(
                    "set both BADDIE_WEBHOOK_URL and BADDIE_WEBHOOK_SECRET, or neither".into(),
                );
            }
        };
        let url = url::Url::parse(&url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
            .ok_or("BADDIE_WEBHOOK_URL must be an http or https URL")?;
        if secret.len() < 32 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(
                "BADDIE_WEBHOOK_SECRET must contain at least 32 non-whitespace ASCII bytes".into(),
            );
        }
        // The client takes TLS from the process-wide provider. Install ring here,
        // not only with a cloud media store, so it exists before delivery starts.
        // An error means a provider is already installed, which is fine.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("could not create the webhook client: {e}"))?;
        Ok(Self {
            target: Some(Arc::new(Target {
                url,
                secret: secret.into_bytes(),
                client,
            })),
            wake: Arc::default(),
        })
    }

    /// Records `event` for delivery when webhooks are configured. Call it in the
    /// transaction that changes the live content.
    pub(crate) fn enqueue(&self, db: &mut Locked<'_>, event: Event) -> Result<()> {
        if self.target.is_none() {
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
            "INSERT INTO webhook_deliveries(id,created_at,body,attempts,next_attempt_at) VALUES(?,?,?,0,?)",
            (id, occurred_at, body, occurred_at),
        )
        .map_err(db_error)
    }

    /// Starts a delivery run now instead of at the next 15-second check.
    pub(crate) fn wake(&self) {
        if self.target.is_some() {
            self.wake.notify_one();
        }
    }
}

/// What changed on the live site. `paths` holds every path whose response
/// changed: the published slug and aliases before and after, sorted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    /// `page.published`, `page.unpublished`, `component.unpublished`,
    /// `item.published` or `item.unpublished`.
    pub event: String,
    /// Set on page and component events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<PageId>,
    /// Set on item events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<ItemId>,
    /// The live revision, or null once unpublished.
    pub revision: Option<i64>,
    /// The live slug, or null once unpublished.
    pub slug: Option<String>,
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_id: Option<String>,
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
        }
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
            "SELECT slug FROM snapshots WHERE page_id IN ({marks}) UNION ALL SELECT slug FROM route_aliases WHERE page_id IN ({marks})"
        ),
        pages.iter().chain(pages).collect::<Vec<_>>(),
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
        "SELECT slug FROM snapshots WHERE page_id=? UNION ALL SELECT slug FROM route_aliases WHERE page_id=?",
        (page_id, page_id),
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
    /// The latest 50, newest first.
    pub deliveries: Vec<Delivery>,
}

pub(crate) async fn log(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<DeliveryLog>> {
    let url = state.webhooks.target.as_ref().map(|target| {
        let url = &target.url;
        format!("{}{}", url.origin().ascii_serialization(), url.path())
    });
    state
        .read_as(editor, move |db, access| {
            access.admin()?;
            type Row = (String, i64, Option<i64>, Option<i64>, Option<String>);
            let rows: Vec<Row> = db
                .query("SELECT body,attempts,next_attempt_at,delivered_at,error FROM webhook_deliveries ORDER BY seq DESC LIMIT 50")
                .map_err(db_error)?;
            let deliveries = rows
                .into_iter()
                .map(|(body, attempts, next_attempt_at, delivered_at, error)| {
                    Ok(Delivery {
                        payload: parse(&body)?,
                        attempts,
                        next_attempt_at,
                        delivered_at,
                        error,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(Json(DeliveryLog { url, deliveries }))
        })
        .await
}

impl Target {
    /// Signs `{timestamp}.{body}` with HMAC-SHA256 and POSTs the body.
    async fn send(&self, id: &str, body: String) -> std::result::Result<(), String> {
        let timestamp = now().to_string();
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC takes any key");
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(body.as_bytes());
        let signature: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let response = self
            .client
            .post(self.url.clone())
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-baddiecore-delivery", id)
            .header("x-baddiecore-timestamp", timestamp)
            .header("x-baddiecore-signature", format!("sha256={signature}"))
            .body(body)
            .send()
            .await
            // The URL may hold credentials, so describe the failure without it.
            .map_err(|error| {
                if error.is_timeout() {
                    "timed out".to_owned()
                } else if error.is_connect() {
                    "could not connect".to_owned()
                } else {
                    format!("request failed: {}", error.without_url())
                }
            })?;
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

    /// Sends due deliveries in the order their changes committed, stopping at
    /// the first failure, and returns how many succeeded. Each instance claims
    /// a row before sending it, so several may share a database.
    /// Database jobs here are short and lock-free; requests run between them.
    pub async fn deliver_due_webhooks(&self) -> std::result::Result<usize, String> {
        let Some(target) = self.webhooks.target.clone() else {
            return Ok(0);
        };
        let started = now();
        let due: Vec<String> = self
            .db
            .unlocked(move |db| {
                db.exec(
                    "SELECT id FROM webhook_deliveries WHERE next_attempt_at<=? ORDER BY seq LIMIT 50",
                    (started,),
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
        if self.webhooks.target.is_none() {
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
        assert!(Webhooks::new(None, Some(String::new())).is_ok());
        assert!(Webhooks::new(Some("https://app.example/hook".into()), None).is_err());
        assert!(Webhooks::new(None, secret()).is_err());
        assert!(Webhooks::new(Some("ftp://app.example/hook".into()), secret()).is_err());
        assert!(
            Webhooks::new(
                Some("https://app.example/hook".into()),
                Some("s".repeat(31))
            )
            .is_err()
        );
        assert!(Webhooks::new(Some("http://app:3000/hook".into()), secret()).is_ok());
    }

    #[test]
    fn retries_back_off_from_thirty_seconds_to_ten_minutes() {
        assert_eq!(
            (1..=8).map(backoff).collect::<Vec<_>>(),
            [30, 60, 120, 240, 480, 600, 600, 600]
        );
    }
}
