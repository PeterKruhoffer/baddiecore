//! The server's tests through its API, one module for each subject. A helper that several modules
//! use is here; the others are in the module that uses them. It is one program, so that a build
//! links the server once.
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::IntoResponse,
};
use baddiecore::{
    AppState, Bootstrap, ComponentType, Content, Field, FieldKind, Page, SitePath, router,
};
use http_body_util::BodyExt;
use mysql::{Opts, Pool, prelude::Queryable};
use object_store::ObjectStoreExt;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

#[path = "../common/mod.rs"]
mod common;
use common::TestDatabase;

mod accounts;
mod aliases;
mod audiences;
mod batches;
mod fields;
mod git;
mod headless;
mod history;
mod imports;
mod items;
mod live_reads;
mod mcp;
mod media;
mod members;
mod moves;
mod nesting;
mod packages;
mod pages;
mod previews;
mod reviews;
mod schedules;
mod site;
mod startup;
mod trash;
mod webhooks;

struct TestApp {
    _dir: TempDir,
    app: Router,
    cookie: String,
    db: TestDatabase,
    media: baddiecore::media::Store,
}

const PASSWORD: &str = "test-password";

async fn setup() -> TestApp {
    setup_with_keys(baddiecore::headless::ApiKeys::default()).await
}

async fn setup_with_keys(keys: baddiecore::headless::ApiKeys) -> TestApp {
    setup_with(|state| state.with_headless_keys(keys)).await
}

async fn setup_with(configure: impl FnOnce(AppState) -> AppState) -> TestApp {
    let dir = tempfile::tempdir().unwrap();
    let db = TestDatabase::new();
    let media = memory();
    let app = router(
        configure(AppState::open(&db.url, Some(PASSWORD.into()), false, media.clone()).unwrap()),
        dir.path(),
    );
    let response = call(
        &app,
        "POST",
        "/api/login",
        None,
        Some(&json!({"username":"admin","password":PASSWORD})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let cookie = response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    TestApp {
        _dir: dir,
        app,
        cookie,
        db,
        media,
    }
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<&impl Serialize>,
) -> axum::response::Response {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "example.test");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let has_body = body.is_some();
    let body = body
        .map(|v| Body::from(serde_json::to_vec(v).unwrap()))
        .unwrap_or_else(Body::empty);
    if has_body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    app.clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap()
}

async fn read<T: DeserializeOwned>(response: axum::response::Response) -> T {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

const CONTENT_KEY: &str = "test-content-key-0123456789abcdef";

const COMPONENT_KEY: &str = "test-component-key-9876543210abcd";

async fn headless_setup() -> TestApp {
    setup_with_keys(
        baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), Some(COMPONENT_KEY.into()))
            .unwrap(),
    )
    .await
}

async fn key_call(
    app: &Router,
    method: &str,
    uri: &str,
    key: &str,
    body: Option<&Value>,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json");
    if uri.starts_with("/api/headless/") {
        // Cookie CSRF policy must not block server-to-server key authentication.
        request = request.header(header::ORIGIN, "https://consumer.example");
    }
    app.clone()
        .oneshot(
            request
                .body(
                    body.map(|v| Body::from(serde_json::to_vec(v).unwrap()))
                        .unwrap_or_else(Body::empty),
                )
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn bootstrap(app: &TestApp) -> Bootstrap {
    read(
        call(
            &app.app,
            "GET",
            "/api/admin/bootstrap",
            Some(&app.cookie),
            None::<&Value>,
        )
        .await,
    )
    .await
}

async fn create_test_page(app: &TestApp, slug: &str) -> Page {
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title": slug, "slug": slug, "template_id": "homepage"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    read(response).await
}

/// Sends a request as the administrator, and reads the JSON answer, null when there is none.
async fn ask(app: &TestApp, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let body = (!body.is_null()).then_some(&body);
    let response = call(&app.app, method, uri, Some(&app.cookie), body).await;
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// A batch on `pages` at the revisions given, with the other keys of `action`.
async fn batch(app: &TestApp, mut action: Value, pages: &[&Page]) -> (StatusCode, Value) {
    action["pages"] = pages
        .iter()
        .map(|page| json!({"id": page.id, "revision": page.revision}))
        .collect();
    ask(app, "POST", "/api/admin/batch", action).await
}

/// Moves `page` with everything below it, as the admin does after showing the plan.
async fn move_section(app: &TestApp, page: &Page, to: &str, live: bool) -> (StatusCode, Value) {
    let url = format!("/api/admin/pages/{}/move", page.id);
    let (status, plan) = ask(app, "GET", &format!("{url}?to={to}"), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    let body = json!({"to": to, "pages": plan["pages"], "live": live});
    ask(app, "POST", &url, body).await
}

async fn save(app: &TestApp, page: Value) -> Page {
    let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let (status, saved) = ask(app, "PUT", &url, page).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    serde_json::from_value(saved).unwrap()
}

async fn draft(app: &TestApp, page: &Page) -> Page {
    let url = format!("/api/admin/pages/{}", page.id);
    serde_json::from_value(ask(app, "GET", &url, Value::Null).await.1).unwrap()
}

async fn go_live(app: &TestApp, page: &Page) {
    let url = format!("/api/admin/pages/{}/publish", page.id);
    let (status, body) = ask(app, "POST", &url, json!({"revision": page.revision})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Package entries parsed as YAML, by name.
fn package_entries(package: &[u8]) -> std::collections::BTreeMap<String, Value> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut file = archive.by_index(i).unwrap();
            let name = file.name().unwrap().into_owned();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut file, &mut text).unwrap();
            (name, serde_yaml_ng::from_str(&text).unwrap())
        })
        .collect()
}

/// Edit a package's entries and zip them again.
fn repack(
    package: &[u8],
    edit: impl FnOnce(&mut std::collections::BTreeMap<String, Value>),
) -> Vec<u8> {
    let mut files = package_entries(package);
    edit(&mut files);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, value) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut zip,
            serde_yaml_ng::to_string(&value).unwrap().as_bytes(),
        )
        .unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn edit_yaml(path: &std::path::Path, edit: impl FnOnce(&mut Value)) {
    let mut value: Value = serde_yaml_ng::from_slice(&std::fs::read(path).unwrap()).unwrap();
    edit(&mut value["data"]);
    std::fs::write(path, serde_yaml_ng::to_string(&value).unwrap()).unwrap();
}

// Test-only provider: cookies contain stable IDs, never enabled by the server.
fn member_app(app: &TestApp) -> Router {
    member_app_with(app, |state| state)
}

/// The app on another instance, where the cookie is the ID of the member who asks.
fn member_app_with(app: &TestApp, configure: impl FnOnce(AppState) -> AppState) -> Router {
    struct Identity;
    impl baddiecore::auth::AuthProvider for Identity {
        fn routes(&self) -> Router {
            Router::new()
        }
        fn authorize<'a>(
            &'a self,
            headers: &'a axum::http::HeaderMap,
        ) -> baddiecore::auth::Authorization<'a> {
            Box::pin(async move {
                Ok(baddiecore::auth::Editor {
                    id: headers[header::COOKIE].to_str().unwrap().into(),
                })
            })
        }
    }
    let state = AppState::open_with_auth(
        &app.db.url,
        std::sync::Arc::new(Identity),
        app.media.clone(),
    )
    .unwrap();
    router(configure(state), app._dir.path())
}

async fn members(app: &TestApp) -> Value {
    let current: Value = read(
        call(
            &app.app,
            "GET",
            "/api/admin/organization",
            Some(&app.cookie),
            None::<&Value>,
        )
        .await,
    )
    .await;
    let org = json!({"revision":current["revision"],"members":[
        {"id":"admin","name":"Admin","role":"admin","paths":[],"groups":[]},
        {"id":"editor","name":"Editor","role":"editor","paths":["/other"],"groups":["news"]},
        {"id":"reviewer","name":"Reviewer","role":"reviewer","paths":[],"groups":[]}
    ],"groups":[{"id":"news","name":"News team","paths":["/news"]}]});
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/organization",
        Some(&app.cookie),
        Some(&org),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    read(response).await
}

async fn raw_call(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: &str,
    body: Vec<u8>,
) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::HOST, "example.test")
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/zip")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
}

fn package_names(package: &[u8]) -> Vec<String> {
    let archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut names: Vec<String> = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    names.sort();
    names
}

async fn export_package(app: &TestApp, path: &str) -> Vec<u8> {
    let response = call(
        &app.app,
        "GET",
        &format!("/api/admin/package?path={path}"),
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

async fn send(app: &TestApp, method: &str, uri: &str, body: Option<&Value>) -> StatusCode {
    call(&app.app, method, uri, Some(&app.cookie), body)
        .await
        .status()
}

async fn template(app: &TestApp, id: &str) -> Option<baddiecore::Template> {
    bootstrap(app)
        .await
        .templates
        .into_iter()
        .find(|t| t.id == id)
}

async fn login(app: &Router, username: &str, password: &str) -> Result<String, StatusCode> {
    let response = call(
        app,
        "POST",
        "/api/login",
        None,
        Some(&json!({"username":username,"password":password})),
    )
    .await;
    if response.status() != StatusCode::NO_CONTENT {
        return Err(response.status());
    }
    Ok(session_cookie(&response))
}

fn session_cookie(response: &axum::response::Response) -> String {
    response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

async fn wait_until(publish_at: i64) {
    while unix_now() < publish_at {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

async fn upload(
    app: &Router,
    cookie: &str,
    filename: &str,
    bytes: Vec<u8>,
) -> axum::response::Response {
    raw_call(
        app,
        "POST",
        &format!("/api/admin/media?filename={filename}"),
        cookie,
        bytes,
    )
    .await
}

async fn body_bytes(response: axum::response::Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

/// Passes connections on to MySQL. While `lose_commits` is set, MySQL commits but its
/// answer never arrives, as when the network or MySQL fails at that moment.
struct LossyMySql {
    url: String,
    lose_commits: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl LossyMySql {
    fn new(db: &TestDatabase) -> Self {
        Self::on(std::net::TcpListener::bind("127.0.0.1:0").unwrap(), db)
    }

    fn on(listener: std::net::TcpListener, db: &TestDatabase) -> Self {
        use std::{
            io::{Read, Write},
            net::{Shutdown, TcpStream},
            sync::atomic::{AtomicBool, Ordering::SeqCst},
        };
        let mut url = url::Url::parse(&db.url).unwrap();
        let mysql = (
            url.host_str().unwrap().to_owned(),
            url.port().unwrap_or(3306),
        );
        url.set_host(Some("127.0.0.1")).unwrap();
        url.set_port(Some(listener.local_addr().unwrap().port()))
            .unwrap();
        let lose_commits = std::sync::Arc::new(AtomicBool::new(false));
        let lose = lose_commits.clone();
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let client = client.unwrap();
                let server = TcpStream::connect(&mysql).unwrap();
                let lost = std::sync::Arc::new(AtomicBool::new(false));
                let copy = |mut from: TcpStream, mut to: TcpStream, requests: bool| {
                    let (lose, lost) = (lose.clone(), lost.clone());
                    std::thread::spawn(move || {
                        let mut buffer = [0; 64 * 1024];
                        while let Ok(n @ 1..) = from.read(&mut buffer) {
                            // A query packet: four bytes of header, then 3 and the SQL.
                            if requests && buffer[4..n].starts_with(b"\x03COMMIT") {
                                lost.store(lose.load(SeqCst), SeqCst);
                            }
                            if (!requests && lost.load(SeqCst))
                                || to.write_all(&buffer[..n]).is_err()
                            {
                                break;
                            }
                        }
                        let _ = from.shutdown(Shutdown::Both);
                        let _ = to.shutdown(Shutdown::Both);
                    });
                };
                copy(
                    client.try_clone().unwrap(),
                    server.try_clone().unwrap(),
                    true,
                );
                copy(server, client, false);
            }
        });
        Self {
            url: url.into(),
            lose_commits,
        }
    }
}

const PDF: &[u8] = b"%PDF-1.7\n%%EOF";

/// A valid site path for building `Page` values in tests.
fn path(value: &str) -> SitePath {
    value.parse().unwrap()
}

fn memory() -> baddiecore::media::Store {
    std::sync::Arc::new(object_store::memory::InMemory::new())
}

/// Sets the value at a JSON pointer whose parent exists, adding a missing key.
fn set(target: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    match target.pointer_mut(parent).unwrap() {
        Value::Array(items) => items[key.parse::<usize>().unwrap()] = value,
        object => object[key] = value,
    }
}

/// A component type with every structured field kind, as a connected app would register it.
fn faq_component_type() -> Value {
    json!({"id":"faq", "name":"FAQ", "description":"", "renderer":"external", "fields":[
        {"name":"heading", "label":"Heading", "kind":"text", "required":true},
        {"name":"open", "label":"Open first", "kind":"boolean", "required":false},
        {"name":"limit", "label":"Limit", "kind":"number", "required":false},
        {"name":"updated", "label":"Updated", "kind":"date", "required":false},
        {"name":"tone", "label":"Tone", "kind":"select", "required":false,
            "options":[{"value":"calm", "label":"Calm"}, {"value":"warm", "label":"Warm"}]},
        {"name":"items", "label":"Questions", "kind":"group", "required":true, "fields":[
            {"name":"question", "label":"Question", "kind":"text", "required":true},
            {"name":"answer", "label":"Answer", "kind":"textarea", "required":false},
            {"name":"more", "label":"Read more", "kind":"page", "required":false}]}]})
}

/// What an app gets for `uri` with its content key.
async fn app_reads(app: &TestApp, uri: &str) -> (StatusCode, Value) {
    let response = key_call(&app.app, "GET", uri, CONTENT_KEY, None).await;
    (response.status(), read(response).await)
}

/// Saves the page as `change` leaves it and publishes it.
async fn publish_changed(app: &TestApp, id: &str, change: impl FnOnce(&mut Value)) {
    let url = format!("/api/admin/pages/{id}");
    let mut page = admin_call(app, "GET", &url, None).await;
    change(&mut page);
    let saved = admin_call(app, "PUT", &url, Some(page)).await;
    let revision = json!({"revision": saved["revision"]});
    admin_call(app, "POST", &format!("{url}/publish"), Some(revision)).await;
}

const WEBHOOK_SECRET: &str = "test-webhook-secret-0123456789abcdef";

/// A consuming app's webhook endpoint. It records each request, answers with
/// `status` (200 when 0) and waits while a test holds `hold`.
#[derive(Clone, Default)]
struct Receiver {
    requests: std::sync::Arc<std::sync::Mutex<Vec<(axum::http::HeaderMap, String)>>>,
    arrived: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    status: std::sync::Arc<std::sync::atomic::AtomicU16>,
    hold: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Receiver {
    async fn start() -> (Self, String) {
        use std::sync::atomic::Ordering::SeqCst;
        let receiver = Self::default();
        let state = receiver.clone();
        let app = Router::new().route(
            "/hook",
            axum::routing::post(move |headers: axum::http::HeaderMap, body: String| {
                let state = state.clone();
                async move {
                    state.arrived.fetch_add(1, SeqCst);
                    let _held = state.hold.lock().await;
                    state.requests.lock().unwrap().push((headers, body));
                    match state.status.load(SeqCst) {
                        0 => StatusCode::OK,
                        code => StatusCode::from_u16(code).unwrap(),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook?app=test", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (receiver, url)
    }

    /// Checks each recorded request's signature, then returns its payloads
    /// without the per-delivery `id` and `occurred_at`.
    fn take(&self) -> Vec<Value> {
        use hmac::Mac;
        let requests = std::mem::take(&mut *self.requests.lock().unwrap());
        requests
            .into_iter()
            .map(|(headers, body)| {
                assert_eq!(headers[header::CONTENT_TYPE], "application/json");
                let timestamp = headers["x-baddiecore-timestamp"].to_str().unwrap();
                assert!((unix_now() - timestamp.parse::<i64>().unwrap()).abs() < 60);
                let mut mac =
                    hmac::Hmac::<sha2::Sha256>::new_from_slice(WEBHOOK_SECRET.as_bytes()).unwrap();
                mac.update(format!("{timestamp}.{body}").as_bytes());
                let expected: String = mac
                    .finalize()
                    .into_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                assert_eq!(
                    headers["x-baddiecore-signature"],
                    format!("sha256={expected}").as_str()
                );
                let mut payload: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(
                    headers["x-baddiecore-delivery"],
                    payload["id"].as_str().unwrap()
                );
                assert!(payload["occurred_at"].as_i64().unwrap() <= unix_now());
                let object = payload.as_object_mut().unwrap();
                object.remove("id");
                object.remove("occurred_at");
                payload
            })
            .collect()
    }
}

async fn admin_call(app: &TestApp, method: &str, uri: &str, body: Option<Value>) -> Value {
    let response = call(&app.app, method, uri, Some(&app.cookie), body.as_ref()).await;
    assert!(
        response.status().is_success(),
        "{method} {uri}: {}",
        response.status()
    );
    read(response).await
}

async fn find_page(app: &TestApp, id: &str) -> Page {
    bootstrap(app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}

async fn mcp_setup() -> TestApp {
    let keys =
        baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), Some(COMPONENT_KEY.into()))
            .unwrap()
            .with_preview_url(Some("https://app.example/preview".into()))
            .unwrap();
    setup_with(|state| state.with_headless_keys(keys).with_mcp(true)).await
}

async fn agent_token(app: &TestApp, cookie: &str, write: bool) -> String {
    let body = json!({"name": "CI", "write": write, "days": 30});
    let response = call(
        &app.app,
        "POST",
        "/api/admin/agents",
        Some(cookie),
        Some(&body),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: Value = read(response).await;
    created["token"].as_str().unwrap().to_owned()
}

/// Posts to /mcp as a client of the 2025-11-25 revision would.
async fn mcp(app: &TestApp, token: &str, method: &str, params: Value) -> (StatusCode, Value) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let response = key_call(&app.app, "POST", "/mcp", token, Some(&body)).await;
    let status = response.status();
    (status, read(response).await)
}

/// Calls a tool: its JSON result, or the error text the model would read.
async fn tool(app: &TestApp, token: &str, name: &str, arguments: Value) -> Result<Value, String> {
    let params = json!({"name": name, "arguments": arguments});
    let (status, body) = mcp(app, token, "tools/call", params).await;
    assert_eq!(status, StatusCode::OK, "{name}: {body}");
    let text = body["result"]["content"][0]["text"].as_str().unwrap();
    if body["result"]["isError"] == true {
        Err(text.to_owned())
    } else {
        Ok(serde_json::from_str(text).unwrap())
    }
}

async fn create_id(app: &TestApp, uri: &str, body: Value) -> String {
    let created = admin_call(app, "POST", uri, Some(body)).await;
    created["id"].as_str().unwrap().to_owned()
}

/// Runs the CLI against `app`'s database and the media folder `media`.
fn package_cli(app: &TestApp, media: &std::path::Path, args: &[&str]) -> (bool, String) {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_baddiecore"))
        .args(args)
        .env("DATABASE_URL", &app.db.url)
        .env("BADDIE_MEDIA_STORE", format!("file://{}", media.display()))
        .output()
        .unwrap();
    let text = [result.stdout, result.stderr].concat();
    (
        result.status.success(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

const IMPORTED_IMAGE: &str = "6d0a3a52-5a5c-4c6b-9d38-0c1f3d2b7a10";
