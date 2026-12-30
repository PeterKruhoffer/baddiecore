//! `AppState`, and what every handler answers with: `ApiError` and `Json`. The routes are in
//! `src/router.rs`, and each feature's handlers are in the module named after it.
use std::sync::Arc;

use axum::{
    extract::{FromRequest, Request, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use mysql::{Pool, prelude::Queryable};
use serde::Serialize;

pub use audience::Audience;
pub use bootstrap::{Bootstrap, Edit};
pub use db::wait_for_mysql;
use db::{Database, TransactionMode, db_error, migrate};
pub use ids::{ComponentTypeId, ItemId, ItemTypeId, PageId, SitePath, TemplateId};
pub use router::router;
use seed::seed;
pub use types::{
    Component, ComponentType, Content, DisplaySize, Field, FieldKind, FieldValue, Fields, Item,
    ItemType, Omitted, Page, PageLink, Region, Renderer, SelectOption, Template,
};

mod activity;
mod agents;
mod audience;
pub mod auth;
mod batch;
mod bootstrap;
mod cache;
mod dates;
mod db;
mod definitions;
mod fields;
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
mod router;
pub mod schedule;
mod search;
mod seed;
pub mod seo;
pub mod serialization;
pub mod sitecore;
mod store;
mod trash;
mod types;
mod uses;
mod validation;
pub mod webhooks;
pub mod workflow;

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

/// Parses an ID from a URL path segment. An invalid ID names nothing, so it is a 404.
fn path_id<T: std::str::FromStr>(raw: &str) -> Result<T> {
    raw.parse().map_err(|_invalid| ApiError::not_found())
}
