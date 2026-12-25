//! Server-to-server published content, draft preview and external component type registration.

use axum::{
    Extension, Router,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{
    ApiError, AppState, ComponentType, Content, Fields, Json, PageId, Renderer, Result, SitePath,
    TemplateId, auth, cache,
    db::{db_error, in_snapshot, json, live_version, parse, require_page},
    definitions::{
        SchemaChange, check_accepted_types, validate_component_type, validate_schema_change,
    },
    items::{self, PublishedItem, View},
    pages::{content, resolve},
    path_id,
    query::Reached,
    schedule::now,
    uses,
    workflow::current_content,
};

/// How long a preview token stays valid.
const PREVIEW_SECONDS: i64 = 60 * 60;

#[derive(Clone, Default)]
pub struct ApiKeys {
    content: Option<[u8; 32]>,
    component_types: Option<[u8; 32]>,
    /// The consuming app's preview route; see `with_preview_url`.
    preview_url: Option<url::Url>,
}

impl ApiKeys {
    /// Each configured key must contain at least 32 non-whitespace ASCII bytes.
    /// Use independent random secrets. Empty values disable that capability.
    pub fn new(
        content: Option<String>,
        component_types: Option<String>,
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
            component_types: hash(component_types)?,
            preview_url: None,
        };
        if keys.content.is_some() && keys.content == keys.component_types {
            return Err("headless content and component type keys must be different".into());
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

    /// Whether a request carries the content key.
    pub(crate) fn can_read(&self, headers: &HeaderMap) -> bool {
        has_key(self.content, headers)
    }

    /// Whether the admin can frame the app's preview route as its editing canvas.
    pub(crate) fn has_preview_url(&self) -> bool {
        self.preview_url.is_some()
    }

    /// The origin of the consuming app, which holds its preview route.
    pub(crate) fn app_origin(&self) -> Option<String> {
        let url = self.preview_url.as_ref()?;
        Some(url.origin().ascii_serialization())
    }

    /// HMAC-SHA256 of the page ID, expiry and which items the token shows, keyed by
    /// the content key's digest, so rotating the content key revokes every preview token.
    fn preview_mac(&self, page_id: &str, expires_at: i64, view: View) -> Option<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.content?).expect("HMAC takes any key");
        let scope = match view {
            View::Live => "preview",
            View::Draft => "edit",
        };
        mac.update(format!("{scope}.{expires_at}.{page_id}").as_bytes());
        Some(mac)
    }

    /// `{expires_at}.{base64url page ID}.{base64url signature}`
    fn preview_token(&self, page_id: &PageId, expires_at: i64, view: View) -> Option<String> {
        let signature = self
            .preview_mac(page_id.as_str(), expires_at, view)?
            .finalize()
            .into_bytes();
        Some(format!(
            "{expires_at}.{}.{}",
            URL_SAFE_NO_PAD.encode(page_id.as_str()),
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// The page a valid, unexpired token names, and which items it shows.
    fn preview_page(&self, token: &str, now: i64) -> Option<(PageId, View)> {
        let mut parts = token.split('.');
        let (expires_at, page_id, signature) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let expires_at: i64 = expires_at.parse().ok().filter(|&at| at > now)?;
        let page_id = String::from_utf8(URL_SAFE_NO_PAD.decode(page_id).ok()?).ok()?;
        let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
        let view = [View::Live, View::Draft].into_iter().find(|&view| {
            self.preview_mac(&page_id, expires_at, view)
                .is_some_and(|mac| mac.verify_slice(&signature).is_ok())
        })?;
        Some((PageId::parse(&page_id)?, view))
    }

    /// The page and items that `token` shows, or 403.
    fn check_preview(&self, token: &str) -> Result<(PageId, View)> {
        self.preview_page(token, now()).ok_or_else(|| {
            ApiError(
                StatusCode::FORBIDDEN,
                "preview token is invalid or expired".into(),
            )
        })
    }

    /// Which items an item request shows: live ones, unless it carries the
    /// token of an editing preview.
    pub(crate) fn item_view(&self, token: Option<&str>) -> Result<View> {
        token.map_or(Ok(View::Live), |token| Ok(self.check_preview(token)?.1))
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
        .route("/items", get(crate::query::items))
        .route("/items/{id}", get(item))
        .route("/preview", get(preview))
        .route("/component-types/{id}", put(register_component_type))
        .route_layer(middleware::from_fn_with_state(state.clone(), cache::serve))
        .route_layer(middleware::from_fn_with_state(state, require_key))
}

fn has_key(expected: Option<[u8; 32]>, headers: &HeaderMap) -> bool {
    expected
        .zip(auth::bearer(headers))
        .is_some_and(|(expected, supplied)| {
            let supplied: [u8; 32] = Sha256::digest(supplied.as_bytes()).into();
            bool::from(expected.ct_eq(&supplied))
        })
}

async fn require_key(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let expected = if matches!(*request.method(), Method::GET | Method::HEAD) {
        state.headless.content
    } else {
        state.headless.component_types
    };
    let mut response = if has_key(expected, request.headers()) {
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
            // Parses each row as it arrives, so the snapshots are never all in memory.
            let pages = db
                .exec_map(
                    "SELECT JSON_EXTRACT(summary, '$.page') FROM snapshots WHERE slug<>? ORDER BY slug",
                    (SitePath::NOT_FOUND,),
                    |raw: String| parse(&raw),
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

#[derive(Default, Deserialize)]
pub(crate) struct PreviewOptions {
    /// Shows item drafts too, for the admin's own editing canvas. Links that
    /// people share leave it out, so they never reveal another draft.
    #[serde(default)]
    edit: bool,
}

/// Issues a preview token for a page draft the editor can read.
pub(crate) async fn issue_preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Path(id): Path<String>,
    Query(options): Query<PreviewOptions>,
) -> Result<Json<PreviewLink>> {
    let view = if options.edit {
        View::Draft
    } else {
        View::Live
    };
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let expires_at = now() + PREVIEW_SECONDS;
            let token = keys
                .preview_token(&page.id, expires_at, view)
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
    let (id, view) = state.headless.check_preview(&query.token)?;
    state
        .db
        .read_snapshot(move |db| {
            let page = require_page(db, &id)?;
            let mut content = current_content(db, page)?;
            // Page links show what is live now, as in `/api/content`. So do items,
            // unless this is the editing preview.
            resolve(db, view, &mut content)?;
            Ok(Json(content))
        })
        .await
}

#[derive(Deserialize)]
struct ItemQuery {
    token: Option<String>,
}

#[derive(Serialize)]
struct ItemResponse {
    item: PublishedItem,
    #[serde(flatten)]
    reached: Reached,
}

/// One live item, or its draft with an editing-preview token, for content that
/// an app loads outside pages, such as a footer.
async fn item(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ItemQuery>,
) -> Result<Json<ItemResponse>> {
    fn read(db: &mut impl Queryable, view: View, id: &str) -> Result<(Json<ItemResponse>, bool)> {
        let item = items::find(db, view, id)?.ok_or_else(ApiError::not_found)?;
        let (reached, queried) = Reached::from(db, view, std::slice::from_ref(&item))?;
        Ok((Json(ItemResponse { item, reached }), queried))
    }
    let view = state.headless.item_view(query.token.as_deref())?;
    state
        .db
        .read(move |db| {
            // `live_version` does not follow drafts.
            if view == View::Live {
                let version = live_version(db)?;
                let (found, queried) = read(db, view, &id)?;
                // One statement sees one moment, so an item that references nothing is done.
                if !queried || live_version(db)? == version {
                    return Ok(found);
                }
            }
            in_snapshot(db, |db| Ok(read(db, view, &id)?.0))
        })
        .await
}

async fn register_component_type(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(item): Json<ComponentType>,
) -> Result<(StatusCode, Json<ComponentType>)> {
    if item.id != id.as_str()
        || id.is_empty()
        || id.len() > 200
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(ApiError::bad(
            "component type id must match the path and use 1–200 letters, numbers, underscores or hyphens",
        ));
    }
    if item.renderer != Renderer::External {
        return Err(ApiError::bad(
            "headless component types must use the external renderer",
        ));
    }
    validate_component_type(&item)?;
    state
        .db
        .run(move |db| {
            check_accepted_types(db, SchemaChange::ComponentType(&item))?;
            let existing: Option<String> = db
                .exec_first("SELECT data FROM component_types WHERE id=?", (&id,))
                .map_err(db_error)?;
            let status = if let Some(raw) = existing {
                let previous: ComponentType = parse(&raw)?;
                if previous.renderer != Renderer::External {
                    return Err(ApiError::conflict(
                        "cannot replace a CMS-rendered component type",
                    ));
                }
                validate_schema_change(db, SchemaChange::ComponentType(&item))?;
                db.exec_drop(
                    "UPDATE component_types SET data=? WHERE id=?",
                    (json(&item)?, &id),
                )
                .map_err(db_error)?;
                uses::fields_changed(db, &previous.fields, &item.fields)?;
                StatusCode::OK
            } else {
                db.exec_drop(
                    "INSERT INTO component_types(id,data) VALUES(?,?)",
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
        let token = keys.preview_token(&page, 1000, View::Live).unwrap();
        assert_eq!(
            keys.preview_page(&token, 999),
            Some((page.clone(), View::Live))
        );
        let edit = keys.preview_token(&page, 1000, View::Draft).unwrap();
        assert_eq!(
            keys.preview_page(&edit, 999),
            Some((page.clone(), View::Draft))
        );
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
        assert_eq!(
            ApiKeys::default().preview_token(&page, 1000, View::Live),
            None
        );
    }
}
