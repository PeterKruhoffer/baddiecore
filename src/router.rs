//! Every route of the server, with the middleware around it: sign-in, caching headers, request
//! IDs and redirects from old addresses. `src/headless.rs` lists its own routes.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request, State},
    handler::Handler,
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodRouter, delete, get, post, put},
};
use mysql::prelude::Queryable;
use serde_json::value::RawValue;
use tower_http::{limit::RequestBodyLimitLayer, services::ServeDir};

use crate::{
    AppState, Content, Omitted, Result, SitePath, activity, agents, audience, auth, batch,
    bootstrap, cache,
    db::db_error,
    definitions::{
        create_component_type, create_item_type, create_template, delete_component_type,
        delete_item_type, delete_template, update_component_type, update_item_type,
        update_template,
    },
    headless, history, item_admin, mcp, media, member_groups, moves, package,
    pages::{
        self, create_page, delete_page, duplicate_page, publish_page, read_page, site_content,
        unpublish_component, unpublish_page, update_page,
    },
    preview_check, protected, schedule, search, seo, trash, webhooks, workflow,
};

/// Takes a plain `&Path`: a generic parameter makes `main.rs` and each test file compile every handler again.
pub fn router(state: AppState, static_dir: &Path) -> Router {
    let admin = Router::new()
        .route("/bootstrap", get(bootstrap::read::<Box<RawValue>, Content>))
        .route(
            "/overview",
            get(bootstrap::read::<Omitted, workflow::SubmittedPage>),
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
        .route("/activity", post(activity::ask))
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
    // Vite names each build's assets by content hash, so they never change; the
    // build also writes .br and .gz copies. Other files, such as index.html, change
    // with each deploy and are always sent in full.
    let assets = Router::new()
        .fallback_service(
            ServeDir::new(static_dir.join("assets"))
                .precompressed_br()
                .precompressed_gzip(),
        )
        .layer(middleware::from_fn_with_state(
            get(|| async { StatusCode::NOT_FOUND }),
            miss_long_names,
        ));
    // Files in the build are served as they are; every other path gets the shell.
    let index = static_dir.join("index.html");
    let shell = get(seo::shell).with_state((state.clone(), index.clone()));
    let site = ServeDir::new(static_dir)
        .append_index_html_on_directories(false)
        .fallback(shell.clone());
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
                .layer(middleware::from_fn_with_state(shell, miss_long_names))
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

/// Lets `miss` answer when an address is longer than the name of any file. The system's error
/// for such a name is not "not found", so `ServeDir` would answer 500.
async fn miss_long_names(
    State(miss): State<MethodRouter>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if path.len() > 2048 || path.split('/').any(|name| name.len() > 255) {
        return miss.call(request, ()).await.into_response();
    }
    next.run(request).await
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
    State((state, index)): State<(AppState, PathBuf)>,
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
