//! Server-to-server published content, draft preview and external component type registration.
use std::collections::BTreeSet;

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
    ApiError, AppState, Audience, ComponentType, Content, Fields, ItemId, Json, PageId, Renderer,
    Result, SitePath, TemplateId,
    audience::{self, Asked, Reader, each_text},
    auth, cache,
    db::{db_error, in_snapshot, json, live_version, load_one, parse, require_page},
    definitions::{
        SchemaChange, check_accepted_types, validate_component_type, validate_schema_change,
    },
    history,
    items::{self, PublishedItem, View},
    pages::{
        follow_all_links, headless_content, hide_links, keep_for, live_content, published_links,
        resolve,
    },
    path_id, protected,
    query::Reached,
    richtext,
    schedule::now,
    uses,
    workflow::{Review, current_content},
};

/// How long a preview token stays valid.
const PREVIEW_SECONDS: i64 = 60 * 60;

/// What a preview token shows, signed inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Preview {
    /// Unix seconds.
    expires_at: i64,
    page: PageId,
    version: PreviewVersion,
    /// The visitor that an editor chose to see the page as. Signed, so a link for one visitor
    /// cannot be changed to show what another gets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    visitor: Option<Asked>,
}

impl Preview {
    /// Whom the answer is for: the visitor in the token, or else the one that the app names.
    fn reader(&self, asked: &Asked) -> Result<Reader> {
        self.visitor.as_ref().unwrap_or(asked).reader()
    }
}

/// Which items an answer shows, and to whom.
pub(crate) struct ItemView {
    pub(crate) items: View,
    pub(crate) reader: Reader,
    /// Whether typed links to pages that `reader` may not read are gone. A preview for no
    /// visitor in particular keeps them.
    pub(crate) hides_links: bool,
}

/// The version of the page, and of the shared items on it, that a preview shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PreviewVersion {
    /// The saved draft as publishing would put it live, for links that people share.
    Draft,
    /// The saved draft with item drafts, for the admin's editing canvas.
    Edit,
    /// What readers see now, to compare a submission with.
    Live,
    /// One entry of the page's history, as it went live then.
    Publication(i64),
    /// One submission of the page. Its token ends when another replaces it.
    Submission(String),
    /// The live page with one submission of a shared item in place of the live item.
    ItemSubmission { item: ItemId, submission: String },
}

impl PreviewVersion {
    fn items(self) -> View {
        match self {
            Self::Draft | Self::Live | Self::Publication(_) | Self::Submission(_) => View::Live,
            Self::Edit => View::Draft,
            Self::ItemSubmission { item, submission } => View::Submission { item, submission },
        }
    }
}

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

    /// HMAC-SHA256 keyed by the content key's digest, so rotating the content key
    /// revokes every preview token.
    fn preview_mac(&self, payload: &str) -> Option<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.content?).expect("HMAC takes any key");
        mac.update(b"preview.");
        mac.update(payload.as_bytes());
        Some(mac)
    }

    /// `{base64url JSON of the preview}.{base64url signature}`
    fn preview_token(&self, preview: &Preview) -> Result<Option<String>> {
        let payload = URL_SAFE_NO_PAD.encode(json(preview)?);
        let signature = self
            .preview_mac(&payload)
            .map(|mac| URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()));
        Ok(signature.map(|signature| format!("{payload}.{signature}")))
    }

    /// What a valid, unexpired token shows.
    fn preview_of(&self, token: &str, now: i64) -> Option<Preview> {
        let (payload, signature) = token.split_once('.')?;
        let signature = URL_SAFE_NO_PAD.decode(signature).ok()?;
        self.preview_mac(payload)?.verify_slice(&signature).ok()?;
        let preview: Preview =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        (preview.expires_at > now).then_some(preview)
    }

    /// What `token` shows, or 403.
    fn check_preview(&self, token: &str) -> Result<Preview> {
        self.preview_of(token, now())
            .ok_or_else(|| forbidden("preview token is invalid or expired"))
    }

    /// A link that shows `version` of a page in the app, as `visitor` gets it if that names
    /// one. Callers check that the member may read it.
    pub(crate) fn preview_link(
        &self,
        page: &PageId,
        slug: &SitePath,
        version: PreviewVersion,
        visitor: Asked,
    ) -> Result<PreviewLink> {
        visitor.reader()?;
        let visitor = Some(visitor).filter(|visitor| *visitor != Asked::default());
        if visitor.is_some() && version == PreviewVersion::Edit {
            return Err(ApiError::bad(
                "an editing preview shows what every visitor gets, so it takes no audience",
            ));
        }
        let expires_at = now() + PREVIEW_SECONDS;
        let token = self
            .preview_token(&Preview {
                expires_at,
                page: page.clone(),
                version,
                visitor,
            })?
            .ok_or_else(|| ApiError::conflict("preview requires BADDIE_CONTENT_API_KEY"))?;
        let url = self.preview_url.clone().map(|mut url| {
            url.query_pairs_mut()
                .append_pair("token", &token)
                .append_pair("slug", slug.as_str());
            url.into()
        });
        Ok(PreviewLink {
            token,
            expires_at,
            url,
        })
    }

    /// Which items an item request shows, and to whom: live ones to the visitor it names,
    /// unless it carries a preview token that says otherwise.
    pub(crate) fn item_view(&self, token: Option<&str>, asked: &Asked) -> Result<ItemView> {
        let Some(token) = token else {
            return Ok(ItemView {
                items: View::Live,
                reader: asked.reader()?,
                hides_links: true,
            });
        };
        let preview = self.check_preview(token)?;
        let reader = preview.reader(asked)?;
        let items = preview.version.items();
        Ok(ItemView {
            hides_links: items == View::Live || preview.visitor.is_some(),
            items,
            reader,
        })
    }
}

fn forbidden(message: &str) -> ApiError {
    ApiError(StatusCode::FORBIDDEN, message.into())
}

impl AppState {
    pub fn with_headless_keys(mut self, keys: ApiKeys) -> Self {
        self.headless = keys;
        self
    }
}

pub(crate) fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/content", get(headless_content))
        .route("/pages", get(pages))
        .route("/query", get(crate::query::query))
        .route("/items", get(crate::query::items))
        .route("/items/{id}", get(item))
        .route("/preview", get(preview))
        .route("/component-types/{id}", put(register_component_type))
        .route_layer(middleware::from_fn_with_state(state.clone(), cache::serve))
        // Files stream, so the memory of answers above never holds one.
        .route("/media/{id}", get(protected::for_app))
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
    /// Paths that redirect to the page, so an app that builds static files can write its redirects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) aliases: Vec<SitePath>,
    pub(crate) template_id: TemplateId,
    pub(crate) revision: i64,
    /// Page field values; missing in snapshots from before page fields.
    #[serde(default)]
    pub(crate) fields: Fields,
    #[serde(default)]
    pub(crate) audience: Audience,
}

async fn pages(
    State(state): State<AppState>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<PublishedPage>>> {
    let reader = asked.reader()?;
    /// Also returns whether that took more than one query.
    fn list(db: &mut impl Queryable, reader: &Reader) -> Result<(Vec<PublishedPage>, bool)> {
        // Parses each row as it arrives, so the snapshots are never all in memory.
        let mut pages: Vec<PublishedPage> = Vec::new();
        for table in reader.live_tables() {
            let found = db
                .exec_map(
                    format!("SELECT JSON_EXTRACT(summary, '$.page') FROM {table} WHERE slug<>? ORDER BY slug"),
                    (SitePath::NOT_FOUND,),
                    |raw: String| parse(&raw),
                )
                .map_err(db_error)?;
            pages.extend(found.into_iter().collect::<Result<Vec<_>>>()?);
        }
        if reader.is_member {
            pages.retain(|page| reader.may_read(&page.audience));
            pages.sort_by(|a, b| a.slug.as_str().cmp(b.slug.as_str()));
        }
        let mut values: Vec<_> = pages.iter_mut().map(|page| &mut page.fields).collect();
        // Rich text that names a page holds the address from when the link was made.
        let mut linked = BTreeSet::new();
        for fields in &mut values {
            each_text(fields, &mut |text| {
                linked.extend(richtext::linked_pages(text))
            });
        }
        let links = published_links(db, reader, &linked)?;
        for fields in values.iter_mut().filter(|_| !linked.is_empty()) {
            each_text(fields, &mut |text| {
                if let Some(followed) = richtext::follow_pages(text, &links, false) {
                    *text = followed;
                }
            });
        }
        let queried = audience::hide_links(db, reader, &mut values)?;
        let one_query = !reader.is_member && linked.is_empty() && !queried;
        Ok((pages, !one_query))
    }
    state
        .db
        .read(move |db| {
            let version = live_version(db)?;
            let (pages, queried) = list(db, &reader)?;
            if !queried || live_version(db)? == version {
                return Ok(Json(pages));
            }
            in_snapshot(db, |db| Ok(Json(list(db, &reader)?.0)))
        })
        .await
}

#[derive(Serialize)]
pub(crate) struct PreviewLink {
    token: String,
    /// Unix seconds.
    expires_at: i64,
    /// The app's preview route with `token` and `slug`, when configured.
    pub(crate) url: Option<String>,
}

#[derive(Default, Deserialize)]
pub(crate) struct PreviewOptions {
    /// Shows item drafts too, for the admin's own editing canvas. Links that
    /// people share leave it out, so they never reveal another draft.
    #[serde(default)]
    pub(crate) edit: bool,
    /// Shows what readers see now instead of the draft.
    #[serde(default)]
    pub(crate) live: bool,
}

/// Issues a preview token for a page draft, or its live version, that the editor can read.
pub(crate) async fn issue_preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Path(id): Path<String>,
    Query(options): Query<PreviewOptions>,
    Query(visitor): Query<Asked>,
) -> Result<Json<PreviewLink>> {
    let version = match (options.edit, options.live) {
        (true, true) => return Err(ApiError::bad("choose either edit or live")),
        (true, false) => PreviewVersion::Edit,
        (false, true) => PreviewVersion::Live,
        (false, false) => PreviewVersion::Draft,
    };
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let mut page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            if version == PreviewVersion::Live {
                page = live_content(db, &page.id)?
                    .ok_or_else(ApiError::not_found)?
                    .page;
                access.page(&page.slug)?;
            }
            keys.preview_link(&page.id, &page.slug, version, visitor)
                .map(Json)
        })
        .await
}

#[derive(Deserialize)]
struct PreviewQuery {
    token: String,
    /// The visitor that the app names. One in the token comes first.
    #[serde(flatten)]
    asked: Asked,
}

/// The version of a page that the token names, as `/content` would send it.
async fn preview(
    State(state): State<AppState>,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<Content>> {
    let preview = state.headless.check_preview(&query.token)?;
    let reader = preview.reader(&query.asked)?;
    let Preview {
        page: id,
        version,
        visitor,
        ..
    } = preview;
    state
        .db
        .read_snapshot(move |db| {
            let mut content = match &version {
                PreviewVersion::Draft | PreviewVersion::Edit => {
                    let page = require_page(db, &id)?;
                    current_content(db, page)?
                }
                PreviewVersion::Publication(entry) => history::find(db, &id, *entry)?.content,
                PreviewVersion::Submission(submission) => {
                    let review: Review = load_one(db, "reviews", id.as_str())?;
                    if review.submission_id != *submission {
                        return Err(forbidden("another submission replaced this one"));
                    }
                    review.content
                }
                PreviewVersion::Live | PreviewVersion::ItemSubmission { .. } => {
                    live_content(db, &id)?.ok_or_else(ApiError::not_found)?
                }
            };
            // A page can be closed to the chosen visitor after the link was made.
            if visitor.is_some() && !reader.may_read(&content.page.audience) {
                return Err(forbidden(
                    "the visitor of this preview cannot read the page",
                ));
            }
            // The admin's canvas gets every version of a component, because editors work on them all.
            if version != PreviewVersion::Edit {
                keep_for(&mut content, &reader);
            }
            // Page links show what is live now, as in `/api/content`.
            let view = version.items();
            resolve(db, &view, &reader, &mut content)?;
            follow_all_links(&mut content, &view);
            if visitor.is_some() {
                hide_links(db, &reader, &mut content)?;
            }
            Ok(Json(content))
        })
        .await
}

#[derive(Deserialize)]
struct ItemQuery {
    token: Option<String>,
    #[serde(flatten)]
    asked: Asked,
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
    fn read(
        db: &mut impl Queryable,
        view: &ItemView,
        id: &str,
    ) -> Result<(Json<ItemResponse>, bool)> {
        let mut item = items::find(db, &view.items, id)?.ok_or_else(ApiError::not_found)?;
        let (reached, queried) = Reached::from(db, view, std::slice::from_mut(&mut item))?;
        Ok((Json(ItemResponse { item, reached }), queried))
    }
    let view = state
        .headless
        .item_view(query.token.as_deref(), &query.asked)?;
    state
        .db
        .read(move |db| {
            // `live_version` does not follow drafts.
            if view.items == View::Live {
                let version = live_version(db)?;
                let (found, queried) = read(db, &view, &id)?;
                // One statement sees one moment, so an item that references nothing is done.
                if !queried || live_version(db)? == version {
                    return Ok(found);
                }
            }
            in_snapshot(db, |db| Ok(read(db, &view, &id)?.0))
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
    fn preview_tokens_name_one_version_of_one_page_until_they_expire() {
        let keys = ApiKeys::new(Some("a".repeat(32)), None).unwrap();
        let preview = |version| Preview {
            expires_at: 1000,
            page: "about.us".parse().unwrap(),
            version,
            visitor: None,
        };
        let token = |keys: &ApiKeys, version| keys.preview_token(&preview(version)).unwrap();
        let versions = [
            PreviewVersion::Draft,
            PreviewVersion::Edit,
            PreviewVersion::Live,
            PreviewVersion::Publication(7),
            PreviewVersion::Submission("s".into()),
            PreviewVersion::ItemSubmission {
                item: "footer.x".parse().unwrap(),
                submission: "s".into(),
            },
        ];
        for version in versions {
            let token = token(&keys, version.clone()).unwrap();
            assert_eq!(keys.preview_of(&token, 999), Some(preview(version)));
            assert_eq!(keys.preview_of(&token, 1000), None);
        }
        // Another payload does not fit the signature.
        let draft = token(&keys, PreviewVersion::Draft).unwrap();
        let edit = token(&keys, PreviewVersion::Edit).unwrap();
        let (payload, _) = edit.split_once('.').unwrap();
        let (_, signature) = draft.split_once('.').unwrap();
        for forged in [format!("{payload}.{signature}"), format!("{draft}.extra")] {
            assert_eq!(keys.preview_of(&forged, 999), None, "{forged}");
        }
        let rotated = ApiKeys::new(Some("b".repeat(32)), None).unwrap();
        assert_eq!(rotated.preview_of(&draft, 999), None);
        assert_eq!(token(&ApiKeys::default(), PreviewVersion::Draft), None);
    }
}
