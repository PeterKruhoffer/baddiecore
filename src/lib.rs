//! The data types that the API and the stored JSON share, `AppState`, and the router with its
//! middleware. Each feature's handlers are in the module named after it.
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::Arc,
};

use axum::{
    Extension, Router,
    extract::{DefaultBodyLimit, FromRequest, Request, State, rejection::JsonRejection},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use mysql::{Pool, prelude::Queryable};
use serde::{Deserialize, Serialize, de};
use serde_json::value::RawValue;
use tower_http::{limit::RequestBodyLimitLayer, services::ServeDir};

pub use audience::Audience;
use audience::GroupId;
pub use db::wait_for_mysql;
use db::{Database, TransactionMode, db_error, load_data, load_whole_table, migrate, parse};
use definitions::{
    create_component_type, create_item_type, create_template, delete_component_type,
    delete_item_type, delete_template, update_component_type, update_item_type, update_template,
};
pub use ids::{ComponentTypeId, ItemId, ItemTypeId, PageId, SitePath, TemplateId};
use pages::{
    create_page, delete_page, duplicate_page, publish_page, read_page, site_content,
    unpublish_component, unpublish_page, update_page,
};
use seed::seed;

mod agents;
mod audience;
pub mod auth;
mod batch;
mod cache;
mod dates;
mod db;
mod definitions;
pub mod headless;
pub mod history;
pub mod html;
pub mod ids;
mod image;
pub mod import;
pub mod item_admin;
pub mod items;
mod live_fields;
mod mcp;
pub mod media;
mod media_uses;
pub mod member_groups;
pub mod moves;
mod package;
mod pages;
mod preview_check;
mod protected;
mod query;
pub mod richtext;
pub mod schedule;
mod search;
mod seed;
pub mod seo;
pub mod serialization;
pub mod sitecore;
mod store;
mod trash;
mod uses;
pub mod webhooks;
pub mod workflow;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub richtext: Option<richtext::Config>,
    /// The choices of a select field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    /// The fields of each entry in a group field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// The types an item or items field accepts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_types: Vec<ItemTypeId>,
    /// The templates of the pages that the admin offers for a page or pages field. Empty offers
    /// every page. Saves accept any page, because a page can change template after it was chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<TemplateId>,
    /// How large a media field's image is shown, unless the site's own code says otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_size: Option<DisplaySize>,
    /// What the admin fills in when it creates something with this field. On a date field it is
    /// `today`. Values are never changed by it later, and a request that leaves them out is not
    /// filled in, since the server does not know which day it is where the editor sits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<FieldValue>,
}
/// In CSS pixels. Images are never cut in the store: a browser crops to this shape.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DisplaySize {
    pub width: u32,
    /// Without it, the image keeps its own shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}
/// A kind of shared item, such as a category, teacher or site footer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ItemType {
    pub id: ItemTypeId,
    pub name: String,
    pub description: String,
    pub fields: Vec<Field>,
}
/// The draft of content that lives outside pages. Fields reference it by ID,
/// and readers see its latest publication. Its type never changes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: ItemId,
    pub type_id: ItemTypeId,
    pub name: String,
    #[serde(default)]
    pub fields: Fields,
    pub revision: i64,
    pub published_revision: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Textarea,
    Url,
    Richtext,
    /// The `MediaId` of an image, or empty.
    Media,
    /// The `MediaId` of a PDF, or empty.
    File,
    /// `true` or `false`; missing means false.
    Boolean,
    /// A JSON number, or missing.
    Number,
    /// A `YYYY-MM-DD` calendar date, or empty.
    Date,
    /// One of the field's option values, or empty.
    Select,
    /// A `PageId`, or empty. Readers resolve it to the page's published path.
    Page,
    /// An ordered list of `PageId`s.
    Pages,
    /// A list of entries, each a map of the field's own `fields`.
    Group,
    /// The `ItemId` of a shared item, or empty. Readers resolve it to the published item.
    Item,
    /// An ordered list of shared `ItemId`s.
    Items,
}
/// Values by field name. Sorted, so exports and hashes are stable.
pub type Fields = BTreeMap<String, FieldValue>;
/// A component or group-entry field value. Its JSON shape follows the field kind:
/// a string, a boolean, a number, or an array of entries. Objects are left
/// unused so that a later version can store per-language values as one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum FieldValue {
    Text(String),
    Boolean(bool),
    Number(serde_json::Number),
    Entries(Vec<Fields>),
    /// The IDs of a `pages` or `items` field. An empty array always parses as `Entries`,
    /// so read either kind of list through its field definition.
    Ids(Vec<String>),
}
impl FieldValue {
    /// The string value of a text-like field, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}
impl From<&str> for FieldValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}
impl From<String> for FieldValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
impl PartialEq<str> for FieldValue {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}
impl PartialEq<&str> for FieldValue {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}
impl PartialEq<String> for FieldValue {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == Some(other.as_str())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComponentType {
    pub id: ComponentTypeId,
    pub name: String,
    pub description: String,
    pub renderer: Renderer,
    pub fields: Vec<Field>,
    /// Where other components can go inside one of this type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Renderer {
    Hero,
    Text,
    Callout,
    Cards,
    External,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Region {
    pub name: String,
    pub allowed_component_types: Vec<ComponentTypeId>,
    pub max_components: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Template {
    pub id: TemplateId,
    pub name: String,
    pub description: String,
    pub regions: Vec<Region>,
    /// Fields on the page itself, such as a teaser or date, that listings filter and sort by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// Whether the admin's page tree lists the pages below by date, newest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub newest_first: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Component {
    pub id: String,
    pub type_id: ComponentTypeId,
    pub region: String,
    /// The component whose region this is; `None` for a region of the page's template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub fields: Fields,
    /// Kept in the draft but left out of every publication, with everything inside it.
    /// See workflow::current_content.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Who sees the component. Missing means everyone who may read the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_to: Option<audience::ShownTo>,
    /// The component this one is another version of. A visitor gets the first of them, in the
    /// order of the page, that is shown to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_of: Option<String>,
}
/// A server that only passes a page's components on reads them as `RawValue`, their JSON text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page<Components = Vec<Component>> {
    pub id: PageId,
    pub title: String,
    pub slug: SitePath,
    #[serde(default)]
    pub aliases: Vec<SitePath>,
    pub template_id: TemplateId,
    pub components: Components,
    #[serde(default)]
    pub seo: seo::Seo,
    /// Values of the template's page fields.
    #[serde(default)]
    pub fields: Fields,
    /// Who may read the page once it is published. Pages from before audiences are public.
    #[serde(default)]
    pub audience: Audience,
    pub revision: i64,
    pub published_revision: Option<i64>,
}
/// Stands in for the components of a page where only the page itself is needed. Reading skips
/// them; writing gives null, which no save accepts, so it cannot empty the page.
#[derive(Debug, Clone, Serialize)]
pub struct Omitted;
impl<'de> Deserialize<'de> for Omitted {
    fn deserialize<D: de::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        de::IgnoredAny::deserialize(input).map(|_| Self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bootstrap<Components = Vec<Component>, Submitted = Content> {
    pub pages: Vec<Page<Components>>,
    pub previously_published: Vec<String>,
    /// The latest save of each draft, latest first.
    pub edits: Vec<Edit>,
    /// The pages whose live version is for members, whatever their drafts say.
    pub live_for_members: Vec<String>,
    /// The groups of those that are live for certain groups only.
    pub live_groups: BTreeMap<String, Vec<GroupId>>,
    /// The pages for everyone with components in the draft that only some visitors see.
    pub personalized: Vec<String>,
    /// The groups that pages and components can be for.
    pub member_groups: member_groups::MemberGroups,
    pub templates: Vec<Template>,
    pub component_types: Vec<ComponentType>,
    pub item_types: Vec<ItemType>,
    pub items: Vec<Item>,
    pub item_reviews: Vec<item_admin::ItemReview>,
    /// Revisions by `templates/<id>`, `component-types/<id>` and `item-types/<id>`; see `definitions::revision`.
    pub definition_revisions: BTreeMap<String, String>,
    pub access: workflow::Access,
    pub reviews: Vec<workflow::Review<Submitted>>,
    pub schedules: Vec<schedule::Schedule>,
    pub expiries: Vec<schedule::Expiry>,
    pub media: Vec<media::LibraryItem>,
    /// Whether `BADDIE_PREVIEW_URL` is set, so the editor frames the app as its canvas.
    pub app_preview: bool,
    /// Where readers see published pages: the consuming app, or `/` for the built-in site.
    pub site_url: String,
    /// Whether the member has a password here, which they can change under Account.
    pub has_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Edit {
    pub page_id: String,
    /// Unix seconds.
    pub edited_at: i64,
    /// None for a push from Git, and for a save before this was recorded.
    pub edited_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Content {
    pub page: Page,
    pub template: Template,
    pub component_types: Vec<ComponentType>,
    /// Metadata of the media the page references, links included, sorted by ID.
    #[serde(default)]
    pub media: Vec<media::Media>,
    /// The published pages that the page's page fields reference, sorted by ID,
    /// resolved when the content is read so links follow moved pages.
    #[serde(default)]
    pub links: Vec<PageLink>,
    /// The live shared items that the page reaches, sorted by ID, resolved when
    /// the content is read so publishing an item changes every page that uses it.
    #[serde(default)]
    pub items: Vec<items::PublishedItem>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageLink {
    pub id: PageId,
    pub slug: SitePath,
    pub title: String,
    /// Whom the published page is for.
    #[serde(default)]
    pub audience: Audience,
}

#[derive(Clone)]
pub struct AppState {
    db: Database,
    auth: Arc<dyn auth::AuthProvider>,
    origin: auth::OriginPolicy,
    headless: headless::ApiKeys,
    cache: cache::Cache,
    webhooks: webhooks::Webhooks,
    media: media::Store,
    lang: seo::Language,
    /// Whether agents may sign in and use `/mcp`; see `with_mcp`.
    mcp: bool,
    sso: Option<auth::sso::Sso>,
}

#[derive(Debug)]
struct ApiError(StatusCode, String);
impl ApiError {
    /// The admin (`web/src/lib/api.ts`) and `explain` in `src/mcp.rs` recognize this text
    /// and tell the reader what to do next.
    const STALE_REVISION: &str = "stale revision";

    fn bad(message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    fn not_found() -> Self {
        Self(StatusCode::NOT_FOUND, "not found".into())
    }
    fn conflict(message: impl Into<String>) -> Self {
        Self(StatusCode::CONFLICT, message.into())
    }
    /// Someone saved a newer revision than the one this change was made from.
    fn stale_revision() -> Self {
        Self::conflict(Self::STALE_REVISION)
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({"error": self.1}))).into_response()
    }
}
type Result<T> = std::result::Result<T, ApiError>;

/// JSON body extractor and response. Use it instead of `axum::Json`: a body that
/// fails to parse, including an ID or path that fails its type's `parse`, becomes
/// a 400 with the contract's `{error}` shape rather than axum's plain-text 422.
#[derive(Debug)]
pub(crate) struct Json<T>(pub T);
impl<T: serde::de::DeserializeOwned, S: Send + Sync> FromRequest<S> for Json<T> {
    type Rejection = ApiError;
    async fn from_request(request: Request, state: &S) -> Result<Self> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(Self(value)),
            Err(rejection) => {
                let status = match rejection {
                    JsonRejection::JsonDataError(_) | JsonRejection::JsonSyntaxError(_) => {
                        StatusCode::BAD_REQUEST
                    }
                    _ => rejection.status(),
                };
                Err(ApiError(status, rejection.body_text()))
            }
        }
    }
}
impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        axum::Json(self.0).into_response()
    }
}

impl AppState {
    /// Opens the CMS with built-in local accounts. When no administrator can
    /// sign in, `admin_password` creates or repairs the `admin` account.
    /// Uploaded bytes go to `media`; see `media::open_store`.
    pub fn open(
        database_url: &str,
        admin_password: Option<String>,
        secure_cookie: bool,
        media: media::Store,
    ) -> std::result::Result<Self, String> {
        Self::open_with_sso(database_url, admin_password, secure_cookie, media, None)
    }

    /// `open`, with single sign-on beside the local accounts. A local administrator
    /// is still required: it is the way in when the provider is not.
    pub fn open_with_sso(
        database_url: &str,
        admin_password: Option<String>,
        secure_cookie: bool,
        media: media::Store,
        sso: Option<auth::sso::Sso>,
    ) -> std::result::Result<Self, String> {
        let pool = db::connect(database_url, db::CONNECTIONS)?;
        prepare(&pool)?;
        db::transaction(&pool, TransactionMode::Commit, |tx| {
            auth::sso::retire_others(tx, sso.as_ref())?;
            workflow::bootstrap_admin(tx, admin_password.as_deref())
        })
        .map_err(|e| e.1)?;
        let db = Database::new(pool);
        let auth = auth::Auth::new(db.clone(), secure_cookie, sso.clone())?;
        let state = Self::new(db, Arc::new(auth), media)?;
        Ok(Self { sso, ..state })
    }

    pub fn open_with_auth(
        database_url: &str,
        auth: Arc<dyn auth::AuthProvider>,
        media: media::Store,
    ) -> std::result::Result<Self, String> {
        let pool = db::connect(database_url, db::CONNECTIONS)?;
        prepare(&pool)?;
        Self::new(Database::new(pool), auth, media)
    }

    fn new(
        db: Database,
        auth: Arc<dyn auth::AuthProvider>,
        media: media::Store,
    ) -> std::result::Result<Self, String> {
        Ok(Self {
            db,
            origin: auth.origin_policy()?,
            auth,
            headless: headless::ApiKeys::default(),
            cache: cache::Cache::default(),
            webhooks: webhooks::Webhooks::default(),
            media,
            lang: seo::Language::default(),
            mcp: false,
            sso: None,
        })
    }

    /// Whether this server shows published pages itself. An installation whose pages
    /// belong to another app must not put a second copy of them online.
    fn has_built_in_site(&self) -> bool {
        !self.headless.has_preview_url()
    }

    /// Serves `/mcp` and the sign-in routes agents use. Off by default.
    pub fn with_mcp(mut self, enabled: bool) -> Self {
        self.mcp = enabled;
        self
    }
}

/// Applies pending migrations, then creates the organization record and seed content when missing.
fn prepare(db: &Pool) -> std::result::Result<(), String> {
    migrate(db).map_err(|_logged| "could not migrate MySQL schema")?;
    db::transaction(db, TransactionMode::Commit, |tx| {
        // One-time backfill for databases created before page_paths existed.
        if tx
            .query_first::<i64, _>("SELECT 1 FROM page_paths LIMIT 1")
            .map_err(db_error)?
            .is_none()
        {
            store::backfill_paths(tx)?;
        }
        audience::drop_replaced(tx)?;
        live_fields::add_missing(tx)?;
        workflow::initialize(tx)
    })
    .map_err(|e| e.1)?;
    db::transaction(db, TransactionMode::Commit, |tx| {
        // A draft or definition that cannot be read must not keep the site down. What is
        // left is tried again before each answer about a file, which then fails.
        if let Err(error) = media_uses::list_outdated(tx) {
            eprintln!(
                "could not list the files that every draft uses: {}",
                error.1
            );
        }
        Ok(())
    })
    .map_err(|e| e.1)?;
    seed(db).map_err(|e| e.1)
}

/// Makes `id` an administrator and sets its password, for operator recovery.
pub fn reset_admin(
    database_url: &str,
    id: &str,
    password: &str,
) -> std::result::Result<(), String> {
    let db = db::connect(database_url, 1)?;
    prepare(&db)?;
    let hash = auth::hash_password_now(password).map_err(|e| e.1)?;
    db::transaction(&db, TransactionMode::Commit, |tx| {
        workflow::reset_admin(tx, id, &hash)
    })
    .map_err(|e| e.1)
}

pub fn router(state: AppState, static_dir: impl AsRef<Path>) -> Router {
    let admin = Router::new()
        .route("/bootstrap", get(bootstrap::<Box<RawValue>, Content>))
        .route(
            "/overview",
            get(bootstrap::<Omitted, workflow::SubmittedPage>),
        )
        .route("/search", get(search::components))
        .route("/pages", post(create_page))
        .route("/batch", post(batch::run))
        .route(
            "/pages/{id}",
            get(read_page).put(update_page).delete(delete_page),
        )
        .route("/pages/{id}/move", get(moves::plan).post(moves::carry_out))
        .route("/pages/{id}/duplicate", post(duplicate_page))
        .route("/pages/{id}/publish", post(publish_page))
        .route("/pages/{id}/unpublish", post(unpublish_page))
        .route(
            "/pages/{id}/components/{component_id}/unpublish",
            post(unpublish_component),
        )
        .route(
            "/pages/{id}/schedule",
            put(schedule::schedule_page).delete(schedule::cancel),
        )
        .route(
            "/pages/{id}/expiry",
            put(schedule::set_expiry).delete(schedule::remove_expiry),
        )
        .route("/pages/{id}/history", get(history::list))
        .route("/pages/{id}/history/{entry_id}", get(history::version))
        .route(
            "/pages/{id}/history/{entry_id}/preview",
            post(history::preview),
        )
        .route("/pages/{id}/preview", post(headless::issue_preview))
        .route("/pages/{id}/preview/check", post(preview_check::check))
        .route("/pages/{id}/delivery", get(webhooks::of_page))
        .route("/pages/{id}/submit", post(workflow::submit))
        .route("/pages/{id}/live", get(pages::read_live))
        .route(
            "/reviews/{id}",
            get(workflow::read_review).post(workflow::decide),
        )
        .route("/reviews/{id}/preview", post(workflow::preview))
        .route("/items", post(item_admin::create))
        .route(
            "/items/{id}",
            put(item_admin::update).delete(item_admin::delete),
        )
        .route("/items/{id}/publish", post(item_admin::publish_item))
        .route("/items/{id}/unpublish", post(item_admin::unpublish))
        .route("/items/{id}/submit", post(item_admin::submit))
        .route("/items/{id}/live", get(item_admin::read_live))
        .route("/items/{id}/review", post(item_admin::decide))
        .route("/items/{id}/review/preview", post(item_admin::preview))
        .route("/items/{id}/uses", get(item_admin::live_uses))
        .route("/items/{id}/history", get(item_admin::history))
        .route("/items/{id}/history/{entry_id}", get(item_admin::version))
        .route(
            "/organization",
            get(workflow::get_organization).put(workflow::save_organization),
        )
        .route("/member-groups", put(member_groups::save))
        .route("/members/{id}/password", put(workflow::set_password))
        .route("/templates", post(create_template))
        .route(
            "/templates/{id}",
            put(update_template).delete(delete_template),
        )
        .route("/component-types", post(create_component_type))
        .route(
            "/component-types/{id}",
            put(update_component_type).delete(delete_component_type),
        )
        .route("/item-types", post(create_item_type))
        .route(
            "/item-types/{id}",
            put(update_item_type).delete(delete_item_type),
        )
        .route("/trash", get(trash::list))
        .route(
            "/trash/pages/{id}",
            get(trash::check_page).delete(trash::purge_page),
        )
        .route("/trash/pages/{id}/restore", post(trash::restore_page))
        .route(
            "/trash/items/{id}",
            get(trash::check_item).delete(trash::purge_item),
        )
        .route("/trash/items/{id}/restore", post(trash::restore_item))
        .route("/package", get(package::export).post(package::install))
        .route("/webhooks", get(webhooks::log))
        .route("/activity", get(history::activity))
        .route("/agents", get(agents::list).post(agents::create))
        .route("/agents/{id}", delete(agents::remove))
        .route("/agents/client", get(agents::client))
        .route("/agents/approve", post(agents::approve))
        .route("/media/move", post(media::move_together))
        .route("/media/{id}", put(media::update).delete(media::delete))
        .route("/media/{id}/file", get(protected::for_editor))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth))
        .layer(middleware::map_response(no_store));
    // Merged after the 1 MiB layer below, which would otherwise cap uploads too.
    let upload = Router::new()
        .route("/api/admin/media", post(media::upload))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth))
        .layer(middleware::map_response(no_store))
        .layer(DefaultBodyLimit::max(media::MAX_BYTES))
        .with_state(state.clone());
    let static_dir = static_dir.as_ref();
    // Vite names each build's assets by content hash, so they never change; the
    // build also writes .br and .gz copies. Other files, such as index.html, change
    // with each deploy and are always sent in full.
    let assets = ServeDir::new(static_dir.join("assets"))
        .precompressed_br()
        .precompressed_gzip();
    // Files in the build are served as they are; every other path gets the shell.
    let index = static_dir.join("index.html");
    let shell = get(seo::shell).with_state((state.clone(), index.clone()));
    let site = ServeDir::new(static_dir)
        .append_index_html_on_directories(false)
        .fallback(shell);
    let mcp = if state.mcp {
        agents::public_routes().route("/mcp", post(mcp::handle))
    } else {
        Router::new()
    };
    let built_in_site = if state.has_built_in_site() {
        Router::new()
            .route("/sitemap.xml", get(seo::sitemap))
            .route(
                "/api/content",
                get(site_content)
                    .layer(middleware::from_fn_with_state(state.clone(), cache::serve)),
            )
    } else {
        Router::new()
    };
    let routes = Router::new()
        .merge(mcp)
        .merge(built_in_site)
        .route("/health", get(health))
        .route("/robots.txt", get(seo::robots))
        .route("/media/{id}", get(media::serve))
        .route("/media/{id}/{filename}", get(media::serve_named))
        .nest("/api/headless", headless::routes(state.clone()))
        .nest("/api/admin", admin)
        .nest_service(
            "/assets",
            Router::new()
                .fallback_service(assets)
                .layer(middleware::map_response(cache_forever)),
        )
        .fallback_service(
            Router::new()
                .fallback_service(site)
                .layer(middleware::from_fn(send_in_full)),
        )
        .with_state(state.clone())
        .merge(state.auth.routes())
        .layer(middleware::from_fn_with_state(
            (state.clone(), index),
            redirect_alias,
        ))
        .layer(RequestBodyLimitLayer::new(1024 * 1024))
        .merge(upload);
    Router::new()
        .fallback_service(routes)
        .layer(middleware::from_fn_with_state(
            Arc::new(state),
            cache::serve_early,
        ))
        .layer(middleware::from_fn(request_id))
}

/// Tags each response with a request ID and the server version, and logs failed
/// requests with that ID, so the admin's copied diagnostics match a server log line.
/// The log holds the method, path and status only, never the query or body.
async fn request_id(request: Request, next: Next) -> Response {
    let id = uuid::Uuid::new_v4().to_string();
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    let status = response.status();
    if status.is_client_error() || status.is_server_error() {
        eprintln!("request {id}: {method} {path} -> {}", status.as_u16());
    }
    let headers = response.headers_mut();
    headers.insert(
        "x-request-id",
        id.parse().expect("a UUID is a valid header value"),
    );
    headers.insert(
        "x-baddiecore-version",
        header::HeaderValue::from_static(env!("CARGO_PKG_VERSION")),
    );
    response
}

/// Admin responses hold drafts, members and library data for one signed-in member,
/// so no browser or shared cache may keep them.
async fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn cache_forever(mut response: Response) -> Response {
    if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
        let headers = response.headers_mut();
        headers.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
        // Each asset may be sent as brotli, gzip or uncompressed.
        headers.insert(
            header::VARY,
            header::HeaderValue::from_static("accept-encoding"),
        );
    }
    response
}

/// Sends the current file every time. A deploy or rollback may replace index.html
/// with an older file, so a modification date cannot tell a browser its copy, which
/// names that build's assets, is still current. The shell is under 1 KB.
async fn send_in_full(mut request: Request, next: Next) -> Response {
    let headers = request.headers_mut();
    headers.remove(header::IF_MODIFIED_SINCE);
    headers.remove(header::IF_NONE_MATCH);
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.remove(header::LAST_MODIFIED);
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-cache"),
    );
    response
}

async fn redirect_alias(
    State((state, index)): State<(AppState, std::path::PathBuf)>,
    request: Request,
    next: Next,
) -> Response {
    if state.has_built_in_site()
        && matches!(*request.method(), Method::GET | Method::HEAD)
        && let Some(path) = SitePath::parse(request.uri().path())
    {
        let target = state
            .db
            .read(move |db| pages::alias_target(db, &path, &audience::Reader::default()))
            .await;
        match target {
            Ok(Some(mut target)) => {
                if let Some(query) = request.uri().query() {
                    target.push('?');
                    target.push_str(query);
                }
                // A page can move back to its old address, and a browser that kept both redirects
                // would then loop.
                let headers = [
                    (header::LOCATION, target),
                    (header::CACHE_CONTROL, "no-cache".into()),
                ];
                return (StatusCode::MOVED_PERMANENTLY, headers).into_response();
            }
            Err(error) => return seo::failed(&state, &index, error).await,
            Ok(None) => {}
        }
    }
    next.run(request).await
}

async fn health(State(state): State<AppState>) -> Result<StatusCode> {
    state
        .db
        .read(|db| {
            db.query_drop("SELECT 1").map_err(db_error)?;
            Ok(StatusCode::OK)
        })
        .await
}

async fn require_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut request: Request,
    next: Next,
) -> Response {
    if request.method() != axum::http::Method::GET
        && let Err(error) = state.origin.check(&headers)
    {
        return error.into_response();
    }
    match state.auth.authorize(&headers).await {
        Ok(editor) => {
            request.extensions_mut().insert(editor);
            next.run(request).await
        }
        Err(status) => auth::sign_in_error(status).into_response(),
    }
}

/// `/bootstrap` passes on the components of every page unparsed, and `/overview` leaves out
/// what pages and submissions hold.
async fn bootstrap<Components, Submitted>(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<Bootstrap<Components, Submitted>>>
where
    Components: de::DeserializeOwned + Send + 'static,
    Submitted: de::DeserializeOwned + AsRef<SitePath> + Send + 'static,
{
    let app_preview = state.headless.has_preview_url();
    let site_url = state.headless.app_origin().unwrap_or_else(|| "/".into());
    state
        .read_as(editor, move |db, access| {
            let data = load_data(db, false)?;
            let mut pages: Vec<Page<Components>> = load_whole_table(db, "pages")?;
            pages.retain(|page| access.allows(&page.slug));
            let visible: HashSet<&str> = pages.iter().map(|page| page.id.as_str()).collect();
            let reviews: Vec<workflow::Review<Submitted>> = load_whole_table(db, "reviews")?;
            let reviews = reviews
                .into_iter()
                .filter(|review| {
                    access.allows(review.content.as_ref()) && visible.contains(review.id.as_str())
                })
                .collect();
            let schedules = schedule::load(db)?
                .into_iter()
                .filter(|schedule| visible.contains(schedule.page_id.as_str()))
                .collect();
            let expiries = schedule::expiries(db)?
                .into_iter()
                .filter(|expiry| visible.contains(expiry.page_id.as_str()))
                .collect();
            let mut edits = db
                .query_map(
                    "SELECT page_id,edited_at,edited_by FROM draft_edits ORDER BY edited_at DESC,page_id",
                    |(page_id, edited_at, edited_by)| Edit {
                        page_id,
                        edited_at,
                        edited_by,
                    },
                )
                .map_err(db_error)?;
            edits.retain(|edit| visible.contains(edit.page_id.as_str()));
            // Stops at each page's first publication, because the whole history of a busy site
            // takes seconds to read.
            let previously_published = db
                .query::<String, _>(
                    "SELECT id FROM pages WHERE (SELECT 1 FROM page_history WHERE page_id=pages.id AND JSON_VALUE(data,'$.event')='published' LIMIT 1)",
                )
                .map_err(db_error)?
                .into_iter()
                .filter(|id| visible.contains(id.as_str()))
                .collect();
            let mut live_for_members = Vec::new();
            let mut live_groups = BTreeMap::new();
            let live: Vec<(String, String)> = db
                .query("SELECT page_id,JSON_EXTRACT(summary,'$.page.audience') FROM member_snapshots")
                .map_err(db_error)?;
            for (id, audience) in live {
                if !visible.contains(id.as_str()) {
                    continue;
                }
                if let Audience::Groups(groups) = parse(&audience)? {
                    live_groups.insert(id.clone(), groups);
                }
                live_for_members.push(id);
            }
            let personalized = db
                .query::<String, _>("SELECT id FROM pages WHERE audience='parts'")
                .map_err(db_error)?
                .into_iter()
                .filter(|id| visible.contains(id.as_str()))
                .collect();
            let mut definition_revisions = BTreeMap::new();
            for item in &data.templates {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("templates/{}", item.id), revision);
            }
            for item in &data.component_types {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("component-types/{}", item.id), revision);
            }
            for item in &data.item_types {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("item-types/{}", item.id), revision);
            }
            Ok(Json(Bootstrap {
                item_types: data.item_types,
                items: load_whole_table(db, "items")?,
                item_reviews: load_whole_table(db, "item_reviews")?,
                pages,
                previously_published,
                edits,
                live_for_members,
                live_groups,
                personalized,
                member_groups: member_groups::load(db)?,
                templates: data.templates,
                component_types: data.component_types,
                definition_revisions,
                has_password: auth::has_password(db, &access.id)?,
                access,
                reviews,
                schedules,
                expiries,
                media: media::list(db)?,
                app_preview,
                site_url,
            }))
        })
        .await
}

/// Parses an ID from a URL path segment. An invalid ID names nothing, so it is a 404.
fn path_id<T: std::str::FromStr>(raw: &str) -> Result<T> {
    raw.parse().map_err(|_invalid| ApiError::not_found())
}
