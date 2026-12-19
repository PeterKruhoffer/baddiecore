//! Server-to-server published content, draft preview and external component registration.

use axum::{
    Extension, Router,
    extract::{Path, Query, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use mysql::{AccessMode, IsolationLevel, TxOpts, prelude::Queryable};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{
    ApiError, AppState, Component, Content, Fields, Json, PageId, Renderer, Result, SitePath,
    TemplateId, auth,
    db::{db_error, json, parse, require_page},
    definitions::{SchemaChange, validate_component, validate_schema_change},
    pages::{content, links},
    path_id,
    schedule::now,
    workflow::current_content,
};

/// How long a preview token stays valid.
const PREVIEW_SECONDS: i64 = 60 * 60;

#[derive(Clone, Default)]
pub struct ApiKeys {
    content: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    /// The consuming app's preview route; see `with_preview_url`.
    preview_url: Option<url::Url>,
}

impl ApiKeys {
    /// Each configured key must contain at least 32 non-whitespace ASCII bytes.
    /// Use independent random secrets. Empty values disable that capability.
    pub fn new(
        content: Option<String>,
        components: Option<String>,
    ) -> std::result::Result<Self, String> {
        fn hash(key: Option<String>) -> std::result::Result<Option<[u8; 32]>, String> {
            match key.filter(|key| !key.is_empty()) {
                None => Ok(None),
                Some(key) if key.len() >= 32 && key.bytes().all(|b| b.is_ascii_graphic()) => {
                    Ok(Some(Sha256::digest(key.as_bytes()).into()))
                }
                Some(_) => Err(
                    "headless API keys must contain at least 32 non-whitespace ASCII bytes".into(),
                ),
            }
        }
        let keys = Self {
            content: hash(content)?,
            components: hash(components)?,
            preview_url: None,
        };
        if keys.content.is_some() && keys.content == keys.components {
            return Err("headless content and component keys must be different".into());
        }
        Ok(keys)
    }

    /// Sets the consuming app's preview route, an http(s) URL. Preview links
    /// open it with `token` and `slug` query parameters added. Requires the
    /// content key, which the app uses to fetch the draft.
    pub fn with_preview_url(mut self, url: Option<String>) -> std::result::Result<Self, String> {
        self.preview_url = match url.filter(|url| !url.is_empty()) {
            None => None,
            Some(_) if self.content.is_none() => {
                return Err("BADDIE_PREVIEW_URL requires BADDIE_CONTENT_API_KEY".into());
            }
            Some(url) => Some(
                url::Url::parse(&url)
                    .ok()
                    .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
                    .ok_or("BADDIE_PREVIEW_URL must be an http or https URL")?,
            ),
        };
        Ok(self)
    }

    /// Whether the admin can frame the app's preview route as its editing canvas.
    pub(crate) fn has_preview_url(&self) -> bool {
        self.preview_url.is_some()
    }

    /// HMAC-SHA256 of the page ID and expiry, keyed by the content key's digest,
    /// so rotating the content key revokes every preview token.
    fn preview_mac(&self, page_id: &str, expires_at: i64) -> Option<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.content?).expect("HMAC takes any key");
        mac.update(format!("preview.{expires_at}.{page_id}").as_bytes());
        Some(mac)
    }

    /// `{expires_at}.{base64url page ID}.{base64url signature}`
    fn preview_token(&self, page_id: &PageId, expires_at: i64) -> Option<String> {
        let signature = self
            .preview_mac(page_id.as_str(), expires_at)?
            .finalize()
            .into_bytes();
        Some(format!(
            "{expires_at}.{}.{}",
            URL_SAFE_NO_PAD.encode(page_id.as_str()),
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// The page a valid, unexpired token names.
    fn preview_page(&self, token: &str, now: i64) -> Option<PageId> {
        let mut parts = token.split('.');
        let (expires_at, page_id, signature) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let expires_at: i64 = expires_at.parse().ok().filter(|&at| at > now)?;
        let page_id = String::from_utf8(URL_SAFE_NO_PAD.decode(page_id).ok()?).ok()?;
        self.preview_mac(&page_id, expires_at)?
            .verify_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?)
            .ok()?;
        PageId::parse(&page_id)
    }
}

impl AppState {
    pub fn with_headless_keys(mut self, keys: ApiKeys) -> Self {
        self.headless = keys;
        self
    }
}

pub(crate) fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/content", get(content))
        .route("/pages", get(pages))
        .route("/query", get(crate::query::query))
        .route("/preview", get(preview))
        .route("/components/{id}", put(register_component))
        .route_layer(middleware::from_fn_with_state(state, require_key))
}

async fn require_key(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let expected = if matches!(*request.method(), Method::GET | Method::HEAD) {
        state.headless.content
    } else {
        state.headless.components
    };
    let headers = request.headers();
    let supplied = headers
        .get(header::AUTHORIZATION)
        .filter(|_| headers.get_all(header::AUTHORIZATION).iter().count() == 1)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, key)| key);
    let authorized = expected.zip(supplied).is_some_and(|(expected, supplied)| {
        let supplied: [u8; 32] = Sha256::digest(supplied.as_bytes()).into();
        bool::from(expected.ct_eq(&supplied))
    });
    let mut response = if authorized {
        next.run(request).await
    } else {
        let mut response =
            ApiError(StatusCode::UNAUTHORIZED, "API key required".into()).into_response();
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, "Bearer".parse().unwrap());
        response
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PublishedPage {
    pub(crate) id: PageId,
    pub(crate) title: String,
    pub(crate) slug: SitePath,
    pub(crate) template_id: TemplateId,
    pub(crate) revision: i64,
    /// Page field values; missing in snapshots from before page fields.
    #[serde(default)]
    pub(crate) fields: Fields,
}

async fn pages(State(state): State<AppState>) -> Result<Json<Vec<PublishedPage>>> {
    state
        .db
        .read(|db| {
            #[derive(Deserialize)]
            struct Snapshot {
                page: PublishedPage,
            }
            // Parses each row as it arrives, so the snapshots are never all in memory.
            let pages = db
                .query_map(
                    "SELECT summary FROM snapshots ORDER BY slug",
                    |raw: String| Ok(parse::<Snapshot>(&raw)?.page),
                )
                .map_err(db_error)?
                .into_iter()
                .collect::<Result<Vec<_>>>()?;
            Ok(Json(pages))
        })
        .await
}

#[derive(Serialize)]
pub(crate) struct PreviewLink {
    token: String,
    /// Unix seconds.
    expires_at: i64,
    /// The app's preview route with `token` and `slug`, when configured.
    url: Option<String>,
}

/// Issues a preview token for a page draft the editor can read.
pub(crate) async fn issue_preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Path(id): Path<String>,
) -> Result<Json<PreviewLink>> {
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let expires_at = now() + PREVIEW_SECONDS;
            let token = keys
                .preview_token(&page.id, expires_at)
                .ok_or_else(|| ApiError::conflict("preview requires BADDIE_CONTENT_API_KEY"))?;
            let url = keys.preview_url.map(|mut url| {
                url.query_pairs_mut()
                    .append_pair("token", &token)
                    .append_pair("slug", page.slug.as_str());
                url.into()
            });
            Ok(Json(PreviewLink {
                token,
                expires_at,
                url,
            }))
        })
        .await
}

#[derive(Deserialize)]
struct PreviewQuery {
    token: String,
}

/// The page's current draft as publication would snapshot it now.
async fn preview(
    State(state): State<AppState>,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<Content>> {
    let id = state
        .headless
        .preview_page(&query.token, now())
        .ok_or_else(|| {
            ApiError(
                StatusCode::FORBIDDEN,
                "preview token is invalid or expired".into(),
            )
        })?;
    state
        .db
        .read(move |db| {
            // One consistent snapshot, so the draft and its definitions match.
            let mut tx = db
                .start_transaction(
                    TxOpts::default()
                        .set_isolation_level(Some(IsolationLevel::RepeatableRead))
                        .set_with_consistent_snapshot(true)
                        .set_access_mode(Some(AccessMode::ReadOnly)),
                )
                .map_err(db_error)?;
            let page = require_page(&mut tx, &id)?;
            let mut content = current_content(&mut tx, page)?;
            // Resolved like `/api/content`: page fields point at current publications.
            content.links = links(&mut tx, &content)?;
            Ok(Json(content))
        })
        .await
}

async fn register_component(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(item): Json<Component>,
) -> Result<(StatusCode, Json<Component>)> {
    if item.id != id.as_str()
        || id.is_empty()
        || id.len() > 200
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(ApiError::bad(
            "component id must match the path and use 1–200 letters, numbers, underscores or hyphens",
        ));
    }
    if item.renderer != Renderer::External {
        return Err(ApiError::bad(
            "headless components must use the external renderer",
        ));
    }
    validate_component(&item)?;
    state
        .db
        .run(move |db| {
            let existing: Option<String> = db
                .exec_first("SELECT data FROM components WHERE id=?", (&id,))
                .map_err(db_error)?;
            let status = if let Some(raw) = existing {
                let previous: Component = parse(&raw)?;
                if previous.renderer != Renderer::External {
                    return Err(ApiError::conflict(
                        "cannot replace a CMS-rendered component",
                    ));
                }
                validate_schema_change(db, SchemaChange::Component(&item))?;
                db.exec_drop(
                    "UPDATE components SET data=? WHERE id=?",
                    (json(&item)?, &id),
                )
                .map_err(db_error)?;
                StatusCode::OK
            } else {
                db.exec_drop(
                    "INSERT INTO components(id,data) VALUES(?,?)",
                    (&id, json(&item)?),
                )
                .map_err(db_error)?;
                StatusCode::CREATED
            };
            Ok((status, Json(item)))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_optional_but_nonempty_values_must_be_strong_and_separate() {
        assert!(ApiKeys::new(None, Some(String::new())).is_ok());
        assert!(ApiKeys::new(Some("a".repeat(31)), None).is_err());
        assert!(ApiKeys::new(Some("a".repeat(32)), None).is_ok());
        assert!(ApiKeys::new(None, Some(format!("{} ", "a".repeat(32)))).is_err());
        assert!(ApiKeys::new(Some("a".repeat(32)), Some("a".repeat(32))).is_err());
        assert!(
            ApiKeys::default()
                .with_preview_url(Some("https://app.example/preview".into()))
                .is_err()
        );
    }

    #[test]
    fn preview_tokens_name_one_page_until_they_expire() {
        let keys = ApiKeys::new(Some("a".repeat(32)), None).unwrap();
        let page: PageId = "about.us".parse().unwrap();
        let token = keys.preview_token(&page, 1000).unwrap();
        assert_eq!(keys.preview_page(&token, 999), Some(page.clone()));
        assert_eq!(keys.preview_page(&token, 1000), None);
        // A later expiry or another page invalidates the signature.
        let signature = token.rsplit('.').next().unwrap();
        let other = URL_SAFE_NO_PAD.encode("home");
        for forged in [
            token.replacen("1000", "9000", 1),
            format!("1000.{other}.{signature}"),
            format!("{token}.extra"),
        ] {
            assert_eq!(keys.preview_page(&forged, 999), None, "{forged}");
        }
        let rotated = ApiKeys::new(Some("b".repeat(32)), None).unwrap();
        assert_eq!(rotated.preview_page(&token, 999), None);
        assert_eq!(ApiKeys::default().preview_token(&page, 1000), None);
    }
}
