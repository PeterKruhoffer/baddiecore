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

mod common;
use common::TestDatabase;

struct TestApp {
    _dir: TempDir,
    app: Router,
    cookie: String,
    db: TestDatabase,
    media: baddiecore::media::Store,
}

#[tokio::test]
async fn spa_routes_serve_html_with_success_status() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "<html>CMS</html>").unwrap();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        dir.path(),
    );
    for (path, status) in [
        ("/admin", StatusCode::OK),
        ("/about/team", StatusCode::NOT_FOUND),
    ] {
        let response = call(&app, "GET", path, None, None::<&Value>).await;
        assert_eq!(response.status(), status, "{path}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html");
        // The shell names this deploy's assets, so browsers must not reuse an old copy.
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        assert!(response.headers().get(header::LAST_MODIFIED).is_none());
        // Other sites may not frame the editor; public pages stay embeddable.
        let admin = path == "/admin";
        assert_eq!(
            response.headers().get(header::X_FRAME_OPTIONS).is_some(),
            admin,
            "{path}"
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .map(|v| v.to_str().unwrap()),
            admin.then_some("frame-ancestors 'none'"),
            "{path}"
        );
        let body = response.into_body().collect().await.unwrap().to_bytes();
        if path == "/admin" {
            assert_eq!(body.as_ref(), b"<html>CMS</html>");
        }
    }
    // A rollback can put back an index.html older than the browser's copy; a date
    // check would answer 304 and keep the newer shell's missing assets.
    let request = Request::get("/admin")
        .header(header::IF_MODIFIED_SINCE, "Fri, 01 Jan 2100 00:00:00 GMT")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.as_ref(), b"<html>CMS</html>");
}

#[tokio::test]
async fn built_assets_are_precompressed_and_cached_for_good() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "<html>CMS</html>").unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(dir.path().join("assets/app-1a2b.js"), "plain").unwrap();
    std::fs::write(dir.path().join("assets/app-1a2b.js.br"), "brotli").unwrap();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        dir.path(),
    );
    let get = |path: &str, encoding: &str| {
        let request = Request::get(path)
            .header(header::ACCEPT_ENCODING, encoding)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request)
    };
    for (encoding, body, content_encoding) in [
        ("br, gzip", "brotli", Some("br")),
        ("identity", "plain", None),
    ] {
        let response = get("/assets/app-1a2b.js", encoding).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        assert_eq!(response.headers()[header::VARY], "accept-encoding");
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_ENCODING)
                .map(|v| v.to_str().unwrap()),
            content_encoding
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(bytes.as_ref(), body.as_bytes());
    }
    // A missing asset is an error, not the HTML shell cached for a year.
    let response = get("/assets/app-old.js", "br").await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(response.headers().get(header::CACHE_CONTROL).is_none());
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

#[tokio::test]
async fn admin_api_rejects_unauthorized_requests() {
    let app = setup().await;
    let response = call(
        &app.app,
        "GET",
        "/api/admin/bootstrap",
        None,
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // The admin's copied diagnostics quote these so a report matches a server log line.
    let id = response.headers()["x-request-id"].to_str().unwrap();
    assert!(uuid::Uuid::parse_str(id).is_ok(), "{id}");
    assert_eq!(
        response.headers()["x-baddiecore-version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title":"X","slug":"/x","template_id":"homepage"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    // Admin data belongs to one signed-in member; no cache may keep a copy.
    for path in ["/api/admin/bootstrap", "/api/admin/organization"] {
        let response = call(&app.app, "GET", path, Some(&app.cookie), None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "no-store",
            "{path}"
        );
    }
    let upload = Request::post("/api/admin/media?filename=x.png")
        .header(header::COOKIE, &app.cookie)
        .body(Body::from(&b"\x89PNG\r\n\x1a\n...."[..]))
        .unwrap();
    let response = app.app.clone().oneshot(upload).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
}

/// An editor who reads "authentication required" signs in again and loses unsaved text.
#[tokio::test]
async fn a_database_failure_does_not_look_like_a_lost_sign_in() {
    let app = setup().await;
    let mut conn = app.db.admin.get_conn().unwrap();
    let name = &app.db.name;
    conn.query_drop(format!("RENAME TABLE `{name}`.sessions TO `{name}`.away"))
        .unwrap();
    let request = call(
        &app.app,
        "GET",
        "/api/admin/bootstrap",
        Some(&app.cookie),
        None::<&Value>,
    );
    let response = request.await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let error = read::<Value>(response).await["error"].to_string();
    assert!(error.contains("try again"), "{error}");
}

#[tokio::test]
async fn rejects_invalid_components_urls_and_stale_revisions() {
    let app = setup().await;
    let mut page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    page.components[0].fields.remove("title");
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/pages/home",
        Some(&app.cookie),
        Some(&page),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    page.components[0]
        .fields
        .insert("title".into(), "Hello".into());
    page.components[0]
        .fields
        .insert("button_url".into(), "//evil.example/path".into());
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/pages/home",
        Some(&app.cookie),
        Some(&page),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    page.components[0]
        .fields
        .insert("button_url".into(), "https://example.com/path".into());
    // Sharing a cached definition must not skip validation of later instances.
    let mut repeated = page.components[0].clone();
    repeated.id = "second-hero".into();
    repeated.fields.remove("title");
    page.components.push(repeated);
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    page.components
        .last_mut()
        .unwrap()
        .fields
        .insert("title".into(), "Different second title".into());
    let saved: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;
    assert_eq!(saved.revision, 2);
    assert_eq!(
        saved.components.last().unwrap().fields["title"],
        "Different second title"
    );
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/pages/home",
        Some(&app.cookie),
        Some(&page),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn published_snapshot_isolated_from_drafts_and_schema_changes() {
    let app = setup().await;
    let mut page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let published: Page = read(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision":1})),
        )
        .await,
    )
    .await;
    assert_eq!(published.published_revision, Some(1));

    page.title = "Draft title".into();
    let saved: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;
    assert_eq!(saved.revision, 2);
    let public: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=%2F",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(public.page.title, "Home");

    let mut hero = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "hero")
        .unwrap();
    hero.name = "Published hero changed".into();
    let _: ComponentType = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&hero),
        )
        .await,
    )
    .await;
    let public: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=%2F",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(
        public
            .component_types
            .iter()
            .find(|c| c.id == "hero")
            .unwrap()
            .name,
        "Hero"
    );
}

#[tokio::test]
async fn rejects_schema_changes_that_break_drafts() {
    let app = setup().await;
    let mut hero = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "hero")
        .unwrap();
    hero.fields.push(Field {
        name: "new_required".into(),
        label: "New required".into(),
        kind: FieldKind::Text,
        required: true,
        richtext: None,
        options: vec![],
        fields: vec![],
        item_types: vec![],
        templates: vec![],
        display_size: None,
        default: None,
    });
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/component-types/hero",
        Some(&app.cookie),
        Some(&hero),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let mut template = bootstrap(&app)
        .await
        .templates
        .into_iter()
        .find(|t| t.id == "homepage")
        .unwrap();
    template.regions[0].max_components = 1;
    let response = call(
        &app.app,
        "PUT",
        "/api/admin/templates/homepage",
        Some(&app.cookie),
        Some(&template),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn data_and_published_content_persist_after_reopen() {
    let app = setup().await;
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title":"About","slug":"/about","template_id":"homepage"})),
    )
    .await;
    let page: Page = read(response).await;
    let _: Page = read(
        call(
            &app.app,
            "POST",
            &format!("/api/admin/pages/{}/publish", page.id),
            Some(&app.cookie),
            Some(&json!({"revision":1})),
        )
        .await,
    )
    .await;

    // An administrator can already sign in, so a changed bootstrap password is ignored.
    let reopened = router(
        AppState::open(
            &app.db.url,
            Some("changed-password".into()),
            false,
            memory(),
        )
        .unwrap(),
        app._dir.path(),
    );
    let public: Content = read(
        call(
            &reopened,
            "GET",
            "/api/content?slug=%2Fabout",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(public.page.title, "About");
    let login = call(
        &reopened,
        "POST",
        "/api/login",
        None,
        Some(&json!({"username":"admin","password":"changed-password"})),
    )
    .await;
    assert_eq!(login.status(), StatusCode::UNAUTHORIZED);
    // Sessions live in the database and survive restarts.
    assert_eq!(
        call(
            &reopened,
            "GET",
            "/api/admin/bootstrap",
            Some(&app.cookie),
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn slug_and_origin_safety_are_enforced() {
    let app = setup().await;
    for slug in [
        "relative",
        "//host/path",
        "/a/../secret",
        "/x?query",
        "/admin",
        "/API/x",
        "/health/check",
        "/assets/x",
        "/two//parts",
        "/trailing/",
        "/white space",
        "/%2e%2e/secret",
        "/nonascii-é",
    ] {
        let response = call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Unsafe","slug":slug,"template_id":"homepage"})),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "accepted {slug}"
        );
        let error: Value = read(response).await;
        assert!(error["error"].is_string(), "{slug}: {error}");
    }
    let request = Request::builder()
        .method("POST")
        .uri("/api/admin/pages")
        .header(header::HOST, "example.test")
        .header(header::ORIGIN, "https://evil.test")
        .header(header::COOKIE, &app.cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"X","slug":"/x","template_id":"homepage"}"#,
        ))
        .unwrap();
    let response = app.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn url_safety_is_enforced() {
    let app = setup().await;
    let mut page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    for url in [
        "//evil.example/x",
        "https:///missing-host",
        "ftp://example.test/x",
        "https://example.test\\evil",
        "https://example.test/a b",
        "https://example.test/\nnext",
    ] {
        page.components[0]
            .fields
            .insert("button_url".into(), url.into());
        let response = call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "accepted {url:?}"
        );
    }
    for url in [
        "/local/path?x=1",
        "http://example.test",
        "https://example.test/path",
    ] {
        page.components[0]
            .fields
            .insert("button_url".into(), url.into());
        let response = call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "rejected {url:?}");
        page = read(response).await;
    }
}

#[tokio::test]
async fn mysql_paths_are_case_sensitive_and_bounded() {
    let app = setup().await;
    let longest = format!("/{}", "x".repeat(2047));
    for slug in ["/About", "/about", longest.as_str()] {
        let response = call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Æøå 日本語 🦀", "slug":slug, "template_id":"homepage"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let page: Page = read(response).await;
        let response = call(
            &app.app,
            "POST",
            &format!("/api/admin/pages/{}/publish", page.id),
            Some(&app.cookie),
            Some(&json!({"revision":1})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let public: Content = read(
            call(
                &app.app,
                "GET",
                &format!("/api/content?slug={slug}"),
                None,
                None::<&Value>,
            )
            .await,
        )
        .await;
        assert_eq!(public.page.id, page.id);
        assert_eq!(public.page.title, "Æøå 日本語 🦀");
    }
    for (slug, expected) in [
        ("/About".to_owned(), StatusCode::CONFLICT),
        (format!("{longest}x"), StatusCode::BAD_REQUEST),
    ] {
        let response = call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Duplicate", "slug":slug, "template_id":"homepage"})),
        )
        .await;
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test]
async fn publish_conflict_rolls_back_and_delete_cascades() {
    let app = setup().await;
    let mut home = create_test_page(&app, "/original").await;
    let response = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", home.id),
        Some(&app.cookie),
        Some(&json!({"revision":1})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    home.slug = path("/moved");
    let response = call(
        &app.app,
        "PUT",
        &format!("/api/admin/pages/{}", home.id),
        Some(&app.cookie),
        Some(&home),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    // The move kept the live address as an alias. Another page can have it once this one gives it up.
    let mut home: Page = read(response).await;
    assert_eq!(home.aliases, vec![path("/original")]);
    home.aliases.clear();
    let home = save(&app, json!(home)).await;
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title":"Replacement", "slug":"/replacement", "template_id":"homepage"})),
    )
    .await;
    let mut replacement: Page = read(response).await;
    let publish = format!("/api/admin/pages/{}/publish", replacement.id);
    let edit = format!("/api/admin/pages/{}", replacement.id);
    assert_eq!(
        call(
            &app.app,
            "POST",
            &publish,
            Some(&app.cookie),
            Some(&json!({"revision":1}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    replacement.slug = path("/original");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &edit,
            Some(&app.cookie),
            Some(&replacement)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            &publish,
            Some(&app.cookie),
            Some(&json!({"revision":2}))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let draft = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == replacement.id)
        .unwrap();
    assert_eq!(draft.published_revision, Some(1));
    for (slug, id) in [
        ("/original", home.id.as_str()),
        ("/replacement", replacement.id.as_str()),
    ] {
        let public: Content = read(
            call(
                &app.app,
                "GET",
                &format!("/api/content?slug={slug}"),
                None,
                None::<&Value>,
            )
            .await,
        )
        .await;
        assert_eq!(public.page.id, id);
    }
    // Moving the old publication releases the slug; the next publish succeeds.
    assert_eq!(
        call(
            &app.app,
            "POST",
            &format!("/api/admin/pages/{}/publish", home.id),
            Some(&app.cookie),
            Some(&json!({"revision":home.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            &publish,
            Some(&app.cookie),
            Some(&json!({"revision":2}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/replacement",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&app.app, "DELETE", &edit, Some(&app.cookie), None::<&Value>)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/original",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&app.app, "DELETE", &edit, Some(&app.cookie), None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn concurrent_instances_cannot_overwrite_a_revision() {
    let app = setup().await;
    let other = router(
        AppState::open(&app.db.url, Some(PASSWORD.into()), true, memory()).unwrap(),
        app._dir.path(),
    );
    let login = call(
        &other,
        "POST",
        "/api/login",
        None,
        Some(&json!({"username":"admin","password":PASSWORD})),
    )
    .await;
    let cookie = login.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("Secure"));
    let other_cookie = cookie.split(';').next().unwrap().to_owned();
    let mut first = bootstrap(&app).await.pages.remove(0);
    first.title = "First edit".into();
    let mut second = first.clone();
    second.title = "Second edit".into();
    let (a, b) = tokio::join!(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&first)
        ),
        call(
            &other,
            "PUT",
            "/api/admin/pages/home",
            Some(&other_cookie),
            Some(&second)
        ),
    );
    let winner = match (a.status(), b.status()) {
        (StatusCode::OK, StatusCode::CONFLICT) => first.title,
        (StatusCode::CONFLICT, StatusCode::OK) => second.title,
        statuses => panic!("unexpected save results: {statuses:?}"),
    };
    let saved = bootstrap(&app).await.pages.remove(0);
    assert_eq!(saved.revision, 2);
    assert_eq!(saved.title, winner);
}

fn schema(url: &str) -> Vec<(String, String)> {
    let mut conn = Pool::new(Opts::from_url(url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let tables: Vec<String> = conn
        .query("SELECT table_name FROM information_schema.tables WHERE table_schema=DATABASE() ORDER BY table_name")
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let (name, ddl): (String, String) = conn
                .query_first(format!("SHOW CREATE TABLE `{table}`"))
                .unwrap()
                .unwrap();
            (name, ddl)
        })
        .collect()
}

#[test]
fn databases_from_before_versioning_upgrade_to_the_current_schema() {
    let fresh = TestDatabase::new();
    drop(AppState::open(&fresh.url, Some(PASSWORD.into()), false, memory()).unwrap());

    // The schema and data formats from before migrations existed. Keep this fixture unchanged.
    let old = TestDatabase::new();
    let pool = Pool::new(Opts::from_url(&old.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    for statement in [
        "CREATE TABLE IF NOT EXISTS cms_lock(id INT PRIMARY KEY) ENGINE=InnoDB",
        "INSERT IGNORE INTO cms_lock(id) VALUES(1)",
        "CREATE TABLE IF NOT EXISTS components(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS templates(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS pages(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS snapshots(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS route_aliases(slug VARBINARY(2048) PRIMARY KEY, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS organization(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS sync_base(path VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, hash CHAR(64) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS reviews(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS accounts(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, password_hash VARCHAR(255) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS sessions(token_hash CHAR(64) PRIMARY KEY, account_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, expires_at BIGINT NOT NULL, FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "INSERT INTO sync_base(path,hash) VALUES('components/old.yaml',REPEAT('a',64))",
    ] {
        conn.query_drop(statement).unwrap();
    }
    // Fields named like the old keys belong to the editors, on the page and inside a component.
    let kinds = json!([{"name":"blocks","kind":"text"}, {"name":"component_id","kind":"text"}]);
    let values = json!({"blocks":"Tower blocks", "component_id":"c-1"});
    let component =
        json!({"id":"text", "name":"Text", "description":"", "renderer":"text", "fields":kinds});
    let template = json!({"id":"homepage", "name":"Homepage", "description":"", "fields":kinds,
        "regions":[{"name":"main", "allowed_components":["text"], "max_components":3}]});
    let page = json!({"id":"home", "title":"Home", "slug":"/", "template_id":"homepage", "fields":values,
        "blocks":[{"id":"a", "component_id":"text", "region":"main", "fields":values}],
        "revision":1, "published_revision":1});
    let content = json!({"page":page, "template":template, "components":[component]});
    let review = json!({"id":"home", "submission_id":"s", "content":content, "submitted_by":"admin",
        "status":"approved", "feedback":"", "reviewed_by":"admin"});
    for (statement, data) in [
        (
            "INSERT INTO components(id,data) VALUES('text',?)",
            &component,
        ),
        (
            "INSERT INTO templates(id,data) VALUES('homepage',?)",
            &template,
        ),
        (
            "INSERT INTO pages(id,slug,data) VALUES('home','/',?)",
            &page,
        ),
        (
            "INSERT INTO snapshots(page_id,slug,data) VALUES('home','/',?)",
            &content,
        ),
        ("INSERT INTO reviews(id,data) VALUES('home',?)", &review),
    ] {
        conn.exec_drop(statement, (data.to_string(),)).unwrap();
    }

    // Two instances upgrading at once must apply each migration exactly once.
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                drop(AppState::open(&old.url, Some(PASSWORD.into()), false, memory()).unwrap())
            });
        }
    });
    assert_eq!(schema(&old.url), schema(&fresh.url));
    let versions = "SELECT version FROM schema_migrations ORDER BY version";
    let fresh_versions: Vec<i64> = Pool::new(Opts::from_url(&fresh.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query(versions)
        .unwrap();
    assert!(!fresh_versions.is_empty());
    assert_eq!(conn.query::<i64, _>(versions).unwrap(), fresh_versions);
    let mut stored = |query: &str| -> Value {
        serde_json::from_str(&conn.query_first::<String, _>(query).unwrap().unwrap()).unwrap()
    };
    let draft = stored("SELECT data FROM pages");
    assert_eq!(
        draft["components"],
        json!([{"id":"a", "type_id":"text", "region":"main", "fields":values}])
    );
    assert_eq!(draft["fields"], values);
    assert!(draft.get("blocks").is_none());
    let live = stored("SELECT data FROM snapshots");
    assert_eq!(live["page"], draft);
    assert_eq!(live["component_types"], json!([component]));
    assert_eq!(live["template"], stored("SELECT data FROM templates"));
    assert_eq!(
        live["template"]["regions"],
        json!([{"name":"main", "allowed_component_types":["text"], "max_components":3}])
    );
    assert_eq!(stored("SELECT data FROM reviews")["content"], live);
    // Old export folders have another format, so nothing may count as already synced.
    assert_eq!(
        conn.query_first::<i64, _>("SELECT COUNT(*) FROM sync_base")
            .unwrap(),
        Some(0)
    );
}

#[test]
fn an_upgrade_interrupted_after_any_schema_change_continues_at_the_next_start() {
    let fresh = TestDatabase::new();
    drop(AppState::open(&fresh.url, Some(PASSWORD.into()), false, memory()).unwrap());
    let db = TestDatabase::new();
    let mut conn = db.admin.get_conn().unwrap();
    let name = &db.name;
    conn.query_drop(format!(
        "CREATE TABLE `{name}`.schema_migrations(version INT PRIMARY KEY) ENGINE=InnoDB"
    ))
    .unwrap();
    let last: i64 = conn
        .query_first(format!(
            "SELECT MAX(version) FROM `{}`.schema_migrations",
            fresh.name
        ))
        .unwrap()
        .unwrap();
    // MySQL commits a schema change at once, so a server can stop before it records the
    // change. Refusing the record leaves the database exactly as that does.
    for version in 1..=last {
        conn.query_drop(format!("DROP TRIGGER IF EXISTS `{name}`.stop"))
            .unwrap();
        conn.query_drop(format!(
            "CREATE TRIGGER `{name}`.stop BEFORE INSERT ON `{name}`.schema_migrations FOR EACH ROW \
             IF NEW.version={version} THEN SIGNAL SQLSTATE '45000'; END IF"
        ))
        .unwrap();
        assert!(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).is_err());
        let applied: Option<i64> = conn
            .query_first(format!(
                "SELECT COALESCE(MAX(version),0) FROM `{name}`.schema_migrations"
            ))
            .unwrap();
        assert_eq!(applied, Some(version - 1), "stuck at migration {version}");
    }
    conn.query_drop(format!("DROP TRIGGER `{name}`.stop"))
        .unwrap();
    drop(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap());
    assert_eq!(schema(&db.url), schema(&fresh.url));
}

#[test]
fn startup_requires_a_connection_for_every_database_job() {
    let db = TestDatabase::new();
    let small = db.url.replace("pool_max=32", "pool_max=31");
    let error = AppState::open(&small, Some(PASSWORD.into()), false, memory())
        .err()
        .expect("pool_max=31 was accepted");
    assert!(
        error.contains("pool_max") && error.contains("32"),
        "{error}"
    );
    // Without pool_max the driver default of 100 applies.
    let default = db.url.split('?').next().unwrap();
    drop(AppState::open(default, Some(PASSWORD.into()), false, memory()).unwrap());
}

#[tokio::test]
async fn connections_mysql_closed_while_idle_are_replaced() {
    let db = TestDatabase::new();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        tempfile::tempdir().unwrap().path(),
    );
    let health = || call(&app, "GET", "/health", None, None::<&Value>);
    assert_eq!(health().await.status(), StatusCode::OK);
    // As MySQL does after wait_timeout or a restart.
    let mut admin = db.admin.get_conn().unwrap();
    let ids: Vec<u64> = admin
        .exec(
            "SELECT id FROM information_schema.processlist WHERE db=?",
            (&db.name,),
        )
        .unwrap();
    assert!(!ids.is_empty());
    for id in ids {
        admin.query_drop(format!("KILL {id}")).unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(health().await.status(), StatusCode::OK);
}

#[test]
fn a_server_that_starts_before_mysql_waits_for_it() {
    use std::io::{BufRead, BufReader};
    let db = TestDatabase::new();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap();
    drop(free);
    let mut url = url::Url::parse(&db.url).unwrap();
    url.set_port(Some(address.port())).unwrap();
    let media = tempfile::tempdir().unwrap();
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_baddiecore"))
        .env("DATABASE_URL", url.as_str())
        .env("BADDIE_BIND", "127.0.0.1:0")
        .env("BADDIE_ADMIN_PASSWORD", PASSWORD)
        .env(
            "BADDIE_MEDIA_STORE",
            format!("file://{}", media.path().display()),
        )
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(server.stderr.take().unwrap());
    let mut line = String::new();
    log.read_line(&mut line).unwrap();
    assert!(line.starts_with("waiting for MySQL"), "{line}");
    let _mysql = LossyMySql::on(std::net::TcpListener::bind(address).unwrap(), &db);
    line.clear();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    server.kill().unwrap();
    server.wait().unwrap();
    assert!(line.starts_with("listening"), "{line}");
}

/// Until the old server stops, a deploy on one machine cannot start the new one.
#[cfg(unix)]
#[test]
fn a_stalled_visitor_does_not_keep_the_server_from_stopping() {
    use std::{
        io::{BufRead, BufReader, Write},
        time::{Duration, Instant},
    };
    let db = TestDatabase::new();
    let media = tempfile::tempdir().unwrap();
    // Dropping the listener frees a port that nothing else uses.
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_baddiecore"))
        .env("DATABASE_URL", &db.url)
        .env("BADDIE_BIND", address.to_string())
        .env("BADDIE_ADMIN_PASSWORD", PASSWORD)
        .env(
            "BADDIE_MEDIA_STORE",
            format!("file://{}", media.path().display()),
        )
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("listening"), "{line}");
    let mut visitor = std::net::TcpStream::connect(address).unwrap();
    visitor.write_all(b"GET / HTTP/1.1\r\nHo").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let pid = server.id().to_string();
    let told = std::process::Command::new("kill").arg(pid).status();
    assert!(told.unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(8);
    let stopped = loop {
        match server.try_wait().unwrap() {
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            stopped => break stopped,
        }
    };
    let _ = server.kill();
    assert!(stopped.expect("still running after 8 seconds").success());
}

/// Without probes, a job whose MySQL machine vanished would hold its slot for good.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn idle_mysql_connections_are_probed() {
    let app = setup().await;
    let mysql = LossyMySql::new(&app.db);
    let port = url::Url::parse(&mysql.url).unwrap().port().unwrap();
    let _state = AppState::open(&mysql.url, None, false, memory()).unwrap();
    // Fields: number, local address, remote address, state, queues, then the running timer,
    // which is 02 for keepalive.
    let sockets = std::fs::read_to_string("/proc/net/tcp").unwrap();
    let timers: Vec<&str> = sockets
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields[2].ends_with(&format!(":{port:04X}")) && fields[3] == "01")
        .map(|fields| &fields[5][..2])
        .collect();
    assert!(
        !timers.is_empty() && timers.iter().all(|timer| *timer == "02"),
        "{timers:?}"
    );
}

/// A server whose machine dies during a save holds the CMS lock until MySQL ends its
/// connection, and until then no other server can save.
#[tokio::test]
async fn mysql_soon_ends_the_save_of_a_server_that_died() {
    let app = setup().await;
    let mut conn = app.db.admin.get_conn().unwrap();
    let name = &app.db.name;
    for statement in [
        format!("CREATE TABLE `{name}`.seen(seconds INT)"),
        format!(
            "CREATE TRIGGER `{name}`.seen BEFORE INSERT ON `{name}`.pages FOR EACH ROW \
             INSERT INTO seen(seconds) VALUES(@@SESSION.wait_timeout)"
        ),
    ] {
        conn.query_drop(statement).unwrap();
    }
    create_test_page(&app, "/saved").await;
    let seconds: Option<u32> = conn
        .query_first(format!("SELECT seconds FROM `{name}`.seen"))
        .unwrap();
    assert!(seconds.is_some_and(|seconds| seconds <= 60), "{seconds:?}");
}

#[test]
fn failed_seed_rolls_back_all_inserts() {
    let db = TestDatabase::new();
    drop(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap());
    let pool = Pool::new(Opts::from_url(&db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    for statement in [
        "DELETE FROM pages",
        "DELETE FROM templates",
        "DELETE FROM component_types",
        "INSERT INTO templates(id,data) VALUES('homepage','{}')",
    ] {
        conn.query_drop(statement).unwrap();
    }
    assert!(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).is_err());
    assert_eq!(
        conn.query_first::<i64, _>("SELECT COUNT(*) FROM component_types")
            .unwrap(),
        Some(0)
    );
}

#[tokio::test]
async fn public_reads_and_health_do_not_wait_for_editorial_transactions() {
    let app = setup().await;
    let page = bootstrap(&app).await.pages.remove(0);
    assert_eq!(
        call(
            &app.app,
            "POST",
            &format!("/api/admin/pages/{}/publish", page.id),
            Some(&app.cookie),
            Some(&json!({"revision":page.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    let mut tx = conn.start_transaction(mysql::TxOpts::default()).unwrap();
    tx.query_drop("SELECT id FROM cms_lock WHERE id=1 FOR UPDATE")
        .unwrap();
    // An uncommitted publication must not replace the public snapshot.
    tx.query_drop("DELETE FROM snapshots").unwrap();
    for path in ["/health", "/api/content?slug=/"] {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            call(&app.app, "GET", path, None, None::<&Value>),
        )
        .await
        .expect("public read waited on the CMS lock");
        assert_eq!(response.status(), StatusCode::OK);
        if path.starts_with("/api/content") {
            let content: Content = read(response).await;
            assert_eq!(content.page.id, page.id);
            assert_eq!(content.page.published_revision, Some(page.revision));
        }
    }
    // These only read, from a snapshot, so a held lock does not delay them.
    for path in ["bootstrap", "organization", "package?path=/"] {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            call(
                &app.app,
                "GET",
                &format!("/api/admin/{path}"),
                Some(&app.cookie),
                None::<&Value>,
            ),
        )
        .await
        .unwrap_or_else(|_elapsed| panic!("{path} waited on the CMS lock"));
        assert_eq!(response.status(), StatusCode::OK, "{path}");
    }
    let publish = format!("/api/admin/pages/{}/publish", page.id);
    let body = json!({"revision":page.revision});
    let editorial = call(&app.app, "POST", &publish, Some(&app.cookie), Some(&body));
    tokio::pin!(editorial);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut editorial)
            .await
            .is_err()
    );
    tx.rollback().unwrap();
    assert_eq!(editorial.await.status(), StatusCode::OK);
}

#[tokio::test]
async fn editorial_lock_contention_leaves_public_site_available() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), "<html>CMS</html>").unwrap();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        dir.path(),
    );
    let login = call(
        &app,
        "POST",
        "/api/login",
        None,
        Some(&json!({"username":"admin","password":PASSWORD})),
    )
    .await;
    let cookie = login.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let mut boot: Bootstrap = read(
        call(
            &app,
            "GET",
            "/api/admin/bootstrap",
            Some(&cookie),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert!(!boot.app_preview, "no BADDIE_PREVIEW_URL, so no app canvas");
    let page = boot.pages.remove(0);
    let publish = format!("/api/admin/pages/{}/publish", page.id);
    let body = json!({"revision":page.revision});
    assert_eq!(
        call(&app, "POST", &publish, Some(&cookie), Some(&body))
            .await
            .status(),
        StatusCode::OK
    );

    let pool = Pool::new(Opts::from_url(&db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    let mut tx = conn.start_transaction(mysql::TxOpts::default()).unwrap();
    tx.query_drop("SELECT id FROM cms_lock WHERE id=1 FOR UPDATE")
        .unwrap();
    let mut queued = Vec::new();
    for _ in 0..16 {
        let (app, cookie) = (app.clone(), cookie.clone());
        let (publish, body) = (publish.clone(), body.clone());
        queued.push(tokio::spawn(async move {
            call(&app, "POST", &publish, Some(&cookie), Some(&body))
                .await
                .status()
        }));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let waiting = "SELECT COUNT(*) FROM information_schema.processlist \
        WHERE db=? AND info LIKE 'SELECT id FROM cms_lock%'";
    let mut probe = pool.get_conn().unwrap();
    while probe.exec_first::<i64, _, _>(waiting, (&db.name,)).unwrap() != Some(16) {
        assert!(
            std::time::Instant::now() < deadline,
            "admin requests never queued on the lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Editorial capacity is full, so one more request waits for its turn.
    let extra = call(&app, "POST", &publish, Some(&cookie), Some(&body));
    tokio::pin!(extra);
    let refused = tokio::time::timeout(std::time::Duration::from_millis(100), &mut extra).await;
    assert!(refused.is_err(), "refused at once: {refused:?}");

    for path in ["/health", "/api/content?slug=/", "/about", "/"] {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            call(&app, "GET", path, None, None::<&Value>),
        )
        .await
        .expect("public request waited on the CMS lock");
        // /about is unpublished, so it answers 404 without waiting either.
        let expected = if path == "/about" {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        assert_eq!(response.status(), expected, "{path}");
    }
    tx.rollback().unwrap();
    for request in queued {
        assert_eq!(request.await.unwrap(), StatusCode::OK);
    }
    assert_eq!(extra.await.status(), StatusCode::OK);
}

#[tokio::test]
async fn live_content_is_served_from_memory_until_a_change_on_any_server() {
    let app = headless_setup().await;
    let keys =
        baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), Some(COMPONENT_KEY.into()))
            .unwrap();
    // Readers use another server than the one that editors change content on.
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_headless_keys(keys);
    let reader = router(state.clone(), dir.path());
    let get = async |uri: &str| {
        let response = key_call(&reader, "GET", uri, CONTENT_KEY, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        read::<Value>(response).await
    };
    let status = async |uri: &str| {
        key_call(&reader, "GET", uri, CONTENT_KEY, None)
            .await
            .status()
    };
    let revision = |n: &Value| Some(json!({"revision": n}));
    let titles = |pages: &Value| -> Vec<String> {
        let pages = pages.as_array().unwrap().iter();
        pages
            .map(|page| page["title"].as_str().unwrap().to_owned())
            .collect()
    };

    let mut page = serde_json::to_value(create_test_page(&app, "/news").await).unwrap();
    page["title"] = json!("First");
    let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let mut page = admin_call(&app, "PUT", &url, Some(page)).await;
    let publish = format!("{url}/publish");
    admin_call(&app, "POST", &publish, revision(&page["revision"])).await;
    let content = "/api/headless/content?slug=/news";
    let built = key_call(&reader, "GET", content, CONTENT_KEY, None).await;
    assert_eq!(titles(&get("/api/headless/pages").await), ["First"]);

    // A change that bypasses Baddiecore shows whether MySQL is read again.
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    pool.get_conn()
        .unwrap()
        .query_drop("UPDATE snapshots SET data=JSON_SET(data,'$.page.title','By hand')")
        .unwrap();
    page["title"] = json!("Second");
    let page = admin_call(&app, "PUT", &url, Some(page)).await;
    let stored = key_call(&reader, "GET", content, CONTENT_KEY, None).await;
    for name in ["content-type", "cache-control", "x-baddiecore-version"] {
        assert_eq!(built.headers()[name], stored.headers()[name]);
    }
    let id = "x-request-id";
    assert_ne!(built.headers()[id], stored.headers()[id]);
    let stored = read::<Value>(stored).await;
    assert_eq!(stored, read::<Value>(built).await);
    assert_eq!(stored["page"]["title"], "First", "a draft save cleared it");
    let refused = key_call(&reader, "GET", content, COMPONENT_KEY, None).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    admin_call(&app, "POST", &publish, revision(&page["revision"])).await;
    assert_eq!(get(content).await["page"]["title"], "Second");
    assert_eq!(titles(&get("/api/headless/pages").await), ["Second"]);

    // Items: publish, unpublish and delete.
    let kind = json!({"name":"Footer", "description":"", "fields":[]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let item = json!({"type_id":"footer", "name":"Footer", "fields":{}});
    let item = admin_call(&app, "POST", "/api/admin/items", Some(item)).await;
    let id = item["id"].as_str().unwrap();
    let (item_url, live_url) = (
        format!("/api/admin/items/{id}"),
        format!("/api/headless/items/{id}"),
    );
    let list = "/api/headless/items";
    assert_eq!(get(list).await["total"], 0);
    admin_call(
        &app,
        "POST",
        &format!("{item_url}/publish"),
        revision(&json!(1)),
    )
    .await;
    assert_eq!(get(list).await["total"], 1);
    get(&live_url).await;
    admin_call(&app, "POST", &format!("{item_url}/unpublish"), None).await;
    assert_eq!(status(&live_url).await, StatusCode::NOT_FOUND);
    admin_call(
        &app,
        "POST",
        &format!("{item_url}/publish"),
        revision(&json!(1)),
    )
    .await;
    get(&live_url).await;
    assert_eq!(
        send(&app, "DELETE", &item_url, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(status(&live_url).await, StatusCode::NOT_FOUND);

    // Pages: unpublish, expiry and delete.
    let again = async || {
        admin_call(&app, "POST", &publish, revision(&page["revision"])).await;
        get(content).await;
    };
    admin_call(&app, "POST", &format!("{url}/unpublish"), None).await;
    assert_eq!(status(content).await, StatusCode::NOT_FOUND);
    again().await;
    pool.get_conn()
        .unwrap()
        .query_drop("UPDATE snapshots SET unpublish_at=1,expiry_set_by='admin'")
        .unwrap();
    assert_eq!(state.publish_due().await.unwrap(), 1);
    assert_eq!(status(content).await, StatusCode::NOT_FOUND);
    again().await;
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(status(content).await, StatusCode::NOT_FOUND);
}

/// Servers trust the live version they last read for a moment, so a change must not be
/// reported, by its answer or by its webhook, while any of them may still trust the old one.
#[tokio::test]
async fn a_read_that_follows_an_answer_or_a_webhook_gets_the_new_content() {
    const CONTENT: &str = "/api/headless/content?slug=/news";
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let open = || AppState::open(&app.db.url, None, false, memory()).unwrap();
    let keys = baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), None).unwrap();
    let reader = router(open().with_headless_keys(keys), dir.path());
    let live_revision = {
        let reader = reader.clone();
        move || {
            let reader = reader.clone();
            async move {
                let response = key_call(&reader, "GET", CONTENT, CONTENT_KEY, None).await;
                match response.status() {
                    StatusCode::NOT_FOUND => None,
                    _ => read::<Value>(response).await["page"]["revision"].as_i64(),
                }
            }
        }
    };

    // The app that receives webhooks reads the page at once, as a site build does.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let hook = axum::routing::post({
        let (seen, live_revision) = (seen.clone(), live_revision.clone());
        move |body: String| async move {
            let event: Value = serde_json::from_str(&body).unwrap();
            let live = live_revision().await;
            seen.lock()
                .unwrap()
                .push((event["revision"].as_i64(), live));
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(Some(url.clone()), Some(WEBHOOK_SECRET.into()), None)
            .unwrap()
    };
    let editor = open().with_webhooks(hooks());
    let editing = router(editor.clone(), dir.path());
    let worker = open().with_webhooks(hooks());
    let mut background = tokio::task::JoinSet::new();
    background.spawn(async move {
        axum::serve(listener, Router::new().route("/hook", hook))
            .await
            .unwrap()
    });
    // Finds each delivery as soon as its change commits, before the editor has an answer.
    background.spawn(async move {
        loop {
            worker.deliver_due_webhooks().await.unwrap();
        }
    });
    // Other visitors keep the reader's version as recent as it gets.
    background.spawn({
        let live_revision = live_revision.clone();
        async move {
            loop {
                live_revision().await;
                tokio::time::sleep(std::time::Duration::from_micros(200)).await;
            }
        }
    });

    let mut page = serde_json::to_value(create_test_page(&app, "/news").await).unwrap();
    let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let hooks_seen = async |count: usize| {
        while seen.lock().unwrap().len() < count {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    };
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    for n in 0..20 {
        page = admin_call(&app, "PUT", &url, Some(page)).await;
        let body = json!({"revision": page["revision"]});
        let publish = format!("{url}/publish");
        let answer = call(&editing, "POST", &publish, Some(&app.cookie), Some(&body)).await;
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(live_revision().await, page["revision"].as_i64());

        pool.get_conn()
            .unwrap()
            .query_drop("UPDATE snapshots SET unpublish_at=1,expiry_set_by='admin'")
            .unwrap();
        // Let the publication's webhook arrive while the page is live.
        hooks_seen(2 * n + 1).await;
        assert_eq!(editor.publish_due().await, Ok(1));
        assert_eq!(live_revision().await, None);
        hooks_seen(2 * n + 2).await;
    }
    for (sent, live) in seen.lock().unwrap().iter() {
        assert_eq!(sent, live, "a webhook's receiver read other content");
    }
}

#[tokio::test]
async fn bursts_of_public_reads_queue_and_a_stalled_database_answers_503() {
    let app = setup().await;
    let page = bootstrap(&app).await.pages.remove(0);
    let publish = format!("/api/admin/pages/{}/publish", page.id);
    let body = json!({"revision":page.revision});
    assert_eq!(
        call(&app.app, "POST", &publish, Some(&app.cookie), Some(&body))
            .await
            .status(),
        StatusCode::OK
    );
    // Each read has its own URL, so none is answered from memory.
    let read_at_once = |round: &str| {
        let mut reads = tokio::task::JoinSet::new();
        for n in 0..60 {
            let app = app.app.clone();
            let uri = format!("/api/content?slug=/&n={round}{n}");
            reads
                .spawn(async move { call(&app, "GET", &uri, None, None::<&Value>).await.status() });
        }
        reads
    };
    assert_eq!(read_at_once("a").join_all().await, [StatusCode::OK; 60]);

    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    conn.query_drop("LOCK TABLES snapshots WRITE").unwrap();
    let mut reads = read_at_once("b");
    // The reads that hold no slot give up; the others wait for MySQL.
    let first = tokio::time::timeout(std::time::Duration::from_secs(5), reads.join_next())
        .await
        .expect("a read queued without a limit");
    assert_eq!(first.unwrap().unwrap(), StatusCode::SERVICE_UNAVAILABLE);
    conn.query_drop("UNLOCK TABLES").unwrap();
    assert!(reads.join_all().await.contains(&StatusCode::OK));
}

/// One read checks the live version for all that wait, so its client must not take them along.
#[tokio::test]
async fn a_client_that_leaves_does_not_fail_the_reads_that_waited_with_it() {
    let app = setup().await;
    let page = bootstrap(&app).await.pages.remove(0);
    let publish = format!("/api/admin/pages/{}/publish", page.id);
    let body = json!({"revision":page.revision});
    let published = call(&app.app, "POST", &publish, Some(&app.cookie), Some(&body)).await;
    assert_eq!(published.status(), StatusCode::OK);

    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    conn.query_drop("LOCK TABLES live_version WRITE").unwrap();
    let read = || {
        let app = app.app.clone();
        tokio::spawn(async move {
            call(&app, "GET", "/api/content?slug=/", None, None::<&Value>)
                .await
                .status()
        })
    };
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(100));
    let leaves = read();
    pause().await;
    let mut waiting = tokio::task::JoinSet::new();
    for _ in 0..20 {
        waiting.spawn(read());
    }
    pause().await;
    leaves.abort();
    pause().await;
    conn.query_drop("UNLOCK TABLES").unwrap();
    for status in waiting.join_all().await {
        assert_eq!(status.unwrap(), StatusCode::OK);
    }
}

#[tokio::test]
async fn stalled_session_writes_leave_public_site_available() {
    let app = setup().await;
    let page = bootstrap(&app).await.pages.remove(0);
    let publish = format!("/api/admin/pages/{}/publish", page.id);
    let body = json!({"revision":page.revision});
    assert_eq!(
        call(&app.app, "POST", &publish, Some(&app.cookie), Some(&body))
            .await
            .status(),
        StatusCode::OK
    );
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    let mut tx = conn.start_transaction(mysql::TxOpts::default()).unwrap();
    // Stands in for any slow write to sessions: every sign-out now waits on MySQL.
    tx.query_drop("SELECT token_hash FROM sessions FOR UPDATE")
        .unwrap();
    let mut flood = Vec::new();
    for _ in 0..64 {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        flood.push(tokio::spawn(async move {
            call(&app, "POST", "/api/logout", Some(&cookie), None::<&Value>)
                .await
                .status()
        }));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let waiting = "SELECT COUNT(*) FROM information_schema.processlist \
        WHERE db=? AND info LIKE 'DELETE FROM sessions%'";
    let mut probe = pool.get_conn().unwrap();
    while probe
        .exec_first::<i64, _, _>(waiting, (&app.db.name,))
        .unwrap()
        .unwrap()
        == 0
    {
        assert!(
            std::time::Instant::now() < deadline,
            "sign-outs never queued on the session rows"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Give the rest of the flood time to reach the database too.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    for path in ["/health", "/api/content?slug=/"] {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            call(&app.app, "GET", path, None, None::<&Value>),
        )
        .await
        .expect("public request waited for a connection held by sign-outs");
        assert_eq!(response.status(), StatusCode::OK, "{path}");
    }
    tx.rollback().unwrap();
    for request in flood {
        assert_eq!(request.await.unwrap(), StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
async fn custom_auth_guards_cms_without_affecting_public_content() {
    use baddiecore::auth::{AuthProvider, Authorization, Editor};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    struct CustomAuth {
        allow: AtomicBool,
        calls: AtomicUsize,
    }
    impl AuthProvider for CustomAuth {
        fn routes(&self) -> Router {
            Router::new().route(
                "/api/auth/config",
                axum::routing::get(|| async {
                    axum::Json(json!({"method":"redirect", "label":"Company login"}))
                }),
            )
        }
        fn authorize<'a>(&'a self, _: &'a axum::http::HeaderMap) -> Authorization<'a> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if self.allow.load(Ordering::SeqCst) {
                    Ok(Editor {
                        id: "custom-editor".into(),
                    })
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            })
        }
    }
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(CustomAuth {
        allow: AtomicBool::new(false),
        calls: AtomicUsize::new(0),
    });
    let app = router(
        AppState::open_with_auth(&db.url, provider.clone(), memory()).unwrap(),
        dir.path(),
    );
    assert_eq!(
        call(&app, "GET", "/api/auth/config", None, None::<&Value>)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "GET", "/api/content?slug=/", None, None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        call(&app, "GET", "/api/admin/bootstrap", None, None::<&Value>)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    provider.allow.store(true, Ordering::SeqCst);
    assert_eq!(
        call(&app, "GET", "/api/admin/bootstrap", None, None::<&Value>)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/pages")
                .header(header::HOST, "cms.example")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn aliases_redirect_only_after_publication_and_follow_the_published_path() {
    let app = setup().await;
    let mut page = create_test_page(&app, "/shop/campaign-2026").await;
    page.aliases = vec![path("/summer-sale"), path("/Sale")];
    let url = format!("/api/admin/pages/{}", page.id);
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    assert_ne!(
        call(&app.app, "GET", "/summer-sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    let publish_url = format!("{url}/publish");
    page = read(
        call(
            &app.app,
            "POST",
            &publish_url,
            Some(&app.cookie),
            Some(&json!({"revision":page.revision})),
        )
        .await,
    )
    .await;
    for method in ["GET", "HEAD"] {
        let response = call(
            &app.app,
            method,
            "/summer-sale?utm_source=email&x=%2F",
            None,
            None::<&Value>,
        )
        .await;
        assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(
            response.headers()[header::LOCATION],
            "/shop/campaign-2026?utm_source=email&x=%2F"
        );
        // A page can move back, and a browser that kept the redirect would then loop.
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        assert!(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty()
        );
    }
    // The content API names the page's address, and answers every other miss without one.
    for (slug, moved_to) in [
        ("/summer-sale", json!("/shop/campaign-2026")),
        ("/summer-sale/child", Value::Null),
    ] {
        let uri = format!("/api/content?slug={slug}");
        let response = call(&app.app, "GET", &uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["moved_to"], moved_to, "{slug}");
    }
    for path in [
        "/sale",
        "/summer-sale/child",
        "/shop/campaign-2026",
        "/health",
        "/admin",
    ] {
        assert_ne!(
            call(&app.app, "GET", path, None, None::<&Value>)
                .await
                .status(),
            StatusCode::MOVED_PERMANENTLY
        );
    }
    assert_ne!(
        call(&app.app, "POST", "/summer-sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    page.slug = path("/shop/autumn");
    page.aliases = vec![path("/summer-sale"), path("/shop/campaign-2026")];
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    assert_eq!(
        call(&app.app, "GET", "/summer-sale", None, None::<&Value>)
            .await
            .headers()[header::LOCATION],
        "/shop/campaign-2026"
    );
    page = read(
        call(
            &app.app,
            "POST",
            &publish_url,
            Some(&app.cookie),
            Some(&json!({"revision":page.revision})),
        )
        .await,
    )
    .await;
    // An app of its own learns from the 404 where an alias leads.
    for (slug, moved_to) in [
        ("/summer-sale", json!("/shop/autumn")),
        ("/shop/campaign-2026", json!("/shop/autumn")),
        ("/Sale", Value::Null),
    ] {
        let uri = format!("/api/content?slug={slug}");
        let response = call(&app.app, "GET", &uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = read(response).await;
        assert_eq!(body["error"], "not found");
        assert_eq!(body["moved_to"], moved_to, "{slug}");
    }
    let reopened = router(
        AppState::open(&app.db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        app._dir.path(),
    );
    for path in ["/summer-sale", "/shop/campaign-2026"] {
        let response = call(&reopened, "GET", path, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(response.headers()[header::LOCATION], "/shop/autumn");
    }
    assert_ne!(
        call(&app.app, "GET", "/Sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    page.aliases.clear();
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    assert_eq!(
        call(&app.app, "GET", "/summer-sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    page = read(
        call(
            &app.app,
            "POST",
            &publish_url,
            Some(&app.cookie),
            Some(&json!({"revision":page.revision})),
        )
        .await,
    )
    .await;
    assert_ne!(
        call(&app.app, "GET", "/summer-sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    page.aliases.push(path("/autumn-sale"));
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    assert_eq!(
        call(
            &app.app,
            "POST",
            &publish_url,
            Some(&app.cookie),
            Some(&json!({"revision":page.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app.app, "DELETE", &url, Some(&app.cookie), None::<&Value>)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_ne!(
        call(&app.app, "GET", "/autumn-sale", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
}

#[tokio::test]
async fn aliases_reject_unsafe_paths_collisions_and_imports_atomically() {
    let app = setup().await;
    let mut first = create_test_page(&app, "/first").await;
    let mut second = create_test_page(&app, "/second").await;
    let first_url = format!("/api/admin/pages/{}", first.id);
    let second_url = format!("/api/admin/pages/{}", second.id);
    for aliases in [
        vec!["/first"],
        vec!["/dup", "/dup"],
        vec!["//evil.test"],
        vec!["/Admin/x"],
        vec!["/api/x"],
        vec!["/assets/x"],
        vec!["/health/x"],
        vec!["/bad?x=1"],
        vec!["/bad\r\nLocation: evil"],
        vec!["relative"],
        vec!["/trailing/"],
        vec!["/ümlaut"],
        vec!["/bad//path"],
    ] {
        // Invalid paths cannot be built as a SitePath, so send them as raw JSON.
        let mut invalid = serde_json::to_value(&first).unwrap();
        invalid["aliases"] = json!(aliases);
        assert_eq!(
            call(
                &app.app,
                "PUT",
                &first_url,
                Some(&app.cookie),
                Some(&invalid)
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let mut invalid = serde_json::to_value(&first).unwrap();
    invalid["aliases"] = json!([format!("/{}", "a".repeat(2048))]);
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &first_url,
            Some(&app.cookie),
            Some(&invalid)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let mut invalid = first.clone();
    invalid.aliases = vec![path("/second")];
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &first_url,
            Some(&app.cookie),
            Some(&invalid)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    first.aliases = vec![path("/offer")];
    first = read(call(&app.app, "PUT", &first_url, Some(&app.cookie), Some(&first)).await).await;
    second.aliases = vec![path("/offer")];
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &second_url,
            Some(&app.cookie),
            Some(&second)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    second.aliases.clear();
    second.slug = path("/offer");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &second_url,
            Some(&app.cookie),
            Some(&second)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Collision","slug":"/offer","template_id":"homepage"}))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            &format!("{first_url}/publish"),
            Some(&app.cookie),
            Some(&json!({"revision":first.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    first.slug = path("/renamed");
    first.aliases.clear();
    let _: Page =
        read(call(&app.app, "PUT", &first_url, Some(&app.cookie), Some(&first)).await).await;
    second.slug = path("/second");
    // Neither a live alias nor a live page path can be claimed by another draft alias.
    for path in ["/offer", "/first"] {
        second.aliases = vec![path.parse().unwrap()];
        assert_eq!(
            call(
                &app.app,
                "PUT",
                &second_url,
                Some(&app.cookie),
                Some(&second)
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );
    }
    let package = export_package(&app, "/second").await;
    let entry = format!("pages/{}.yaml", second.id);
    let with_aliases = |aliases: Value| {
        repack(&package, |files| {
            files.get_mut(&entry).unwrap()["data"]["aliases"] = aliases
        })
    };
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    let install = |body| raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, body);
    let response = install(with_aliases(json!(["/offer"]))).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    assert_eq!(
        call(&app.app, "GET", "/offer", None, None::<&Value>)
            .await
            .headers()[header::LOCATION],
        "/first"
    );
    let response = install(with_aliases(json!(["/valid-import"]))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let exported = &package_entries(&export_package(&app, "/second").await)[&entry];
    assert_eq!(exported["data"]["aliases"], json!(["/valid-import"]));
    assert_ne!(
        call(&app.app, "GET", "/valid-import", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
}

#[tokio::test]
async fn opening_an_older_database_indexes_existing_draft_aliases() {
    let app = setup().await;
    let mut page = create_test_page(&app, "/first").await;
    page.aliases = vec![path("/offer")];
    let url = format!("/api/admin/pages/{}", page.id);
    read::<Page>(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    // Databases from before the page_paths migration have neither that table, nor
    // any later table or column, nor their versions.
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    conn.query_drop(
        "DROP TABLE page_paths, scheduled_publications, media, page_history, item_history, webhook_deliveries, member_pages, member_snapshots, live_fields, media_definitions",
    )
    .unwrap();
    conn.query_drop("ALTER TABLE snapshots DROP FOREIGN KEY snapshots_not_for_members, DROP COLUMN older_server, DROP COLUMN indexed, DROP COLUMN summary, DROP COLUMN unpublish_at, DROP COLUMN expiry_set_by")
        .unwrap();
    conn.query_drop("ALTER TABLE pages DROP INDEX id_audience, DROP COLUMN audience")
        .unwrap();
    for table in [
        "snapshots",
        "full_versions",
        "reviews",
        "item_snapshots",
        "item_reviews",
        "pages",
        "items",
    ] {
        conn.query_drop(format!("ALTER TABLE {table} DROP INDEX media"))
            .unwrap();
    }
    for table in ["pages", "items"] {
        conn.query_drop(format!("ALTER TABLE {table} DROP COLUMN media_outdated, DROP COLUMN media, DROP COLUMN media_revision"))
            .unwrap();
    }
    conn.query_drop("ALTER TABLE draft_edits DROP COLUMN edited_by")
        .unwrap();
    conn.query_drop(
        "ALTER TABLE accounts DROP COLUMN issuer, DROP COLUMN subject, DROP COLUMN verified_at, DROP COLUMN refresh_token, DROP COLUMN check_at",
    )
    .unwrap();
    conn.query_drop("RENAME TABLE component_types TO components")
        .unwrap();
    conn.query_drop("DELETE FROM schema_migrations WHERE version>=11")
        .unwrap();
    let reopened = router(
        AppState::open(&app.db.url, None, false, memory()).unwrap(),
        app._dir.path(),
    );
    let response = call(
        &reopened,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title":"Offer","slug":"/offer","template_id":"homepage"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_admin_reads_and_searches_page_content_only_within_grants() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let read_as = |who: &'static str, path: String| {
        let scoped = scoped.clone();
        async move { call(&scoped, "GET", &path, Some(who), None::<&Value>).await }
    };
    let mut ids = Vec::new();
    for slug in ["/news/hours", "/private"] {
        let mut page = create_test_page(&app, slug).await;
        page.components = serde_json::from_value(json!([{"id":"a", "type_id":"text",
            "region":"main", "fields":{"title":"Opening hours", "body":"Open until five"}}]))
        .unwrap();
        let url = format!("/api/admin/pages/{}", page.id);
        let saved: Page = read(call(&scoped, "PUT", &url, Some("admin"), Some(&page)).await).await;
        assert_eq!(
            read::<Page>(read_as("admin", url).await).await,
            saved,
            "{slug}"
        );
        ids.push(page.id.to_string());
    }
    let private = read_as("editor", format!("/api/admin/pages/{}", ids[1])).await;
    assert_eq!(private.status(), StatusCode::FORBIDDEN);
    let missing = read_as("admin", "/api/admin/pages/missing".into()).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let overview: Value = read(read_as("editor", "/api/admin/overview".into()).await).await;
    let pages = overview["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0]["slug"], "/news/hours");
    assert_eq!(pages[0]["components"], Value::Null);

    let search = |who: &'static str, query: &str| {
        let found = read_as(who, format!("/api/admin/search?query={query}"));
        async move { read::<Value>(found.await).await }
    };
    assert_eq!(search("admin", "UNTIL").await["total"], 2);
    // One word may come from the page's path, but its words alone do not find its components.
    let found = search("editor", "until%20news").await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["components"][0]["page_id"], ids[0]);
    assert_eq!(found["components"][0]["component_id"], "a");
    assert_eq!(search("editor", "news").await["total"], 0);
    assert_eq!(search("editor", "private%20until").await["total"], 0);
}

#[tokio::test]
async fn editors_need_alias_path_grants_and_review_approval_publishes_aliases() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let url = format!("/api/admin/pages/{}", page.id);
    page.aliases = vec![path("/newspaper/story")];
    assert_eq!(
        call(&scoped, "PUT", &url, Some("editor"), Some(&page))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    page.aliases = vec![path("/news/offer")];
    page = read(call(&scoped, "PUT", &url, Some("editor"), Some(&page)).await).await;
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &format!("{url}/submit"),
            Some("editor"),
            Some(&json!({"revision":page.revision})),
        )
        .await,
    )
    .await;
    assert_ne!(
        call(&app.app, "GET", "/news/offer", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    assert_eq!(call(&scoped, "POST", &format!("/api/admin/reviews/{}", page.id), Some("reviewer"), Some(&json!({"revision":page.revision,"submission_id":review["submission_id"],"approve":true,"feedback":""}))).await.status(), StatusCode::OK);
    assert_eq!(
        call(&app.app, "GET", "/news/offer", None, None::<&Value>)
            .await
            .headers()[header::LOCATION],
        "/news/story"
    );
    // An admin-owned alias outside the editor's grants may remain during content edits,
    // but that editor cannot remove or change it.
    page.aliases.push(path("/outside"));
    page = read(call(&scoped, "PUT", &url, Some("admin"), Some(&page)).await).await;
    page.title = "Edited copy".into();
    page = read(call(&scoped, "PUT", &url, Some("editor"), Some(&page)).await).await;
    page.aliases.retain(|path| path != "/outside");
    assert_eq!(
        call(&scoped, "PUT", &url, Some("editor"), Some(&page))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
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

#[tokio::test]
async fn duplicating_a_page_copies_its_draft_and_links_copies_to_each_other() {
    let app = setup().await;
    let home = "home".to_owned();
    let mut parent = create_test_page(&app, "/campaign").await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let other = create_test_page(&app, "/campaigns").await;
    parent.aliases = vec![path("/offer")];
    parent.components =
        serde_json::from_value(json!([{"id":"c", "type_id":"cards", "region":"main",
        "hidden":true, "fields":{"title":"Read more", "cards":[
            {"title":"Terms", "link":child.id}, {"title":"Home", "link":home}]}}]))
        .unwrap();
    let url = format!("/api/admin/pages/{}", parent.id);
    let (_, saved) = ask(&app, "PUT", &url, json!(parent)).await;
    let publish = json!({"revision": saved["revision"]});
    let (status, _) = ask(&app, "POST", &format!("{url}/publish"), publish).await;
    assert_eq!(status, StatusCode::OK);

    let duplicate = format!("{url}/duplicate");
    let input = json!({"title":"Winter", "slug":"/winter", "descendants":true});
    let (status, copy) = ask(&app, "POST", &duplicate, input.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let pages = bootstrap(&app).await.pages;
    let at = |slug: &str| pages.iter().find(|p| p.slug == *slug).unwrap();
    let copied_child = at("/winter/terms");
    assert_ne!(copied_child.id, child.id);
    assert_eq!(copied_child.title, child.title);
    let cards = &copy["components"][0]["fields"]["cards"];
    assert_eq!(cards[0]["link"], json!(copied_child.id));
    assert_eq!(cards[1]["link"], "home");
    assert_eq!(copy["components"][0]["hidden"], true);
    assert_eq!(copy["title"], "Winter");
    assert_eq!(copy["revision"], 1);
    assert_eq!(copy["published_revision"], Value::Null);
    assert_eq!(copy["aliases"], json!([]));
    // The original stays as it was, and a page beside it is not one below it.
    assert_eq!(json!(at("/campaign"))["components"], saved["components"]);
    assert!(!pages.iter().any(|p| p.slug == "/winters"));
    assert_eq!(at("/campaigns").id, other.id);

    // One taken path stops the whole copy.
    create_test_page(&app, "/spring/terms").await;
    let input = json!({"title":"Spring", "slug":"/spring", "descendants":true});
    let (status, _) = ask(&app, "POST", &duplicate, input).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let before = bootstrap(&app).await.pages.len();
    // Alone, and into itself, it copies one page.
    let input = json!({"title":"Copy", "slug":"/campaign/copy"});
    let (status, copy) = ask(&app, "POST", &duplicate, input).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        copy["components"][0]["fields"]["cards"][0]["link"],
        json!(child.id)
    );
    assert_eq!(bootstrap(&app).await.pages.len(), before + 1);
}

/// A batch on `pages` at the revisions given, with the other keys of `action`.
async fn batch(app: &TestApp, mut action: Value, pages: &[&Page]) -> (StatusCode, Value) {
    action["pages"] = pages
        .iter()
        .map(|page| json!({"id": page.id, "revision": page.revision}))
        .collect();
    ask(app, "POST", "/api/admin/batch", action).await
}
async fn live_title(app: &TestApp, slug: &str) -> Value {
    let url = format!("/api/content?slug={slug}");
    ask(app, "GET", &url, Value::Null).await.1["page"]["title"].take()
}

#[tokio::test]
async fn a_batch_publishes_all_pages_or_none_even_when_they_swap_paths() {
    let app = setup().await;
    let a = create_test_page(&app, "/a").await;
    let b = create_test_page(&app, "/b").await;
    let c = create_test_page(&app, "/c").await;
    let (status, changed) = batch(&app, json!({"action":"publish"}), &[&a, &b]).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed, json!([a.id, b.id]));

    // The drafts trade places, which one publication at a time could never put live.
    let save = async |page: &Page, slug: &str, title: &str| {
        let mut page = json!(page);
        page["slug"] = json!(slug);
        page["title"] = json!(title);
        let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
        let (status, saved) = ask(&app, "PUT", &url, page).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        serde_json::from_value::<Page>(saved).unwrap()
    };
    let mut moved = save(&a, "/temporary", "Was A").await;
    // The move kept /a for the page that is live there, which gives it up here.
    assert_eq!(moved.aliases, vec![path("/a")]);
    moved.aliases.clear();
    let moved = save(&moved, "/temporary", "Was A").await;
    let mut new_b = save(&b, "/a", "Was B").await;
    new_b.aliases.clear();
    let new_b = save(&new_b, "/a", "Was B").await;
    let new_a = save(&moved, "/b", "Was A").await;
    let publish = json!({"action":"publish"});
    let (status, _) = batch(&app, publish.clone(), &[&new_a]).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Both stale pages are named, and the page that could go live stays offline.
    let (status, error) = batch(&app, publish.clone(), &[&a, &c, &b]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "/b: someone saved a newer version; /a: someone saved a newer version"
    );
    assert_eq!(live_title(&app, "/c").await, Value::Null);

    let (status, error) = batch(&app, publish, &[&new_a, &new_b]).await;
    assert_eq!(status, StatusCode::OK, "{error}");
    assert_eq!(live_title(&app, "/a").await, "Was B");
    assert_eq!(live_title(&app, "/b").await, "Was A");

    let pages = bootstrap(&app).await.pages;
    let current: Vec<_> = pages
        .iter()
        .filter(|page| page.id == a.id || page.id == b.id)
        .collect();
    let (status, _) = batch(&app, json!({"action":"unpublish"}), &current).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(live_title(&app, "/a").await, Value::Null);
    assert_eq!(live_title(&app, "/b").await, Value::Null);
}

#[tokio::test]
async fn a_batch_moves_pages_with_what_is_below_them_or_moves_nothing() {
    let app = setup().await;
    let mut pages = Vec::new();
    for slug in ["/x", "/x/y", "/x/y/z", "/q/y", "/xy", "/to"] {
        pages.push(create_test_page(&app, slug).await);
    }
    let [x, xy_page, z, other_y, beside, _] = &pages[..] else {
        panic!()
    };
    let to = json!({"action":"move", "parent":"/to"});
    // Two pages that end alike cannot share a place.
    let (status, error) = batch(&app, to.clone(), &[xy_page, other_y]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let error = error["error"].as_str().unwrap();
    assert!(error.starts_with("/to/y: "), "{error}");
    let (status, _) = batch(&app, json!({"action":"move", "parent":"/x/y"}), &[x]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A listed page below another listed page keeps its place under it.
    let (status, changed) = batch(&app, to, &[z, x]).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let now = bootstrap(&app).await.pages;
    let slug = |page: &Page| now.iter().find(|p| p.id == page.id).unwrap().slug.clone();
    assert_eq!(slug(x), path("/to/x"));
    assert_eq!(slug(xy_page), path("/to/x/y"));
    assert_eq!(slug(z), path("/to/x/y/z"));
    assert_eq!(slug(beside), path("/xy"));
    assert_eq!(changed.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_batch_deletes_a_section_whose_pages_link_to_each_other() {
    let app = setup().await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let link_to = async |slug: &str, id: &str| {
        let mut page = create_test_page(&app, slug).await;
        page.components = serde_json::from_value(json!([{"id":"c", "type_id":"cards",
            "region":"main", "fields":{"title":"More", "cards":[{"title":"Terms", "link":id}]}}]))
        .unwrap();
        let url = format!("/api/admin/pages/{}", page.id);
        let (status, saved) = ask(&app, "PUT", &url, json!(page)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        serde_json::from_value::<Page>(saved).unwrap()
    };
    let parent = link_to("/campaign", child.id.as_str()).await;
    let beside = create_test_page(&app, "/campaigns").await;
    let outside = link_to("/outside", child.id.as_str()).await;
    batch(&app, json!({"action":"publish"}), &[&parent, &child]).await;

    let delete = json!({"action":"delete"});
    let (status, error) = batch(&app, delete.clone(), &[&parent]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "/campaign/terms: page is still linked from /outside"
    );
    assert_ne!(live_title(&app, "/campaign").await, Value::Null);

    // The homepage never takes the site with it.
    let pages = bootstrap(&app).await.pages;
    let home = pages.iter().find(|page| page.id == "home").unwrap();
    let (status, _) = batch(&app, delete.clone(), &[home]).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, deleted) = batch(&app, delete, &[&parent, &outside]).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted, json!([parent.id, outside.id, child.id]));
    let left = bootstrap(&app).await.pages;
    assert!(left.iter().any(|page| page.id == beside.id));
    assert!(!left.iter().any(|page| page.id == child.id));
    assert_eq!(live_title(&app, "/campaign/terms").await, Value::Null);
    let url = format!("/api/admin/trash/pages/{}/restore", parent.id);
    let (status, back) = ask(&app, "POST", &url, json!({"descendants":true})).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["pages"].as_array().unwrap().len(), 2);
    assert_eq!(back["left_out"], json!([]));
}

#[tokio::test]
async fn a_batch_respects_roles_and_paths() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let news = create_test_page(&app, "/news").await;
    let private = create_test_page(&app, "/private").await;
    let refused = StatusCode::FORBIDDEN;
    for (action, pages, status) in [
        (json!({"action":"submit"}), vec![&news], StatusCode::OK),
        (json!({"action":"submit"}), vec![&news, &private], refused),
        (json!({"action":"publish"}), vec![&news], refused),
        (
            json!({"action":"move", "parent":"/private"}),
            vec![&news],
            refused,
        ),
        (
            json!({"action":"move", "parent":"/news"}),
            vec![&private],
            refused,
        ),
    ] {
        let mut body = action.clone();
        body["pages"] = pages
            .iter()
            .map(|page| json!({"id": page.id, "revision": page.revision}))
            .collect();
        let url = "/api/admin/batch";
        let response = call(&scoped, "POST", url, Some("editor"), Some(&body)).await;
        assert_eq!(response.status(), status, "{action}");
    }
    let reviews = bootstrap(&app).await.reviews;
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].id, news.id);
}

#[tokio::test]
async fn editors_duplicate_only_from_and_into_their_paths() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let news = create_test_page(&app, "/news").await;
    let private = create_test_page(&app, "/private").await;
    for (id, slug, status) in [
        (&news.id, "/news/copy", StatusCode::CREATED),
        (&news.id, "/newspaper", StatusCode::FORBIDDEN),
        (&private.id, "/news/leak", StatusCode::FORBIDDEN),
    ] {
        let url = format!("/api/admin/pages/{id}/duplicate");
        let input = json!({"title":"Copy", "slug":slug});
        let response = call(&scoped, "POST", &url, Some("editor"), Some(&input)).await;
        assert_eq!(response.status(), status, "{slug}");
    }
}

#[tokio::test]
async fn a_deleted_page_frees_its_address_and_comes_back_as_a_draft_with_its_history() {
    let app = setup().await;
    let mut page = create_test_page(&app, "/campaign").await;
    page.aliases = vec![path("/offer"), path("/deal")];
    let url = format!("/api/admin/pages/{}", page.id);
    let trashed = format!("/api/admin/trash/pages/{}", page.id);
    let (_, saved) = ask(&app, "PUT", &url, json!(page)).await;
    let revision = json!({"revision": saved["revision"]});
    for action in ["submit", "publish"] {
        let (status, _) = ask(&app, "POST", &format!("{url}/{action}"), revision.clone()).await;
        assert_eq!(status, StatusCode::OK, "{action}");
    }
    let tomorrow = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 86_400;
    let schedule = json!({"revision": saved["revision"], "publish_at": tomorrow});
    let (status, _) = ask(&app, "PUT", &format!("{url}/schedule"), schedule).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = ask(&app, "DELETE", &url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for slug in ["/campaign", "/offer"] {
        let (status, _) = ask(
            &app,
            "GET",
            &format!("/api/content?slug={slug}"),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{slug}");
    }
    let (_, trash) = ask(&app, "GET", "/api/admin/trash", Value::Null).await;
    assert_eq!(trash["pages"][0]["slug"], "/campaign");
    assert_eq!(trash["pages"][0]["was_live"], true);
    assert_eq!(trash["pages"][0]["deleted_by"], "admin");

    // Its address is free at once, so another page can take it, and one of its aliases.
    let mut next = create_test_page(&app, "/campaign").await;
    next.aliases = vec![path("/offer")];
    let next_url = format!("/api/admin/pages/{}", next.id);
    let (status, _) = ask(&app, "PUT", &next_url, json!(next)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, plan) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["taken"], json!(["/campaign"]));
    let restore = format!("{trashed}/restore");
    let (status, _) = ask(&app, "POST", &restore, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let left_out = &plan["left_out"];
    let (status, done) = ask(
        &app,
        "POST",
        &restore,
        json!({"slug":"/winter", "left_out":left_out}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["/campaign: alias /offer, which is now in use"])
    );

    let site = bootstrap(&app).await;
    let restored = site.pages.iter().find(|p| p.id == page.id).unwrap();
    assert_eq!(restored.slug, "/winter");
    assert_eq!(restored.aliases, [path("/deal")]);
    assert_eq!(restored.published_revision, None);
    assert!(restored.revision > saved["revision"].as_i64().unwrap());
    // Nothing goes live again by itself.
    assert!(site.schedules.is_empty());
    assert!(site.reviews.is_empty());
    let (_, history) = ask(&app, "GET", &format!("{url}/history"), Value::Null).await;
    let events: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["event"].as_str().unwrap())
        .collect();
    assert_eq!(events, ["restored", "deleted", "published", "submitted"]);
    let version = format!("{url}/history/{}", history[2]["id"]);
    let (status, _) = ask(&app, "GET", &version, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    let (_, trash) = ask(&app, "GET", "/api/admin/trash", Value::Null).await;
    assert_eq!(trash["pages"], json!([]));
}

#[tokio::test]
async fn a_section_comes_back_together_and_names_what_is_gone_for_good() {
    let app = setup().await;
    let mut parent = create_test_page(&app, "/campaign").await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let gone = create_test_page(&app, "/gone").await;
    parent.components =
        serde_json::from_value(json!([{"id":"c", "type_id":"cards", "region":"main",
        "fields":{"title":"Read more", "cards":[
            {"title":"Terms", "link":child.id}, {"title":"Gone", "link":gone.id}]}}]))
        .unwrap();
    let page = |id: &baddiecore::PageId| format!("/api/admin/pages/{id}");
    let trash = |id: &baddiecore::PageId| format!("/api/admin/trash/pages/{id}");
    let delete = async |url: String| ask(&app, "DELETE", &url, Value::Null).await.0;
    ask(&app, "PUT", &page(&parent.id), json!(parent)).await;
    assert_eq!(delete(page(&child.id)).await, StatusCode::CONFLICT);
    // The parent's draft links to both, so it has to go first, and has a page below it.
    ask(&app, "PUT", &page(&child.id), {
        let mut moved = json!(child);
        moved["slug"] = json!("/terms");
        moved
    })
    .await;
    assert_eq!(delete(page(&parent.id)).await, StatusCode::NO_CONTENT);
    ask(&app, "PUT", &page(&child.id), {
        let mut back = json!(child);
        back["revision"] = json!(2);
        back
    })
    .await;
    assert_eq!(delete(page(&child.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(page(&gone.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(trash(&gone.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(trash(&gone.id)).await, StatusCode::NOT_FOUND);

    // A definition that the trash needs stays, because without it nothing could come back.
    let home = "/api/admin/pages/home".to_owned();
    assert_eq!(delete(home).await, StatusCode::NO_CONTENT);
    let (status, error) = ask(&app, "DELETE", "/api/admin/templates/homepage", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let error = error["error"].as_str().unwrap();
    assert!(error.contains("page /campaign in the trash"), "{error}");

    let (_, alone) = ask(&app, "GET", &trash(&parent.id), Value::Null).await;
    assert_eq!(alone["left_out"].as_array().unwrap().len(), 2);
    let input = json!({"slug":"/winter", "descendants":true, "left_out":[
        "/campaign, Cards, Cards entry 2: Link links to a page that is gone"]});
    let (status, done) = ask(
        &app,
        "POST",
        &format!("{}/restore", trash(&parent.id)),
        input,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["/campaign, Cards, Cards entry 2: Link links to a page that is gone"])
    );
    let pages = bootstrap(&app).await.pages;
    let restored = json!(pages.iter().find(|p| p.id == parent.id).unwrap());
    let cards = &restored["components"][0]["fields"]["cards"];
    assert_eq!(cards[0]["link"], json!(child.id));
    assert_eq!(cards[1], json!({"title":"Gone"}));
    assert!(
        pages
            .iter()
            .any(|p| p.id == child.id && p.slug == "/winter/terms")
    );
}

#[tokio::test]
async fn components_that_no_longer_fit_are_left_out_only_once_they_were_named() {
    let app = setup().await;
    let types = "/api/admin/component-types";
    let columns = json!({"name":"Columns", "description":"", "renderer":"external", "fields":[],
        "regions":[{"name":"left", "allowed_component_types":["text"], "max_components":9}]});
    let (_, columns) = ask(&app, "POST", types, columns).await;
    let region = |name: &str, allowed: Value, max: u32| json!({"name":name, "allowed_component_types":allowed, "max_components":max});
    let all = json!(["hero", "text", columns["id"]]);
    let regions = json!([region("main", all.clone(), 9), region("side", all, 9)]);
    let template = json!({"name":"Article", "description":"", "regions":regions});
    let (_, mut template) = ask(&app, "POST", "/api/admin/templates", template).await;
    let template_url = format!("/api/admin/templates/{}", template["id"].as_str().unwrap());

    let new = json!({"title":"Q", "slug":"/q", "template_id":template["id"]});
    let (_, mut page) = ask(&app, "POST", "/api/admin/pages", new).await;
    let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let text = |id: &str, region: &str, parent: Value| json!({"id":id, "type_id":"text", "region":region, "parent":parent, "fields":{"title":id, "body":"Words"}});
    page["components"] = json!([
        // Listed before the component it is in.
        text("inside", "left", json!("columns")),
        {"id":"hero", "type_id":"hero", "region":"main", "fields":{"title":"Hello"}},
        text("first", "main", Value::Null),
        text("second", "main", Value::Null),
        {"id":"columns", "type_id":columns["id"], "region":"main", "fields":{}},
        text("aside", "side", Value::Null),
    ]);
    let (status, saved) = ask(&app, "PUT", &url, page).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        ask(&app, "DELETE", &url, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );

    let trashed = url.replace("/admin/pages/", "/admin/trash/pages/");
    let restore = format!("{trashed}/restore");
    template["regions"] = json!([
        region("main", json!(["text"]), 9),
        region("side", json!(["text"]), 9)
    ]);
    let (status, _) = ask(&app, "PUT", &template_url, template.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (_, seen) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(
        seen["left_out"],
        json!([
            "Q, Text “inside Words”: it is inside a component that is left out",
            "Q, Hero “Hello”: the region main no longer allows it",
            "Q, Columns: the region main no longer allows it",
        ])
    );

    // The template changes again while the dialog is open, so more would be lost than it named.
    template["regions"] = json!([region("main", json!(["text"]), 1)]);
    ask(&app, "PUT", &template_url, template).await;
    for left_out in [json!([]), seen["left_out"].clone()] {
        let (status, error) = ask(&app, "POST", &restore, json!({"left_out":left_out})).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(error["error"].as_str().unwrap().contains("aside Words"));
    }
    let (status, plan) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    let left_out = plan["left_out"].as_array().unwrap();
    assert_eq!(left_out.len(), 5);
    assert_eq!(
        left_out[2],
        "Q, Text “second Words”: the region main now takes at most 1"
    );
    assert_eq!(
        left_out[4],
        "Q, Text “aside Words”: the region side no longer exists"
    );
    let (status, done) = ask(&app, "POST", &restore, json!({"left_out":left_out})).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let pages = bootstrap(&app).await.pages;
    let restored = pages.iter().find(|page| page.slug == "/q").unwrap();
    let ids: Vec<&str> = restored.components.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["first"]);
}

#[tokio::test]
async fn deleted_shared_items_and_their_media_wait_in_the_trash() {
    let app = setup().await;
    let media: Value = read(upload(&app.app, &app.cookie, "m.png", PNG.to_vec()).await).await;
    let kind = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"photo", "label":"Photo", "kind":"media", "required":false},
        {"name":"level", "label":"Level", "kind":"select", "required":false,
            "options":[{"value":"a", "label":"A"}, {"value":"b", "label":"B"}]}]});
    ask(&app, "POST", "/api/admin/item-types", kind.clone()).await;
    let new =
        json!({"type_id":"teacher", "name":"Mette", "fields":{"photo":media["id"], "level":"b"}});
    let (_, item) = ask(&app, "POST", "/api/admin/items", new).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    ask(
        &app,
        "POST",
        &format!("{url}/publish"),
        json!({"revision":1}),
    )
    .await;
    let (status, _) = ask(&app, "DELETE", &url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let media_url = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
    let (status, error) = ask(&app, "DELETE", &media_url, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "media is still used by item Mette in the trash"
    );
    let (status, _) = ask(&app, "DELETE", "/api/admin/item-types/teacher", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mut narrowed = kind;
    narrowed["id"] = json!("teacher");
    narrowed["fields"][1]["options"]
        .as_array_mut()
        .unwrap()
        .pop();
    let (status, _) = ask(&app, "PUT", "/api/admin/item-types/teacher", narrowed).await;
    assert_eq!(status, StatusCode::OK);

    let trashed = url.replace("/admin/items/", "/admin/trash/items/");
    let (status, done) = ask(&app, "POST", &format!("{trashed}/restore"), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["Mette: Level has a choice that no longer exists"])
    );
    assert_eq!(done["item"]["fields"], json!({"photo":media["id"]}));
    assert_eq!(done["item"]["published_revision"], Value::Null);
    let (_, history) = ask(&app, "GET", &format!("{url}/history"), Value::Null).await;
    assert_eq!(history[0]["event"], "restored");
    assert_eq!(history[1]["event"], "deleted");

    ask(&app, "DELETE", &url, Value::Null).await;
    let (status, _) = ask(&app, "DELETE", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = ask(&app, "DELETE", &media_url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn the_page_at_404_answers_for_missing_pages_and_stays_out_of_listings() {
    let app = headless_setup().await;
    let shell = "<html><head><title>Baddiecore</title></head><body></body></html>";
    std::fs::write(app._dir.path().join("index.html"), shell).unwrap();
    let get = async |path: &str| {
        let response = call(&app.app, "GET", path, None, None::<&Value>).await;
        let status = response.status();
        let body = String::from_utf8(body_bytes(response).await).unwrap();
        (status, body)
    };
    let news = create_test_page(&app, "/news").await;
    let mut missing = create_test_page(&app, "/404").await;
    missing.title = "Nothing <here>".into();
    let url = format!("/api/admin/pages/{}", missing.id);
    ask(&app, "PUT", &url, json!(missing)).await;
    let (_, html) = get("/nowhere").await;
    assert!(
        html.contains("<title>Page not found</title>"),
        "a draft is not shown: {html}"
    );
    for (id, revision) in [(&news.id, 1), (&missing.id, 2)] {
        let publish = format!("/api/admin/pages/{id}/publish");
        let (status, _) = ask(&app, "POST", &publish, json!({"revision": revision})).await;
        assert_eq!(status, StatusCode::OK);
    }
    // The page itself, a missing one, and an address that no page can have.
    for path in ["/404", "/nowhere", "/news/x", "/logo.png"] {
        let (status, html) = get(path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(
            html.contains("<title>Nothing &lt;here&gt;</title>"),
            "{path}: {html}"
        );
        assert!(html.contains("content=\"noindex\""), "{path}: {html}");
        assert!(html.contains("/api/content?slug=%2F404"), "{path}: {html}");
    }
    let (status, html) = get("/news").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!html.contains("noindex"), "{html}");
    let (_, sitemap) = get("/sitemap.xml").await;
    assert!(
        sitemap.contains("/news<") && !sitemap.contains("/404"),
        "{sitemap}"
    );

    let headless = async |path: &str| -> Value {
        read(key_call(&app.app, "GET", path, CONTENT_KEY, None).await).await
    };
    let content = headless("/api/headless/content?slug=/404").await;
    assert_eq!(content["page"]["title"], "Nothing <here>");
    let listed = headless("/api/headless/pages").await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    for query in ["", "?parent=/", "?template=homepage&sort=title"] {
        let found = headless(&format!("/api/headless/query{query}")).await;
        assert_eq!(found["total"], 1, "{query}");
        assert_eq!(found["pages"][0]["slug"], "/news", "{query}");
    }
}

#[tokio::test]
async fn a_visitor_gets_the_site_and_no_server_error_text_while_the_database_fails() {
    let app = setup().await;
    let shell = "<html><head><title>Baddiecore</title></head><body>app</body></html>";
    std::fs::write(app._dir.path().join("index.html"), shell).unwrap();
    let mut conn = app.db.admin.get_conn().unwrap();
    let name = &app.db.name;
    conn.query_drop(format!("RENAME TABLE `{name}`.snapshots TO `{name}`.away"))
        .unwrap();
    // A path that is looked up as an old address first, and one that no page can have.
    for path in ["/news", "/logo.png"] {
        let response = call(&app.app, "GET", path, None, None::<&Value>).await;
        assert_eq!(
            response.status(),
            StatusCode::INTERNAL_SERVER_ERROR,
            "{path}"
        );
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html");
        let html = String::from_utf8(body_bytes(response).await).unwrap();
        assert!(html.contains("<body>app</body>"), "{path}: {html}");
        assert!(!html.contains("database"), "{path}: {html}");
    }
}

#[tokio::test]
async fn moving_a_branch_updates_only_descendant_drafts_and_invalidates_stale_saves() {
    let app = setup().await;
    let mut parent = create_test_page(&app, "/about").await;
    let child = create_test_page(&app, "/about/team").await;
    let grandchild = create_test_page(&app, "/about/team/history").await;
    let sibling = create_test_page(&app, "/about-us").await;
    let published = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", child.id),
        Some(&app.cookie),
        Some(&json!({"revision": child.revision})),
    )
    .await;
    assert_eq!(published.status(), StatusCode::OK);
    parent.slug = path("/company");
    let response = call(
        &app.app,
        "PUT",
        &format!("/api/admin/pages/{}", parent.id),
        Some(&app.cookie),
        Some(&parent),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let pages = bootstrap(&app).await.pages;
    for (id, path, revision) in [
        (&parent.id, "/company", 2),
        (&child.id, "/company/team", 2),
        (&grandchild.id, "/company/team/history", 2),
        (&sibling.id, "/about-us", 1),
    ] {
        let page = pages.iter().find(|p| &p.id == id).unwrap();
        assert_eq!(page.slug, path);
        assert_eq!(page.revision, revision);
    }
    assert_eq!(
        pages
            .iter()
            .find(|p| p.id == child.id)
            .unwrap()
            .published_revision,
        Some(1)
    );
    let live: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/about/team",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(live.page.slug, "/about/team");
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/company/team",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &format!("/api/admin/pages/{}", child.id),
            Some(&app.cookie),
            Some(&child)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "DELETE",
            &format!("/api/admin/pages/{}", parent.id),
            Some(&app.cookie),
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "DELETE",
            &format!("/api/admin/pages/{}", sibling.id),
            Some(&app.cookie),
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn a_move_plan_names_the_pages_that_move_and_what_points_at_them() {
    let app = setup().await;
    let section = create_test_page(&app, "/career").await;
    let clean = create_test_page(&app, "/career/pay").await;
    let mut edited = create_test_page(&app, "/career/stress").await;
    create_test_page(&app, "/career/unpublished").await;
    create_test_page(&app, "/careers").await;
    for page in [&section, &clean, &edited] {
        let uri = format!("/api/admin/pages/{}/publish", page.id);
        assert_eq!(
            send(&app, "POST", &uri, Some(&json!({"revision": 1}))).await,
            StatusCode::OK
        );
    }
    edited.title = "Not ready".into();
    let uri = format!("/api/admin/pages/{}", edited.id);
    let body = serde_json::to_value(&edited).unwrap();
    assert_eq!(send(&app, "PUT", &uri, Some(&body)).await, StatusCode::OK);
    // Home picks the section in a page field, and names an article's address in a link.
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let mut home = serde_json::to_value(&home).unwrap();
    home["components"].as_array_mut().unwrap().extend([
        json!({"id":"list", "type_id":"cards", "region":"main", "fields":{
            "title":"Career", "cards":[{"title":"All", "link":section.id}]}}),
        json!({"id":"more", "type_id":"callout", "region":"main", "fields":{
            "title":"Pay", "button_label":"Read", "button_url":"/career/pay?from=home"}}),
    ]);
    assert_eq!(
        send(&app, "PUT", "/api/admin/pages/home", Some(&home)).await,
        StatusCode::OK
    );

    let uri = format!("/api/admin/pages/{}/move", section.id);
    let plan = |to: &str| {
        let uri = format!("{uri}?to={to}");
        {
            let app = &app;
            async move { call(&app.app, "GET", &uri, Some(&app.cookie), None::<&Value>).await }
        }
    };
    let found: Value = read(plan("/work/career").await).await;
    let pages: Vec<_> = found["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["from"].as_str().unwrap(),
                p["to"].as_str().unwrap(),
                p["live_path"].as_str(),
                p["other_edits"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        pages,
        [
            ("/career", "/work/career", Some("/career"), false),
            (
                "/career/pay",
                "/work/career/pay",
                Some("/career/pay"),
                false
            ),
            (
                "/career/stress",
                "/work/career/stress",
                Some("/career/stress"),
                true
            ),
            (
                "/career/unpublished",
                "/work/career/unpublished",
                None,
                false
            ),
        ]
    );
    assert_eq!(
        found["dependents"],
        json!([{"kind":"page", "id":"home", "name":home["title"], "path":"/",
            "picks_page":true, "names_path":true}])
    );
    for (to, status) in [
        ("/careers", StatusCode::CONFLICT),
        ("/career/deeper", StatusCode::BAD_REQUEST),
        ("/admin/career", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(plan(to).await.status(), status, "{to}");
    }
    let after = bootstrap(&app).await.pages;
    assert_eq!(
        after.iter().find(|p| p.id == section.id).unwrap().slug,
        "/career"
    );
}

/// Moves `page` with everything below it, as the admin does after showing the plan.
async fn move_section(app: &TestApp, page: &Page, to: &str, live: bool) -> (StatusCode, Value) {
    let url = format!("/api/admin/pages/{}/move", page.id);
    let (status, plan) = ask(app, "GET", &format!("{url}?to={to}"), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    let body = json!({"to": to, "pages": plan["pages"], "live": live});
    ask(app, "POST", &url, body).await
}
/// The title and path that visitors get at `slug`, or the address they are sent to.
async fn visit(app: &TestApp, slug: &str) -> String {
    let url = format!("/api/content?slug={slug}");
    let (_, body) = ask(app, "GET", &url, Value::Null).await;
    match body["page"]["title"].as_str() {
        Some(title) => format!("{title} at {}", body["page"]["slug"].as_str().unwrap()),
        None => body["moved_to"].as_str().unwrap_or("404").into(),
    }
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

#[tokio::test]
async fn a_live_move_changes_every_address_at_once_and_nothing_else() {
    let app = setup().await;
    let section = create_test_page(&app, "/career").await;
    let clean = create_test_page(&app, "/career/pay").await;
    let edited = create_test_page(&app, "/career/stress").await;
    let renamed = create_test_page(&app, "/career/old-name").await;
    let waiting = create_test_page(&app, "/career/waiting").await;
    let never = create_test_page(&app, "/career/draft").await;
    for page in [&section, &clean, &edited, &renamed] {
        go_live(&app, page).await;
    }
    // Unpublished work that the move must not put live: new text, and a new address.
    let mut change = json!(edited);
    change["title"] = json!("Not ready");
    let edited = save(&app, change).await;
    let mut change = json!(renamed);
    change["slug"] = json!("/career/new-name");
    let renamed = save(&app, change).await;
    // A schedule and an expiry, which the move must keep.
    let soon = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 3600;
    let url = format!("/api/admin/pages/{}/schedule", waiting.id);
    let body = json!({"revision": waiting.revision, "publish_at": soon});
    assert_eq!(ask(&app, "PUT", &url, body).await.0, StatusCode::OK);
    let url = format!("/api/admin/pages/{}/expiry", clean.id);
    let body = json!({"unpublish_at": soon});
    assert_eq!(ask(&app, "PUT", &url, body).await.0, StatusCode::OK);

    let (status, moved) = move_section(&app, &section, "/work/career", true).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    for (slug, seen) in [
        ("/work/career", "/career at /work/career"),
        ("/work/career/pay", "/career/pay at /work/career/pay"),
        (
            "/work/career/stress",
            "/career/stress at /work/career/stress",
        ),
        (
            "/work/career/old-name",
            "/career/old-name at /work/career/old-name",
        ),
        ("/career", "/work/career"),
        ("/career/pay", "/work/career/pay"),
        ("/career/stress", "/work/career/stress"),
        ("/career/old-name", "/work/career/old-name"),
        ("/work/career/new-name", "404"),
        ("/work/career/draft", "404"),
        ("/career/draft", "404"),
    ] {
        assert_eq!(visit(&app, slug).await, seen, "{slug}");
    }
    let clean_draft = draft(&app, &clean).await;
    assert_eq!(clean_draft.published_revision, Some(clean_draft.revision));
    let edited_draft = draft(&app, &edited).await;
    assert_eq!(edited_draft.title, "Not ready");
    assert_eq!(edited_draft.published_revision, Some(1));
    assert_eq!(draft(&app, &never).await.published_revision, None);

    let boot = bootstrap(&app).await;
    assert_eq!(boot.expiries[0].unpublish_at, soon);
    assert_eq!(boot.schedules[0].page_id, waiting.id);
    let mut db = app.db.admin.get_conn().unwrap();
    let scheduled_slug: String = db
        .query_first(format!(
            "SELECT JSON_VALUE(data,'$.page.slug') FROM `{}`.scheduled_publications",
            app.db.name
        ))
        .unwrap()
        .unwrap();
    assert_eq!(scheduled_slug, "/work/career/waiting");

    // Publishing the pending rename leaves both earlier addresses working.
    go_live(&app, &draft(&app, &renamed).await).await;
    for old in ["/career/old-name", "/work/career/old-name"] {
        assert_eq!(visit(&app, old).await, "/work/career/new-name");
    }

    // Moving back restores every address, and the ones in between lead there.
    let (status, back) = move_section(&app, &section, "/career", true).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    for (slug, seen) in [
        ("/career", "/career at /career"),
        ("/career/pay", "/career/pay at /career/pay"),
        ("/work/career", "/career"),
        ("/work/career/pay", "/career/pay"),
    ] {
        assert_eq!(visit(&app, slug).await, seen, "{slug}");
    }
    assert_eq!(
        draft(&app, &section).await.aliases,
        vec![path("/work/career")]
    );
}

#[tokio::test]
async fn a_move_stops_when_other_pages_would_move_than_the_plan_showed() {
    let app = setup().await;
    let section = create_test_page(&app, "/career").await;
    let article = create_test_page(&app, "/career/pay").await;
    go_live(&app, &section).await;
    go_live(&app, &article).await;
    let url = format!("/api/admin/pages/{}/move", section.id);
    let plan = async || {
        let uri = format!("{url}?to=/work");
        ask(&app, "GET", &uri, Value::Null).await.1["pages"].take()
    };
    let before = plan().await;
    let mut change = json!(article);
    change["title"] = json!("Changed by someone else");
    save(&app, change).await;
    let added = create_test_page(&app, "/career/added").await;
    let body = json!({"to":"/work", "pages": before, "live": true});
    let (status, _) = ask(&app, "POST", &url, body.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(visit(&app, "/career").await, "/career at /career");
    assert_eq!(visit(&app, "/work").await, "404");
    // Someone editing an article does not stop the move, and keeps the edit.
    let delete = format!("/api/admin/pages/{}", added.id);
    ask(&app, "DELETE", &delete, Value::Null).await;
    assert_eq!(ask(&app, "POST", &url, body).await.0, StatusCode::OK);
    assert_eq!(visit(&app, "/work/pay").await, "/career/pay at /work/pay");
    assert_eq!(draft(&app, &article).await.title, "Changed by someone else");
}

#[tokio::test]
async fn a_draft_move_can_go_live_later_without_the_other_edits() {
    let app = setup().await;
    let section = create_test_page(&app, "/career").await;
    let article = create_test_page(&app, "/career/pay").await;
    go_live(&app, &section).await;
    go_live(&app, &article).await;
    assert_eq!(
        move_section(&app, &section, "/first", false).await.0,
        StatusCode::OK
    );
    assert_eq!(
        visit(&app, "/career/pay").await,
        "/career/pay at /career/pay"
    );
    let mut change = json!(draft(&app, &article).await);
    change["title"] = json!("Not ready");
    save(&app, change).await;
    // A second move before the first went live still takes the live pages along.
    assert_eq!(
        move_section(&app, &section, "/second", false).await.0,
        StatusCode::OK
    );
    assert_eq!(
        move_section(&app, &section, "/second", true).await.0,
        StatusCode::OK
    );
    assert_eq!(
        visit(&app, "/second/pay").await,
        "/career/pay at /second/pay"
    );
    assert_eq!(visit(&app, "/career/pay").await, "/second/pay");
    assert_eq!(visit(&app, "/first/pay").await, "404");
    assert_eq!(draft(&app, &article).await.title, "Not ready");
}

#[tokio::test]
async fn a_schedule_still_fires_after_a_move_and_leaves_no_dead_address() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let mut conn = app.db.admin.get_conn().unwrap();
    // One section moves live before its article is due, the other moves only its drafts.
    for (from, to, live) in [("/career", "/work", true), ("/news", "/press", false)] {
        let section = create_test_page(&app, from).await;
        let article = create_test_page(&app, &format!("{from}/pay")).await;
        go_live(&app, &section).await;
        let url = format!("/api/admin/pages/{}/schedule", article.id);
        let body = json!({"revision": article.revision, "publish_at": unix_now() + 3600});
        assert_eq!(ask(&app, "PUT", &url, body).await.0, StatusCode::OK);
        assert_eq!(
            move_section(&app, &section, to, live).await.0,
            StatusCode::OK
        );
        conn.query_drop(format!(
            "UPDATE `{}`.scheduled_publications SET publish_at=1",
            app.db.name
        ))
        .unwrap();
        assert_eq!(state.publish_due().await.unwrap(), 1);
        let (old, new) = (format!("{from}/pay"), format!("{to}/pay"));
        if !live {
            assert_eq!(visit(&app, &old).await, format!("{old} at {old}"));
            go_live(&app, &draft(&app, &article).await).await;
        }
        assert_eq!(visit(&app, &new).await, format!("{old} at {new}"));
        assert_eq!(visit(&app, &old).await, new);
    }
}

#[tokio::test]
async fn moving_back_leaves_an_old_address_with_the_page_that_took_it() {
    let app = setup().await;
    let section = create_test_page(&app, "/career").await;
    let article = create_test_page(&app, "/career/pay").await;
    go_live(&app, &section).await;
    go_live(&app, &article).await;
    assert_eq!(
        move_section(&app, &section, "/work", true).await.0,
        StatusCode::OK
    );
    // An editor gives up the old address of the article, and a new page takes it.
    let mut change = json!(draft(&app, &article).await);
    change["aliases"] = json!([]);
    go_live(&app, &save(&app, change).await).await;
    let newer = create_test_page(&app, "/career/pay").await;
    go_live(&app, &newer).await;
    let url = format!("/api/admin/pages/{}/move?to=/career", section.id);
    let (status, body) = ask(&app, "GET", &url, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(visit(&app, "/work/pay").await, "/career/pay at /work/pay");
    assert_eq!(
        visit(&app, "/career/pay").await,
        "/career/pay at /career/pay"
    );
    // Another destination still works, and the taken address stays with the newer page.
    assert_eq!(
        move_section(&app, &section, "/jobs", true).await.0,
        StatusCode::OK
    );
    assert_eq!(visit(&app, "/work/pay").await, "/jobs/pay");
    assert_eq!(draft(&app, &newer).await.slug, "/career/pay");
    assert_eq!(
        visit(&app, "/career/pay").await,
        "/career/pay at /career/pay"
    );
}

#[tokio::test]
async fn branch_moves_revalidate_descendant_drafts() {
    let app = setup().await;
    let mut parent = create_test_page(&app, "/about").await;
    let child = create_test_page(&app, "/about/team").await;
    // A draft saved before a validation rule existed, or edited in MySQL directly.
    Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .exec_drop(
            "UPDATE pages SET data=JSON_SET(data,'$.title','') WHERE id=?",
            (&child.id,),
        )
        .unwrap();
    parent.slug = path("/company");
    let response = call(
        &app.app,
        "PUT",
        &format!("/api/admin/pages/{}", parent.id),
        Some(&app.cookie),
        Some(&parent),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let pages = bootstrap(&app).await.pages;
    assert!(pages.iter().any(|p| p.slug == "/about/team"));
}

#[tokio::test]
async fn branch_moves_reject_cycles_collisions_root_moves_and_long_descendants_atomically() {
    let app = setup().await;
    let parent = create_test_page(&app, "/a").await;
    create_test_page(&app, "/a/team").await;
    create_test_page(&app, "/destination/team").await;
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    for (path, status) in [
        ("/a/nested".to_string(), StatusCode::BAD_REQUEST),
        ("/destination".to_string(), StatusCode::CONFLICT),
        (format!("/{}", "x".repeat(2045)), StatusCode::BAD_REQUEST),
    ] {
        let mut moved = serde_json::to_value(&parent).unwrap();
        moved["slug"] = json!(path);
        assert_eq!(
            call(
                &app.app,
                "PUT",
                &format!("/api/admin/pages/{}", parent.id),
                Some(&app.cookie),
                Some(&moved)
            )
            .await
            .status(),
            status
        );
        assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    }
    let mut home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.slug == "/")
        .unwrap();
    home.slug = path("/moved-home");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &format!("/api/admin/pages/{}", home.id),
            Some(&app.cookie),
            Some(&home)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    // Moving to a missing ancestor can overlap old subtree paths without a real collision.
    let mut nested = create_test_page(&app, "/folder/branch").await;
    let nested_child = create_test_page(&app, "/folder/branch/branch").await;
    nested.slug = path("/folder");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            &format!("/api/admin/pages/{}", nested.id),
            Some(&app.cookie),
            Some(&nested)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        bootstrap(&app)
            .await
            .pages
            .iter()
            .find(|p| p.id == nested_child.id)
            .unwrap()
            .slug,
        "/folder/branch"
    );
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

#[tokio::test]
async fn cli_pull_push_round_trip_definitions_and_dry_run_rolls_back() {
    use std::process::Command;
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let run = |command: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_baddiecore"))
            .arg(command)
            .arg(dir.path())
            .args(flags)
            .env("DATABASE_URL", &app.db.url)
            .output()
            .unwrap()
    };
    let ok = |command: &str, flags: &[&str]| {
        let result = run(command, flags);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    ok("pull", &[]);
    assert!(!dir.path().join("pages").exists());
    let template_path = dir.path().join("templates/homepage.yaml");
    let original = std::fs::read(&template_path).unwrap();
    ok("pull", &[]);
    assert_eq!(std::fs::read(&template_path).unwrap(), original);
    edit_yaml(&template_path, |v| {
        v["description"] = json!("Reviewed in git")
    });
    ok("push", &["--dry-run"]);
    assert_ne!(
        bootstrap(&app).await.templates[0].description,
        "Reviewed in git"
    );
    ok("push", &[]);
    assert_eq!(
        bootstrap(&app).await.templates[0].description,
        "Reviewed in git"
    );
    // Content pages never travel through Git; they use packages.
    assert!(!run("pull", &["--pages"]).status.success());
    assert!(!dir.path().join("pages").exists());
}

#[tokio::test]
async fn imports_validate_existing_drafts_and_preserve_live_snapshots() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision": 1}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    pull(&pool, dir.path(), false).unwrap();
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    let component_type_path = dir.path().join("component-types/hero.yaml");
    let field = |required| json!({"name":"new_field","label":"New field","kind":"text","required":required});
    edit_yaml(&component_type_path, |v| {
        v["fields"].as_array_mut().unwrap().push(field(true))
    });
    // A required field would break the home draft, so nothing changes.
    assert!(push(&pool, dir.path(), false, false).is_err());
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    edit_yaml(&component_type_path, |v| {
        *v["fields"].as_array_mut().unwrap().last_mut().unwrap() = field(false)
    });
    push(&pool, dir.path(), false, true).unwrap();
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    push(&pool, dir.path(), false, false).unwrap();
    let data = bootstrap(&app).await;
    let hero = data
        .component_types
        .iter()
        .find(|c| c.id == "hero")
        .unwrap();
    assert!(hero.fields.iter().any(|f| f.name == "new_field"));
    assert_eq!(
        (data.pages[0].revision, data.pages[0].published_revision),
        (1, Some(1))
    );
    let live: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert!(
        !live
            .component_types
            .iter()
            .find(|c| c.id == "hero")
            .unwrap()
            .fields
            .iter()
            .any(|f| f.name == "new_field")
    );
    // Definitions reach another initialized instance; its pages are untouched.
    let other = setup().await;
    let other_pool = Pool::new(Opts::from_url(&other.db.url).unwrap()).unwrap();
    let pages = bootstrap(&other).await.pages;
    push(&other_pool, dir.path(), false, false).unwrap();
    let imported = bootstrap(&other).await;
    assert_eq!(imported.pages, pages);
    let hero = imported
        .component_types
        .iter()
        .find(|c| c.id == "hero")
        .unwrap();
    assert!(hero.fields.iter().any(|f| f.name == "new_field"));
}

#[tokio::test]
async fn package_path_swaps_are_atomic_and_bring_missing_definitions() {
    let app = setup().await;
    let first = create_test_page(&app, "/first").await;
    let second = create_test_page(&app, "/second").await;
    let package = export_package(&app, "/").await;
    let first_entry = format!("pages/{}.yaml", first.id);
    let second_entry = format!("pages/{}.yaml", second.id);
    let install = |app: &TestApp, body| {
        let (router, cookie) = (app.app.clone(), app.cookie.clone());
        async move { raw_call(&router, "POST", "/api/admin/package", &cookie, body).await }
    };
    let half = repack(&package, |files| {
        files.get_mut(&first_entry).unwrap()["data"]["slug"] = json!("/second")
    });
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    assert_eq!(install(&app, half).await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    let swapped = repack(&package, |files| {
        files.get_mut(&first_entry).unwrap()["data"]["slug"] = json!("/second");
        files.get_mut(&second_entry).unwrap()["data"]["slug"] = json!("/first");
    });
    assert_eq!(install(&app, swapped).await.status(), StatusCode::OK);
    let pages = bootstrap(&app).await.pages;
    let slug = |id: &str| pages.iter().find(|p| p.id == id).unwrap().slug.clone();
    assert_eq!(
        (slug(first.id.as_str()), slug(second.id.as_str())),
        (path("/second"), path("/first"))
    );

    // New definitions arrive with the pages that use them in another installation.
    let bundled = repack(&package, |files| {
        let mut component_type = files["component-types/text.yaml"].clone();
        component_type["data"]["id"] = json!("package-component");
        files.insert(
            "component-types/package-component.yaml".into(),
            component_type,
        );
        let mut template = files["templates/homepage.yaml"].clone();
        template["data"]["id"] = json!("package-template");
        template["data"]["regions"][0]["allowed_component_types"] = json!(["package-component"]);
        files.insert("templates/package-template.yaml".into(), template);
        files.get_mut(&second_entry).unwrap()["data"]["template_id"] = json!("package-template");
    });
    let other = setup().await;
    let response = install(&other, bundled).await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(
        (
            result["component_types_added"].clone(),
            result["templates_added"].clone()
        ),
        (json!(1), json!(1))
    );
    let imported = bootstrap(&other).await;
    let page = imported.pages.iter().find(|p| p.id == second.id).unwrap();
    assert_eq!(page.template_id, "package-template");
    assert_eq!((page.revision, page.published_revision), (1, None));
}

#[tokio::test]
async fn forced_pull_repairs_malformed_exports_and_never_reads_pages() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    let hero = dir.path().join("component-types/hero.yaml");
    let original = std::fs::read(&hero).unwrap();
    let obsolete = dir.path().join("component-types/deleted.yaml");
    let notes = dir.path().join("component-types/notes.txt");
    std::fs::write(&hero, "invalid: [").unwrap();
    std::fs::write(&obsolete, "invalid too: [").unwrap();
    std::fs::write(&notes, "keep this").unwrap();
    // Both are file-side changes that pull leaves for push, which rejects them.
    let sync = pull(&pool, dir.path(), false).unwrap();
    assert_eq!(sync.pending.len(), 2);
    assert_eq!(std::fs::read_to_string(&hero).unwrap(), "invalid: [");
    assert!(push(&pool, dir.path(), false, false).is_err());
    pull(&pool, dir.path(), true).unwrap();
    assert_eq!(std::fs::read(&hero).unwrap(), original);
    assert!(!obsolete.exists());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "keep this");
    assert!(!dir.path().join("pages").exists());
    // This would fail if pull still deserialized pages.
    pool.get_conn()
        .unwrap()
        .query_drop("UPDATE pages SET data='not json'")
        .unwrap();
    pull(&pool, dir.path(), true).unwrap();
}

#[tokio::test]
async fn cms_origin_policy_uses_the_builtin_providers_transport_configuration() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    for secure in [false, true] {
        let app = router(
            AppState::open(&db.url, Some(PASSWORD.into()), secure, memory()).unwrap(),
            dir.path(),
        );
        let login = call(
            &app,
            "POST",
            "/api/login",
            None,
            Some(&json!({"username":"admin","password":PASSWORD})),
        )
        .await;
        let cookie = login.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        // The prefix stops a sibling subdomain from planting a session.
        assert_eq!(cookie.starts_with("__Host-"), secure, "{cookie}");
        for (origin, allowed) in [
            ("http://cms.example", !secure),
            ("https://cms.example", secure),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/admin/pages/home/publish")
                        .header(header::HOST, "cms.example")
                        .header(header::ORIGIN, origin)
                        .header(header::COOKIE, cookie)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(r#"{"revision":1}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if allowed {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{origin}, secure={secure}"
            );
        }
    }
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

#[tokio::test]
async fn membership_scopes_and_admin_routes_cannot_be_bypassed() {
    let app = setup().await;
    let mut org = members(&app).await;
    let scoped = member_app(&app);
    let news = create_test_page(&app, "/news").await;
    let child = create_test_page(&app, "/news/child").await;
    create_test_page(&app, "/newspaper").await;
    create_test_page(&app, "/other").await;
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    for id in ["unknown", "Admin"] {
        assert_eq!(
            call(
                &scoped,
                "GET",
                "/api/admin/bootstrap",
                Some(id),
                None::<&Value>
            )
            .await
            .status(),
            StatusCode::FORBIDDEN
        );
    }
    let visible: Bootstrap = read(
        call(
            &scoped,
            "GET",
            "/api/admin/bootstrap",
            Some("editor"),
            None::<&Value>,
        )
        .await,
    )
    .await;
    let slugs: Vec<_> = visible.pages.iter().map(|p| p.slug.as_str()).collect();
    assert_eq!(slugs.len(), 3);
    assert!(
        slugs.contains(&"/news") && slugs.contains(&"/news/child") && slugs.contains(&"/other")
    );
    assert_eq!(visible.edits.len(), 3);
    for page in &visible.pages {
        assert!(
            visible
                .edits
                .iter()
                .any(|edit| edit.page_id == page.id.as_str()
                    && edit.edited_by.as_deref() == Some("admin"))
        );
    }
    for role in ["editor", "reviewer"] {
        for (method, url, body) in [
            (
                "POST",
                "/api/admin/pages/home/publish",
                json!({"revision":home.revision}),
            ),
            ("DELETE", "/api/admin/pages/home", json!({})),
            (
                "POST",
                "/api/admin/component-types",
                json!({"name":"X","description":"","renderer":"text","fields":[]}),
            ),
            (
                "PUT",
                "/api/admin/component-types/text",
                json!({"id":"text","name":"X","description":"","renderer":"text","fields":[]}),
            ),
            (
                "POST",
                "/api/admin/templates",
                json!({"name":"X","description":"","regions":[]}),
            ),
            (
                "PUT",
                "/api/admin/templates/homepage",
                json!({"id":"homepage","name":"X","description":"","regions":[]}),
            ),
            ("PUT", "/api/admin/organization", org.clone()),
        ] {
            assert_eq!(
                call(&scoped, method, url, Some(role), Some(&body))
                    .await
                    .status(),
                StatusCode::FORBIDDEN,
                "{role} {url}"
            );
        }
        assert_eq!(
            call(
                &scoped,
                "GET",
                "/api/admin/organization",
                Some(role),
                None::<&Value>
            )
            .await
            .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(
            &scoped,
            "PUT",
            "/api/admin/pages/home",
            Some("editor"),
            Some(&home)
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            "/api/admin/pages/home/submit",
            Some("editor"),
            Some(&json!({"revision":1}))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            "/api/admin/pages",
            Some("editor"),
            Some(&json!({"title":"escape","slug":"/newspaper/x","template_id":"homepage"}))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let mut moved = news.clone();
    moved.slug = path("/outside");
    assert_eq!(
        call(
            &scoped,
            "PUT",
            &format!("/api/admin/pages/{}", news.id),
            Some("editor"),
            Some(&moved)
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let after = bootstrap(&app).await;
    assert_eq!(
        after.pages.iter().find(|p| p.id == child.id).unwrap(),
        &child
    );
    // Valid move affects descendants and increments their revisions.
    moved.slug = path("/other/news");
    assert_eq!(
        call(
            &scoped,
            "PUT",
            &format!("/api/admin/pages/{}", news.id),
            Some("editor"),
            Some(&moved)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let after = bootstrap(&app).await;
    let moved_child = after.pages.iter().find(|p| p.id == child.id).unwrap();
    assert_eq!(moved_child.slug, "/other/news/child");
    assert_eq!(moved_child.revision, child.revision + 1);
    // Revoking group access takes effect without reauthentication.
    org["groups"][0]["paths"] = json!([]);
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/organization",
            Some(&app.cookie),
            Some(&org)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            "/api/admin/pages",
            Some("editor"),
            Some(&json!({"title":"denied","slug":"/news/new","template_id":"homepage"}))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    // Stale membership writes cannot restore revoked grants.
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/organization",
            Some(&app.cookie),
            Some(&org)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn reviews_bind_submission_content_schema_and_transitions() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let submit_url = format!("/api/admin/pages/{}/submit", page.id);
    let review_url = format!("/api/admin/reviews/{}", page.id);
    let page_url = format!("/api/admin/pages/{}", page.id);
    let submit = |revision| json!({"revision":revision});
    let decision = |review: &Value, approve, feedback| json!({"revision":review["content"]["page"]["revision"],"submission_id":review["submission_id"],"approve":approve,"feedback":feedback});
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    assert_eq!(review["status"], "submitted");
    // Lists get a submission's heading; opening it reads the rest.
    let get = async |uri: &str, member: &str| {
        let response = call(&scoped, "GET", uri, Some(member), None::<&Value>).await;
        (response.status(), read::<Value>(response).await)
    };
    let (_, overview) = get("/api/admin/overview", "reviewer").await;
    let mut listed = review.clone();
    listed["content"] = json!({"page": {"title": page.title, "slug": page.slug, "seo": page.seo, "revision": page.revision}});
    assert_eq!(overview["reviews"], json!([listed]));
    assert_eq!(
        get(&review_url, "editor").await,
        (StatusCode::OK, review.clone())
    );
    let (status, _) = get("/api/admin/reviews/home", "reviewer").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get("/api/admin/reviews/home", "editor").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("editor"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, false, "  "))
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let rejected: Value = read(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, false, "Please add detail")),
        )
        .await,
    )
    .await;
    assert_eq!(rejected["status"], "changes_requested");
    assert_eq!(rejected["feedback"], "Please add detail");
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    page.title = "Changed after submission".into();
    page = read(call(&scoped, "PUT", &page_url, Some("editor"), Some(&page)).await).await;
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    let mut template = bootstrap(&app).await.templates[0].clone();
    template.name = "Changed schema".into();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&app.cookie),
            Some(&template)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let replacement: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    // Same page revision, different schema/submission. An old tab must not approve it.
    assert_ne!(review["submission_id"], replacement["submission_id"]);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let approved: Value = read(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&replacement, true, "Ready")),
        )
        .await,
    )
    .await;
    assert_eq!(approved["status"], "approved");
    let public: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(public.page.title, "Changed after submission");
    assert_eq!(public.template.name, "Changed schema");
    assert_eq!(public.page.published_revision, Some(page.revision));
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&replacement, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    // Existing published pages follow the same review process; edits stay private.
    page.published_revision = public.page.published_revision;
    page.title = "Second edition".into();
    let page: Page = read(call(&scoped, "PUT", &page_url, Some("editor"), Some(&page)).await).await;
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    let before: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(before, public);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let after: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(after.page.title, "Second edition");
}

#[tokio::test]
async fn membership_rejects_orphaned_groups_and_last_admin_removal_atomically() {
    let app = setup().await;
    let org = members(&app).await;
    let mut orphaned_group = org.clone();
    orphaned_group["groups"] = json!([]);
    let mut no_admin = org.clone();
    no_admin["members"][0]["role"] = json!("reviewer");
    for invalid in [orphaned_group, no_admin] {
        assert_eq!(
            call(
                &app.app,
                "PUT",
                "/api/admin/organization",
                Some(&app.cookie),
                Some(&invalid),
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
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
        assert_eq!(current, org);
    }
}

#[tokio::test]
async fn headless_keys_are_disabled_by_default_and_cannot_cross_capabilities() {
    let disabled = setup().await;
    assert_eq!(
        key_call(
            &disabled.app,
            "GET",
            "/api/headless/pages",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    let app = headless_setup().await;
    for uri in ["/api/headless/pages", "/api/headless/content?slug=/"] {
        for cookie in [None, Some(app.cookie.as_str())] {
            let response = call(&app.app, "GET", uri, cookie, None::<&Value>).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
        }
        for key in [COMPONENT_KEY, "wrong", "test-content-key-0123456789abcdee"] {
            assert_eq!(
                key_call(&app.app, "GET", uri, key, None).await.status(),
                StatusCode::UNAUTHORIZED
            );
        }
    }
    assert_eq!(
        key_call(&app.app, "HEAD", "/api/headless/pages", CONTENT_KEY, None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/app-promo",
            CONTENT_KEY,
            Some(&json!({}))
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    for key in [CONTENT_KEY, COMPONENT_KEY] {
        assert_eq!(
            key_call(&app.app, "GET", "/api/admin/bootstrap", key, None)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            key_call(
                &app.app,
                "POST",
                "/api/admin/pages/home/publish",
                key,
                Some(&json!({"revision":1}))
            )
            .await
            .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/headless/pages")
                .header(header::AUTHORIZATION, format!("Bearer {CONTENT_KEY}"))
                .header(header::AUTHORIZATION, format!("Bearer {CONTENT_KEY}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    for (authorization, status) in [
        (format!("bearer {CONTENT_KEY}"), StatusCode::OK),
        (format!("BEARER {CONTENT_KEY}"), StatusCode::OK),
        (format!("Basic {CONTENT_KEY}"), StatusCode::UNAUTHORIZED),
        (format!("Bearer{CONTENT_KEY}"), StatusCode::UNAUTHORIZED),
    ] {
        let response = app
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/headless/pages")
                    .header(header::AUTHORIZATION, authorization)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    assert_eq!(
        call(
            &app.app,
            "GET",
            &format!("/api/headless/pages?api_key={CONTENT_KEY}"),
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn headless_external_component_types_are_editor_definitions_and_delivery_is_snapshot_only() {
    let app = headless_setup().await;
    let uri = "/api/headless/component-types/app-promo";
    let mut component_type = json!({"id":"app-promo", "name":"Product promotion", "description":"Rendered by the shop",
    "renderer":"external", "fields":[
        {"name":"headline", "label":"Headline", "kind":"text", "required":true},
        {"name":"destination", "label":"Destination", "kind":"url", "required":false}
    ]});
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(read::<Value>(response).await, component_type);
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type))
            .await
            .status(),
        StatusCode::OK
    );
    let data = bootstrap(&app).await;
    assert!(
        data.component_types
            .iter()
            .any(|c| c.id == "app-promo" && c.renderer == baddiecore::Renderer::External)
    );
    let mut template = serde_json::to_value(&data.templates[0]).unwrap();
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("app-promo"));
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&app.cookie),
            Some(&template)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut page =
        serde_json::to_value(data.pages.iter().find(|p| p.id == "home").unwrap()).unwrap();
    page["components"].as_array_mut().unwrap().push(
        json!({"id":"promo-instance", "type_id":"app-promo", "region":"main",
        "fields":{"headline":"Summer offer", "destination":"/shop/summer"}}),
    );
    let page: Value = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;
    let empty: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    assert_eq!(empty, json!([]));
    assert_eq!(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision":page["revision"]}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let response = key_call(
        &app.app,
        "GET",
        "/api/headless/content?slug=/",
        CONTENT_KEY,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let snapshot: Value = read(response).await;
    assert_eq!(
        snapshot["page"]["components"][2]["fields"]["headline"],
        "Summer offer"
    );
    assert_eq!(
        snapshot["component_types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "app-promo")
            .unwrap(),
        &component_type
    );
    assert_eq!(snapshot["template"]["regions"][0]["name"], "main");

    // Draft and schema updates must not leak private titles or field values.
    let mut draft = page;
    draft["title"] = json!("Private title");
    draft["components"][2]["fields"]["headline"] = json!("Private offer");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&draft)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Hidden page", "slug":"/hidden", "template_id":"homepage"}))
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    component_type["name"] = json!("Draft schema name");
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type))
            .await
            .status(),
        StatusCode::OK
    );
    let unchanged: Value = read(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/",
            CONTENT_KEY,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(unchanged, snapshot);
    let listing: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    assert_eq!(
        listing,
        json!([{"id":"home", "title":"Home", "slug":"/", "template_id":"homepage", "revision":2, "fields":{}, "audience":"public"}])
    );
    assert_eq!(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/hidden",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    let mut invalid = component_type.clone();
    invalid["fields"] = json!([]);
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&invalid))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let current = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "app-promo")
        .unwrap();
    assert_eq!(serde_json::to_value(current).unwrap(), component_type);
}

#[tokio::test]
async fn headless_registration_validates_ids_schemas_and_protects_builtin_component_types() {
    let app = headless_setup().await;
    let valid = json!({"id":"app-card", "name":"Card", "description":"", "renderer":"external",
        "fields":[{"name":"title", "label":"Title", "kind":"text", "required":true}]});
    for (uri, input) in [
        ("/api/headless/component-types/different", valid.clone()),
        ("/api/headless/component-types/bad.id", {
            let mut v = valid.clone();
            v["id"] = json!("bad.id");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["name"] = json!("");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["renderer"] = json!("hero");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["fields"]
                .as_array_mut()
                .unwrap()
                .push(valid["fields"][0].clone());
            v
        }),
    ] {
        assert_eq!(
            key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&input))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let mut collision = valid.clone();
    collision["id"] = json!("hero");
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/hero",
            COMPONENT_KEY,
            Some(&collision)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(bootstrap(&app).await.component_types.len(), 4);
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/app-card",
            COMPONENT_KEY,
            Some(&valid)
        )
        .await
        .status(),
        StatusCode::CREATED
    );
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

#[tokio::test]
async fn packages_move_page_branches_between_installations_as_drafts() {
    let source = setup().await;
    let template: Value = read(
        call(
            &source.app,
            "POST",
            "/api/admin/templates",
            Some(&source.cookie),
            Some(&json!({"name":"Article","description":"","regions":[
                {"name":"main","allowed_component_types":["text"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let template_id = template["id"].as_str().unwrap().to_owned();
    let response = call(
        &source.app,
        "POST",
        "/api/admin/pages",
        Some(&source.cookie),
        Some(&json!({"title":"News","slug":"/news","template_id":template_id})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let news: Page = read(response).await;
    let story = create_test_page(&source, "/news/story").await;
    create_test_page(&source, "/newspaper").await;
    // Definitions already on the target belong to Git and must not be overwritten.
    let mut homepage = bootstrap(&source)
        .await
        .templates
        .into_iter()
        .find(|t| t.id == "homepage")
        .unwrap();
    homepage.description = "Changed only on the source".into();
    let response = call(
        &source.app,
        "PUT",
        "/api/admin/templates/homepage",
        Some(&source.cookie),
        Some(&homepage),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let package = export_package(&source, "/news").await;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package.clone())).unwrap();
    let names = package_names(&package);
    assert!(names.contains(&format!("pages/{}.yaml", news.id)));
    assert!(names.contains(&format!("pages/{}.yaml", story.id)));
    assert!(names.contains(&format!("templates/{template_id}.yaml")));
    assert!(names.contains(&"component-types/text.yaml".to_owned()));
    assert_eq!(names.iter().filter(|n| n.starts_with("pages/")).count(), 2);
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name(&format!("pages/{}.yaml", news.id)).unwrap(),
        &mut text,
    )
    .unwrap();
    assert!(text.contains("slug: /news") && !text.contains("revision"));

    let target = setup().await;
    let original = bootstrap(&target).await;
    // A different page already owns one of the paths: nothing is installed.
    let blocker = create_test_page(&target, "/news/story").await;
    let before = serde_json::to_value(bootstrap(&target).await).unwrap();
    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        package.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        serde_json::to_value(bootstrap(&target).await).unwrap(),
        before
    );
    let response = call(
        &target.app,
        "DELETE",
        &format!("/api/admin/pages/{}", blocker.id),
        Some(&target.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        package.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(result["created"], json!(["/news", "/news/story"]));
    assert_eq!(result["templates_added"], 1);
    assert_eq!(result["component_types_added"], 0);
    let installed = bootstrap(&target).await;
    let page = installed.pages.iter().find(|p| p.id == news.id).unwrap();
    assert_eq!((page.revision, page.published_revision), (1, None));
    assert_eq!(page.template_id.as_str(), template_id);
    assert_eq!(installed.templates.len(), original.templates.len() + 1);
    assert_eq!(
        installed
            .templates
            .iter()
            .find(|t| t.id == "homepage")
            .unwrap()
            .description,
        original
            .templates
            .iter()
            .find(|t| t.id == "homepage")
            .unwrap()
            .description
    );

    // Reinstalling is idempotent; changed pages get the target's next revision.
    let result: Value = read(
        raw_call(
            &target.app,
            "POST",
            "/api/admin/package",
            &target.cookie,
            package,
        )
        .await,
    )
    .await;
    assert_eq!(result["unchanged"], json!(["/news", "/news/story"]));
    let mut renamed = news.clone();
    renamed.title = "Latest news".into();
    let response = call(
        &source.app,
        "PUT",
        &format!("/api/admin/pages/{}", news.id),
        Some(&source.cookie),
        Some(&renamed),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(
        raw_call(
            &target.app,
            "POST",
            "/api/admin/package",
            &target.cookie,
            export_package(&source, "/news").await,
        )
        .await,
    )
    .await;
    assert_eq!(result["updated"], json!(["/news"]));
    let page = bootstrap(&target)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == news.id)
        .unwrap();
    assert_eq!((page.title.as_str(), page.revision), ("Latest news", 2));

    // The whole site exports from "/"; empty paths and junk uploads are rejected.
    let site = export_package(&source, "/").await;
    assert_eq!(
        package_names(&site)
            .iter()
            .filter(|n| n.starts_with("pages/"))
            .count(),
        4
    );
    for (method, uri, body) in [
        ("GET", "/api/admin/package?path=/missing", Vec::new()),
        ("POST", "/api/admin/package", b"not a zip".to_vec()),
    ] {
        let response = raw_call(&target.app, method, uri, &target.cookie, body).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[tokio::test]
async fn packages_are_admin_only() {
    let app = setup().await;
    members(&app).await;
    let package = export_package(&app, "/").await;
    let members = member_app(&app);
    for cookie in ["editor", "reviewer"] {
        let response = raw_call(
            &members,
            "GET",
            "/api/admin/package?path=/",
            cookie,
            Vec::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        // Junk gets 403, not 400: non-admins are refused before the server unzips anything.
        for body in [package.clone(), b"not a zip".to_vec()] {
            let response = raw_call(&members, "POST", "/api/admin/package", cookie, body).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    let response = raw_call(&members, "POST", "/api/admin/package", "admin", package).await;
    assert_eq!(response.status(), StatusCode::OK);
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

#[tokio::test]
async fn deletions_travel_through_git_without_resurrection_or_lost_work() {
    use baddiecore::serialization::{Side, pull, push, status};
    let repo = tempfile::tempdir().unwrap();
    let dir = repo.path();
    let pool = |app: &TestApp| Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let (alice, bob, prod) = (setup().await, setup().await, setup().await);
    let (alice_db, bob_db, prod_db) = (pool(&alice), pool(&bob), pool(&prod));
    // Pushing requires an export directory that tracks the group.
    assert!(push(&bob_db, dir, false, false).is_err());

    let article: Value = read(
        call(
            &alice.app,
            "POST",
            "/api/admin/templates",
            Some(&alice.cookie),
            Some(&json!({"name":"Article","description":"","regions":[
                {"name":"main","allowed_component_types":["text"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let article = article["id"].as_str().unwrap().to_owned();
    let article_file = dir.join(format!("templates/{article}.yaml"));
    pull(&alice_db, dir, false).unwrap();
    assert!(article_file.exists() && dir.join("baddiecore.yaml").exists());
    for db in [&bob_db, &prod_db] {
        let sync = push(db, dir, false, false).unwrap();
        assert_eq!(sync.applied.len(), 1, "{:?}", sync.applied);
        assert_eq!(sync.applied[0].action, "added");
    }

    // Alice deletes the template in her CMS; pull deletes its file.
    let uri = format!("/api/admin/templates/{article}");
    assert_eq!(
        send(&alice, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&alice, "DELETE", &uri, None).await,
        StatusCode::NOT_FOUND
    );
    let sync = pull(&alice_db, dir, false).unwrap();
    assert_eq!(sync.applied[0].action, "deleted");
    assert!(!article_file.exists());

    // Bob sees an incoming deletion. Pulling first must not export the template back.
    let changes = status(&bob_db, dir).unwrap();
    assert_eq!(
        (changes[0].side, changes[0].action),
        (Side::Files, "deleted")
    );
    let sync = pull(&bob_db, dir, false).unwrap();
    assert!(sync.applied.is_empty() && !article_file.exists());
    push(&bob_db, dir, false, false).unwrap();
    assert!(template(&bob, &article).await.is_none());
    assert!(status(&bob_db, dir).unwrap().is_empty());

    // Work that exists only in Bob's database survives his push, waiting for his pull.
    let landing: Value = read(
        call(
            &bob.app,
            "POST",
            "/api/admin/templates",
            Some(&bob.cookie),
            Some(&json!({"name":"Landing","description":"","regions":[
                {"name":"main","allowed_component_types":["hero"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let landing = landing["id"].as_str().unwrap().to_owned();
    let sync = push(&bob_db, dir, false, false).unwrap();
    assert_eq!(sync.pending.len(), 1);
    assert_eq!(sync.pending[0].side, Side::Database);
    assert!(template(&bob, &landing).await.is_some());

    // A template still used by pages is not deleted; the push changes nothing.
    let response = call(
        &prod.app,
        "POST",
        "/api/admin/pages",
        Some(&prod.cookie),
        Some(&json!({"title":"News","slug":"/news","template_id":article})),
    )
    .await;
    let news: Page = read(response).await;
    let error = push(&prod_db, dir, false, false).unwrap_err();
    assert!(
        error
            .0
            .contains(&format!("template {article} is still used by page /news")),
        "{error}"
    );
    assert!(template(&prod, &article).await.is_some());
    let uri = format!("/api/admin/pages/{}", news.id);
    assert_eq!(
        send(&prod, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    push(&prod_db, dir, false, false).unwrap();
    assert!(template(&prod, &article).await.is_none());

    // Component types in use by templates or pages cannot be deleted through the API either.
    let response = call(
        &alice.app,
        "DELETE",
        "/api/admin/component-types/cards",
        Some(&alice.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: Value = read(response).await;
    assert_eq!(
        error["error"],
        "component type cards is still used by template Homepage"
    );
    let mut homepage = template(&alice, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .retain(|c| c != "cards");
    homepage.description = "Without cards".into();
    let body = serde_json::to_value(&homepage).unwrap();
    assert_eq!(
        send(&alice, "PUT", "/api/admin/templates/homepage", Some(&body)).await,
        StatusCode::OK
    );
    assert_eq!(
        send(&alice, "DELETE", "/api/admin/component-types/cards", None).await,
        StatusCode::NO_CONTENT
    );
    pull(&alice_db, dir, false).unwrap();
    assert!(!dir.join("component-types/cards.yaml").exists());

    // Bob also edited the homepage, so it conflicts; neither command guesses.
    let mut mine = template(&bob, "homepage").await.unwrap();
    mine.description = "Bob's version".into();
    let body = serde_json::to_value(&mine).unwrap();
    send(&bob, "PUT", "/api/admin/templates/homepage", Some(&body)).await;
    let before = std::fs::read(dir.join("templates/homepage.yaml")).unwrap();
    assert!(push(&bob_db, dir, false, false).is_err());
    assert!(pull(&bob_db, dir, false).is_err());
    assert_eq!(
        std::fs::read(dir.join("templates/homepage.yaml")).unwrap(),
        before
    );
    assert!(
        bootstrap(&bob)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );
    // Forcing makes Bob's database mirror the files, discarding his homepage edit and his
    // unpulled template. A dry run shows that first.
    let sync = push(&bob_db, dir, true, true).unwrap();
    assert!(
        sync.applied
            .iter()
            .any(|c| c.action == "deleted" && c.path.contains(&landing))
    );
    let sync = push(&bob_db, dir, true, false).unwrap();
    assert!(sync.pending.is_empty());
    assert!(template(&bob, &landing).await.is_none());
    assert_eq!(
        template(&bob, "homepage").await.unwrap().description,
        "Without cards"
    );
    assert!(
        !bootstrap(&bob)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );

    // A new developer's seeded starter items follow the repository instead of returning.
    let carol = setup().await;
    let carol_db = pool(&carol);
    pull(&carol_db, dir, false).unwrap();
    assert!(!dir.join("component-types/cards.yaml").exists());
    push(&carol_db, dir, false, false).unwrap();
    assert!(
        !bootstrap(&carol)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );
    assert!(status(&carol_db, dir).unwrap().is_empty());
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

async fn status_as(app: &Router, cookie: &str) -> StatusCode {
    call(
        app,
        "GET",
        "/api/admin/bootstrap",
        Some(cookie),
        None::<&Value>,
    )
    .await
    .status()
}

#[tokio::test]
async fn local_accounts_sign_in_change_passwords_and_end_sessions() {
    let app = setup().await;
    let org = members(&app).await;
    for (username, password) in [("admin", "wrong-password"), ("nobody", PASSWORD)] {
        assert_eq!(
            login(&app.app, username, password).await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    // Members without a password cannot sign in until an administrator sets one.
    assert_eq!(
        login(&app.app, "editor", "editor-password").await,
        Err(StatusCode::UNAUTHORIZED)
    );
    let set = |id: &str, password: &str| {
        let uri = format!("/api/admin/members/{id}/password");
        let body = json!({ "password": password });
        let app = &app;
        async move { send(app, "PUT", &uri, Some(&body)).await }
    };
    assert_eq!(set("editor", "short").await, StatusCode::BAD_REQUEST);
    assert_eq!(
        set("missing", "editor-password").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        set("editor", "editor-password").await,
        StatusCode::NO_CONTENT
    );
    let editor = login(&app.app, "editor", "editor-password").await.unwrap();
    let access: Value = read(
        call(
            &app.app,
            "GET",
            "/api/admin/bootstrap",
            Some(&editor),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(access["access"]["id"], "editor");
    assert_eq!(access["access"]["role"], "editor");
    // Non-admins are refused before the password is validated or hashed.
    for password in ["taken-over", "short"] {
        assert_eq!(
            call(
                &app.app,
                "PUT",
                "/api/admin/members/admin/password",
                Some(&editor),
                Some(&json!({ "password": password })),
            )
            .await
            .status(),
            StatusCode::FORBIDDEN
        );
    }

    // Changing your own password needs the current one and ends other sessions.
    let other_editor = login(&app.app, "editor", "editor-password").await.unwrap();
    let change = |current: &str| {
        let body = json!({"current_password": current, "password": "editor-password-2"});
        let app = &app.app;
        let editor = editor.clone();
        async move {
            call(
                app,
                "POST",
                "/api/account/password",
                Some(&editor),
                Some(&body),
            )
            .await
        }
    };
    assert_eq!(
        change("wrong-password").await.status(),
        StatusCode::FORBIDDEN
    );
    let changed = change("editor-password").await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
    let editor = session_cookie(&changed);
    assert_eq!(
        status_as(&app.app, &other_editor).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::OK);
    assert!(login(&app.app, "editor", "editor-password").await.is_err());

    // An administrator reset ends the member's sessions.
    assert_eq!(
        set("editor", "editor-password-3").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    let editor = login(&app.app, "editor", "editor-password-3")
        .await
        .unwrap();

    // Expired sessions are rejected.
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    pool.get_conn()
        .unwrap()
        .exec_drop(
            "UPDATE sessions SET expires_at=0 WHERE account_id=?",
            ("editor",),
        )
        .unwrap();
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    let editor = login(&app.app, "editor", "editor-password-3")
        .await
        .unwrap();

    // Removing a member deletes their password and sessions.
    let mut without_editor = org.clone();
    without_editor["members"] = json!(
        org["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["id"] != "editor")
            .collect::<Vec<_>>()
    );
    assert_eq!(
        send(
            &app,
            "PUT",
            "/api/admin/organization",
            Some(&without_editor)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        login(&app.app, "editor", "editor-password-3").await,
        Err(StatusCode::UNAUTHORIZED)
    );

    let logout = call(
        &app.app,
        "POST",
        "/api/logout",
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        status_as(&app.app, &app.cookie).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn failed_sign_ins_are_throttled_per_account() {
    let app = setup().await;
    for _ in 0..5 {
        assert_eq!(
            login(&app.app, "admin", "wrong-password").await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    assert_eq!(
        login(&app.app, "admin", PASSWORD).await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    // Other names are unaffected, and one without an account has the same limit.
    for _ in 0..5 {
        assert_eq!(
            login(&app.app, "nobody", "wrong-password").await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    assert_eq!(
        login(&app.app, "nobody", "wrong-password").await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    assert_eq!(status_as(&app.app, &app.cookie).await, StatusCode::OK);
}

/// Failures sent by anyone else cannot lock out a browser that signed in before.
#[tokio::test]
async fn failed_sign_ins_from_elsewhere_do_not_lock_out_known_browsers() {
    let app = setup().await;
    let sign_in = |password: &str, cookie: Option<&str>| {
        let mut request = Request::post("/api/login")
            .header(header::HOST, "example.test")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let body = json!({"username":"admin","password":password}).to_string();
        app.app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
    };
    let response = sign_in(PASSWORD, None).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let device = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
        .find(|c| c.starts_with("baddie_device="))
        .expect("sign-in marks the browser");
    for _ in 0..5 {
        let response = sign_in("wrong-password", None).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    // Unknown browsers are locked out, as before.
    let response = sign_in(PASSWORD, None).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // The known browser still signs in, and a forged device cookie does not.
    let response = sign_in(PASSWORD, Some(&device)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (nonce, _) = device.split_once('.').unwrap();
    let forged = format!("{nonce}.{}", "A".repeat(43));
    let response = sign_in(PASSWORD, Some(&forged)).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // The known browser still has its own limit.
    for _ in 0..5 {
        let response = sign_in("wrong-password", Some(&device)).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = sign_in(PASSWORD, Some(&device)).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn concurrent_failed_sign_ins_cannot_exceed_the_limit() {
    let app = setup().await;
    let attempts: Vec<_> = (0..40)
        .map(|_| {
            let app = app.app.clone();
            tokio::spawn(async move { login(&app, "admin", "wrong-password").await })
        })
        .collect();
    let mut results = Vec::new();
    for attempt in attempts {
        results.push(attempt.await.unwrap());
    }
    let count = |status| results.iter().filter(|r| **r == Err(status)).count();
    assert_eq!(count(StatusCode::UNAUTHORIZED), 5);
    assert_eq!(count(StatusCode::TOO_MANY_REQUESTS), 35);
    assert_eq!(
        login(&app.app, "admin", PASSWORD).await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
}

#[tokio::test]
async fn startup_needs_an_administrator_and_reset_admin_recovers_access() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    for password in [None, Some(String::new())] {
        assert!(AppState::open(&db.url, password, false, memory()).is_err());
    }
    assert!(baddiecore::reset_admin(&db.url, "alice", "short").is_err());
    baddiecore::reset_admin(&db.url, "alice", "alice-password").unwrap();
    let app = router(
        AppState::open(&db.url, None, false, memory()).unwrap(),
        dir.path(),
    );
    let alice = login(&app, "alice", "alice-password").await.unwrap();
    let org: Value = read(
        call(
            &app,
            "GET",
            "/api/admin/organization",
            Some(&alice),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(org["members"][0]["id"], "alice");
    assert_eq!(org["members"][0]["role"], "admin");

    // Recovery promotes an existing member and ends their sessions.
    let mut demoted = org.clone();
    demoted["members"] = json!([
        org["members"][0],
        {"id":"bob","name":"Bob","role":"editor","paths":[],"groups":[]}
    ]);
    let response = call(
        &app,
        "PUT",
        "/api/admin/organization",
        Some(&alice),
        Some(&demoted),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    baddiecore::reset_admin(&db.url, "bob", "bob-password").unwrap();
    baddiecore::reset_admin(&db.url, "alice", "alice-password-2").unwrap();
    assert_eq!(status_as(&app, &alice).await, StatusCode::UNAUTHORIZED);
    let bob = login(&app, "bob", "bob-password").await.unwrap();
    let access: Value = read(
        call(
            &app,
            "GET",
            "/api/admin/bootstrap",
            Some(&bob),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(access["access"]["role"], "admin");
}

#[tokio::test]
async fn richtext_validates_settings_required_content_and_preserves_published_icons_and_yaml() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let data = bootstrap(&app).await;
    let mut component_type = data
        .component_types
        .into_iter()
        .find(|c| c.id == "hero")
        .unwrap();
    let body = component_type
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap();
    body.kind = FieldKind::Richtext;
    body.required = true;
    body.richtext = Some(
        serde_json::from_value(json!({
            "features": ["bold", "link", "ordered_list"],
            "icons": [{"id":"star", "label":"Star", "src":"/assets/star.svg"}]
        }))
        .unwrap(),
    );
    // Existing plain text survives opting in without a data migration.
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&component_type)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut page = data.pages.into_iter().find(|p| p.id == "home").unwrap();
    for invalid in [
        json!({"type":"doc", "content":[{"type":"paragraph"}]}),
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":"Copy", "marks":[{"type":"italic"}]}]}]}),
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"icon", "attrs":{"id":"unknown"}}]}]}),
    ] {
        page.components[0]
            .fields
            .insert("body".into(), invalid.to_string().into());
        assert_eq!(
            call(
                &app.app,
                "PUT",
                "/api/admin/pages/home",
                Some(&app.cookie),
                Some(&page)
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let document = json!({"type":"doc", "content":[{"type":"orderedList", "attrs":{"start":4,"type":null}, "content":[{"type":"listItem", "content":[{"type":"paragraph", "content":[
        {"type":"text", "text":"Read more", "marks":[{"type":"bold"},{"type":"link", "attrs":{"href":"/about","target":"_blank","rel":"noopener noreferrer nofollow","class":null,"title":null}}]},
        {"type":"icon", "attrs":{"id":"star"}}
    ]}]}]}]}).to_string();
    page.components[0]
        .fields
        .insert("body".into(), document.clone().into());
    let saved: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;
    assert_eq!(saved.components[0].fields["body"], document);
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision":saved.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut disabled = component_type.clone();
    disabled
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .features
        .clear();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&disabled)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let mut missing_icon = component_type.clone();
    missing_icon
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .icons
        .clear();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&missing_icon)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    component_type
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .icons[0]
        .src = "/assets/new-star.svg".into();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&component_type)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let live: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(live.page.components[0].fields["body"], document);
    assert_eq!(
        live.component_types
            .iter()
            .find(|c| c.id == "hero")
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "body")
            .unwrap()
            .richtext
            .as_ref()
            .unwrap()
            .icons[0]
            .src,
        "/assets/star.svg"
    );
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    push(&pool, dir.path(), false, false).unwrap();
    // Definitions travel through Git; editorial documents travel in packages.
    let target = setup().await;
    let target_pool = Pool::new(Opts::from_url(&target.db.url).unwrap()).unwrap();
    push(&target_pool, dir.path(), false, false).unwrap();
    let after = bootstrap(&target).await;
    assert_eq!(
        after
            .component_types
            .into_iter()
            .find(|c| c.id == "hero")
            .unwrap(),
        component_type
    );
    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        export_package(&app, "/").await,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = bootstrap(&target).await;
    assert_eq!(
        after
            .pages
            .into_iter()
            .find(|p| p.id == "home")
            .unwrap()
            .components[0]
            .fields["body"],
        document
    );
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

#[tokio::test]
async fn scheduled_publication_releases_the_scheduled_version_and_keeps_later_drafts() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let mut home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let url = "/api/admin/pages/home/schedule";
    let schedule = |revision: i64, publish_at: i64| {
        let body = json!({"revision": revision, "publish_at": publish_at});
        let app = &app;
        async move {
            call(&app.app, "PUT", url, Some(&app.cookie), Some(&body))
                .await
                .status()
        }
    };
    assert_eq!(schedule(1, unix_now() - 1).await, StatusCode::BAD_REQUEST);
    assert_eq!(schedule(2, unix_now() + 60).await, StatusCode::CONFLICT);
    // Publishing immediately replaces a pending schedule.
    assert_eq!(schedule(1, unix_now() + 60).await, StatusCode::OK);
    let published = call(
        &app.app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(&app.cookie),
        Some(&json!({"revision": 1})),
    )
    .await;
    assert_eq!(published.status(), StatusCode::OK);
    assert!(bootstrap(&app).await.schedules.is_empty());

    home.title = "Scheduled title".into();
    home = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&home),
        )
        .await,
    )
    .await;
    let publish_at = unix_now() + 2;
    assert_eq!(schedule(home.revision, publish_at).await, StatusCode::OK);
    // Edits after scheduling stay in the draft and do not go live.
    home.title = "Later draft".into();
    let _: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&home),
        )
        .await,
    )
    .await;
    let pending = bootstrap(&app).await.schedules;
    assert_eq!(pending.len(), 1);
    assert_eq!(
        (pending[0].revision, pending[0].publish_at),
        (2, publish_at)
    );
    assert_eq!(state.publish_due().await, Ok(0));
    let live = || async {
        read::<Content>(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await)
            .await
            .page
    };
    assert_eq!(live().await.title, "Home");

    wait_until(publish_at).await;
    assert_eq!(state.publish_due().await, Ok(1));
    let live = live().await;
    assert_eq!((live.title.as_str(), live.revision), ("Scheduled title", 2));
    let data = bootstrap(&app).await;
    assert!(data.schedules.is_empty());
    let draft = data.pages.iter().find(|p| p.id == "home").unwrap();
    assert_eq!(
        (
            draft.title.as_str(),
            draft.revision,
            draft.published_revision
        ),
        ("Later draft", 3, Some(2))
    );
}

#[tokio::test]
async fn scheduled_publication_records_failures_and_review_approval_schedules() {
    let app = setup().await;
    members(&app).await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/a").await;
    let publish_at = unix_now() + 2;
    let submitted: Value = read(
        call(
            &scoped,
            "POST",
            &format!("/api/admin/pages/{}/submit", page.id),
            Some("editor"),
            Some(&json!({"revision": page.revision, "publish_at": publish_at})),
        )
        .await,
    )
    .await;
    assert_eq!(submitted["publish_at"], publish_at);
    let approved = call(
        &scoped,
        "POST",
        &format!("/api/admin/reviews/{}", page.id),
        Some("reviewer"),
        Some(&json!({"revision": page.revision, "submission_id": submitted["submission_id"], "approve": true, "feedback": ""})),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let pending = bootstrap(&app).await.schedules;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].scheduled_by, "reviewer");
    // Editors cannot cancel; reviewers can.
    let cancel = format!("/api/admin/pages/{}/schedule", page.id);
    assert_eq!(
        call(&scoped, "DELETE", &cancel, Some("editor"), None::<&Value>)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );

    // Move the draft away. It keeps the scheduled path until an editor gives that up, and
    // then another page can publish there.
    page.slug = path("/news/b");
    let mut moved = save(&app, json!(page)).await;
    assert_eq!(moved.aliases, vec![path("/news/a")]);
    moved.aliases.clear();
    save(&app, json!(moved)).await;
    let other = create_test_page(&app, "/news/a").await;
    let response = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", other.id),
        Some(&app.cookie),
        Some(&json!({"revision": other.revision})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    wait_until(publish_at).await;
    assert_eq!(state.publish_due().await, Ok(0));
    let failed = bootstrap(&app).await.schedules;
    assert_eq!(
        failed[0].error.as_deref(),
        Some("a published path already exists")
    );
    let live: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/a",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(live.page.id, other.id);
    // Failed schedules are not retried; reviewers dismiss them.
    assert_eq!(state.publish_due().await, Ok(0));
    assert_eq!(
        call(&scoped, "DELETE", &cancel, Some("reviewer"), None::<&Value>)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(bootstrap(&app).await.schedules.is_empty());
}

#[tokio::test]
async fn scheduled_publication_cannot_take_an_alias_another_draft_has_claimed() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let mut page = create_test_page(&app, "/a").await;
    let url = format!("/api/admin/pages/{}", page.id);
    page.aliases = vec![path("/offer")];
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    let publish_at = unix_now() + 2;
    let response = call(
        &app.app,
        "PUT",
        &format!("{url}/schedule"),
        Some(&app.cookie),
        Some(&json!({"revision": page.revision, "publish_at": publish_at})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    // The draft releases the alias and another unpublished page claims it.
    page.aliases.clear();
    read::<Page>(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    let other = create_test_page(&app, "/offer").await;
    wait_until(publish_at).await;
    assert_eq!(state.publish_due().await, Ok(0));
    assert_eq!(
        bootstrap(&app).await.schedules[0].error.as_deref(),
        Some("another page's draft now uses this path")
    );
    assert_ne!(
        call(&app.app, "GET", "/offer", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    let response = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", other.id),
        Some(&app.cookie),
        Some(&json!({"revision": other.revision})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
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

#[tokio::test]
async fn an_upload_that_mysql_kept_keeps_its_file_when_the_answer_is_lost() {
    use std::sync::atomic::Ordering::SeqCst;
    let app = setup().await;
    let mysql = LossyMySql::new(&app.db);
    let cms = router(
        AppState::open(&mysql.url, None, false, app.media.clone()).unwrap(),
        app._dir.path(),
    );
    mysql.lose_commits.store(true, SeqCst);
    let response = upload(&cms, &app.cookie, "kept.png", PNG.to_vec()).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    mysql.lose_commits.store(false, SeqCst);
    // The library lists the file, so its bytes must still be there.
    let media = bootstrap(&app).await.media;
    assert_eq!(media.len(), 1);
    let uri = format!("/media/{}", media[0].media.id.as_str());
    let served = call(&cms, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(served.status(), StatusCode::OK);
}

/// The bucket accepts connections and never answers. Paused time skips the waits.
#[tokio::test]
async fn a_silent_bucket_fails_uploads_and_downloads_within_a_minute() {
    let app = setup().await;
    // `open_store` does this for a real bucket.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bucket = object_store::aws::AmazonS3Builder::new()
        .with_bucket_name("media")
        .with_region("x")
        .with_access_key_id("x")
        .with_secret_access_key("x")
        .with_endpoint(format!("http://{}", silent.local_addr().unwrap()))
        .with_allow_http(true);
    let cms = router(
        AppState::open(
            &app.db.url,
            None,
            false,
            std::sync::Arc::new(bucket.build().unwrap()),
        )
        .unwrap(),
        app._dir.path(),
    );
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let uploaded = upload(&cms, &app.cookie, "logo.png", PNG.to_vec()).await;
    assert_eq!(uploaded.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(started.elapsed().as_secs() <= 61, "{:?}", started.elapsed());
    let started = tokio::time::Instant::now();
    let uri = format!("/media/{}", uuid::Uuid::new_v4());
    let served = call(&cms, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(served.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(started.elapsed().as_secs() <= 61, "{:?}", started.elapsed());
    assert!(bootstrap(&app).await.media.is_empty());
}

/// Downloads stream from the store in chunks; the whole file must still arrive intact.
#[tokio::test]
async fn media_downloads_stream_every_byte_from_a_folder_store() {
    let db = TestDatabase::new();
    let folder = tempfile::tempdir().unwrap();
    let store = baddiecore::media::open_store(Some(&format!("file://{}", folder.path().display())))
        .unwrap();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, store).unwrap(),
        folder.path(),
    );
    let login = json!({"username":"admin","password":PASSWORD});
    let response = call(&app, "POST", "/api/login", None, Some(&login)).await;
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    // Varied bytes, so a dropped, repeated or reordered chunk changes the result.
    let mut image = PNG.to_vec();
    image.extend((0..3 * 1024 * 1024 + 7).map(|i: u32| (i % 251) as u8));
    let response = upload(&app, &cookie, "big.png", image.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let media: baddiecore::media::Media = read(response).await;
    let uri = format!("/media/{}", media.id.as_str());
    let response = call(&app, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        image.len().to_string()
    );
    assert!(body_bytes(response).await == image);
}

#[tokio::test]
async fn media_uploads_are_sniffed_bounded_and_served_immutably() {
    let app = setup().await;
    let response = upload(&app.app, &app.cookie, "logo.png", PNG.to_vec()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let media: baddiecore::media::Media = read(response).await;
    assert_eq!(
        (
            media.filename.as_str(),
            media.content_type.as_str(),
            media.size,
            media.uploaded_by.as_str()
        ),
        ("logo.png", "image/png", PNG.len() as i64, "admin")
    );
    let uri = format!("/media/{}", media.id.as_str());
    for method in ["GET", "HEAD"] {
        let response = call(&app.app, method, &uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let expected: &[u8] = if method == "GET" { PNG } else { b"" };
        assert_eq!(body_bytes(response).await, expected);
    }
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/media/00000000-0000-4000-8000-000000000000",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    // The file's bytes decide its type, not its name or the request's Content-Type.
    let response = upload(
        &app.app,
        &app.cookie,
        "x.png",
        b"<html><script>alert(1)</script>".to_vec(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        upload(&app.app, &app.cookie, "%20", PNG.to_vec())
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Uploads escape the global 1 MiB request limit but stop at 10 MiB.
    let mut large = PNG.to_vec();
    large.resize(2 * 1024 * 1024, 0);
    let response = upload(&app.app, &app.cookie, "large.png", large).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let large: baddiecore::media::Media = read(response).await;
    assert_eq!(large.size, 2 * 1024 * 1024);
    let response = call(
        &app.app,
        "GET",
        &format!("/media/{}", large.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "2097152");
    let served = body_bytes(response).await;
    assert_eq!((served.len(), &served[..PNG.len()]), (2 * 1024 * 1024, PNG));
    let mut huge = PNG.to_vec();
    huge.resize(10 * 1024 * 1024 + 1, 0);
    assert_eq!(
        upload(&app.app, &app.cookie, "huge.png", huge)
            .await
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let listed = bootstrap(&app).await.media;
    assert_eq!(listed.len(), 2);
    assert!(
        listed.iter().any(|m| m.media.id == large.id)
            && listed.iter().any(|m| m.media.id == media.id)
    );

    let page = json!({"title":"Media","slug":"/media","template_id":"homepage"});
    assert_eq!(
        send(&app, "POST", "/api/admin/pages", Some(&page)).await,
        StatusCode::BAD_REQUEST
    );
}

const PDF: &[u8] = b"%PDF-1.7\n%%EOF";

/// 1000 by 500 as shown: red on the left, blue on the right, green in the bottom right corner.
/// The camera held it turned, and its colors are in Display P3.
const TURNED_PHOTO: &[u8] = include_bytes!("images/turned.jpg");

fn contains(file: &[u8], text: &[u8]) -> bool {
    file.windows(text.len()).any(|part| part == text)
}

/// The width, height and RGBA pixels of a WebP file.
fn webp_pixels(file: &[u8]) -> (usize, usize, Vec<u8>) {
    let (mut width, mut height) = (0, 0);
    // SAFETY: libwebp reads `file.len()` bytes and gives width * height * 4 bytes, or null.
    unsafe {
        let pixels =
            libwebp_sys::WebPDecodeRGBA(file.as_ptr(), file.len(), &mut width, &mut height);
        assert!(!pixels.is_null());
        let (width, height) = (width as usize, height as usize);
        let copy = std::slice::from_raw_parts(pixels, width * height * 4).to_vec();
        libwebp_sys::WebPFree(pixels.cast());
        (width, height, copy)
    }
}

#[tokio::test]
async fn an_image_has_smaller_webp_copies_until_it_is_deleted() {
    let app = setup().await;
    let photo = upload(&app.app, &app.cookie, "photo.jpg", TURNED_PHOTO.to_vec()).await;
    let photo: baddiecore::media::Media = read(photo).await;
    assert_eq!((photo.width, photo.height), (Some(1000), Some(500)));
    assert_eq!(
        (photo.filename.as_str(), photo.content_type.as_str()),
        ("photo.webp", "image/webp")
    );
    let uri = format!("/media/{}", photo.id.as_str());
    let get = |uri: String| {
        let app = app.app.clone();
        async move { call(&app, "GET", &uri, None, None::<&Value>).await }
    };

    // Two visitors at once, and one who gets what was stored for them.
    let (first, second) = tokio::join!(get(format!("{uri}?w=640")), get(format!("{uri}?w=640")));
    let mut copies = Vec::new();
    for response in [first, second, get(format!("{uri}?w=640")).await] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/webp");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        copies.push(body_bytes(response).await);
    }
    assert!(copies[0] == copies[1] && copies[0] == copies[2]);
    assert!(contains(&copies[0], b"ICCP"));
    let (width, height, pixels) = webp_pixels(&copies[0]);
    assert_eq!((width, height), (640, 320));
    let strongest = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        (0..3).max_by_key(|color| pixels[at + color]).unwrap()
    };
    assert_eq!([strongest(20, 20), strongest(20, 300)], [0, 0]);
    assert_eq!([strongest(620, 20), strongest(620, 300)], [2, 1]);

    // A copy is never larger than its image.
    let (width, height, _) = webp_pixels(&body_bytes(get(format!("{uri}?w=2400")).await).await);
    assert_eq!((width, height), (1000, 500));
    // The library keeps the photo as WebP too, with its colors and without what the camera wrote.
    let kept = body_bytes(get(uri.clone()).await).await;
    let (width, height, _) = webp_pixels(&kept);
    assert_eq!(
        (width, height, kept.len()),
        (1000, 500, photo.size as usize)
    );
    assert!(contains(&kept, b"ICCP") && !contains(&kept, b"EXIF"));
    let other = get(format!("{uri}?w=641")).await;
    assert_eq!(other.status(), StatusCode::BAD_REQUEST);

    let gone = format!("/api/admin{uri}");
    assert_eq!(
        send(&app, "DELETE", &gone, None).await,
        StatusCode::NO_CONTENT
    );
    for uri in [uri.clone(), format!("{uri}?w=640"), format!("{uri}?w=1600")] {
        assert_eq!(get(uri).await.status(), StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn an_image_that_cannot_be_converted_is_kept_without_metadata() {
    let app = setup().await;
    let serve = |name: &'static str, bytes: Vec<u8>| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let image: baddiecore::media::Media =
                read(upload(&app, &cookie, name, bytes).await).await;
            let uri = format!("/media/{}", image.id.as_str());
            let kept = body_bytes(call(&app, "GET", &uri, None, None::<&Value>).await).await;
            assert_eq!(kept.len(), image.size as usize, "{name}");
            // Asked twice, because the first answer is remembered.
            for _ in 0..2 {
                let uri = format!("{uri}?w=640");
                let copy = call(&app, "GET", &uri, None, None::<&Value>).await;
                assert_eq!(copy.status(), StatusCode::OK, "{name}");
                assert!(body_bytes(copy).await == kept, "{name}");
            }
            (image, kept)
        }
    };
    for (name, bytes) in [("broken.png", PNG), ("moving.gif", b"GIF89a\x02\0\x02\0")] {
        assert!(serve(name, bytes.to_vec()).await.1 == bytes, "{name}");
    }

    // Cut off after its size, so it can be measured but not read. It must still be shown turned.
    let mut cut = b"\xff\xd8\xff\xe1\0\x08secret\xff\xfe\0\x08secret".to_vec();
    cut.extend(&TURNED_PHOTO[2..TURNED_PHOTO.len() - 2000]);
    let (image, kept) = serve("cut.jpg", cut).await;
    assert_eq!(
        (image.filename.as_str(), image.width, image.height),
        ("cut.jpg", Some(1000), Some(500))
    );
    assert!(contains(&kept, b"ICC_PROFILE") && !contains(&kept, b"secret"));
    assert!(kept.ends_with(&TURNED_PHOTO[TURNED_PHOTO.len() - 3000..TURNED_PHOTO.len() - 2000]));

    // The animation chunk makes it one that is not converted.
    let mut moving = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [
        (b"IHDR", &b"\0\0\0\x01\0\0\0\x01\x08\0\0\0\0"[..]),
        (b"acTL", b"\0\0\0\x01\0\0\0\0"),
        (b"tEXt", b"secret"),
        (b"IEND", b""),
    ] {
        moving.extend((data.len() as u32).to_be_bytes());
        moving.extend(name);
        moving.extend(data);
        moving.extend([0; 4]);
    }
    moving.extend(b"secret after the end");
    let (_, kept) = serve("moving.png", moving).await;
    assert!(contains(&kept, b"acTL") && kept.ends_with(b"IEND\0\0\0\0"));
    assert!(!contains(&kept, b"secret"));
}

#[tokio::test]
async fn an_uploaded_webp_keeps_its_picture_and_loses_its_metadata() {
    let app = setup().await;
    let first: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.jpg", TURNED_PHOTO.to_vec()).await).await;
    let uri = |id: &str| format!("/media/{id}");
    let response = call(
        &app.app,
        "GET",
        &uri(first.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    let plain = body_bytes(response).await;
    let mut described = plain.clone();
    // VP8X says that there is EXIF, and the chunk has an odd length and so a byte of padding.
    described[20] |= 0x08;
    described.extend(b"EXIF\x07\0\0\0secret!\0");
    let length = described.len() as u32 - 8;
    described[4..8].copy_from_slice(&length.to_le_bytes());
    let second: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "b.webp", described).await).await;
    let response = call(
        &app.app,
        "GET",
        &uri(second.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    assert!(body_bytes(response).await == plain);
}

#[tokio::test]
async fn images_from_before_the_cms_measured_them_get_their_size() {
    let app = setup().await;
    upload(&app.app, &app.cookie, "photo.jpg", TURNED_PHOTO.to_vec()).await;
    upload(&app.app, &app.cookie, "broken.png", PNG.to_vec()).await;
    upload(&app.app, &app.cookie, "a.pdf", PDF.to_vec()).await;
    // The CMS did not convert uploads then either.
    let photo = bootstrap(&app).await.media;
    let photo = photo
        .iter()
        .find(|item| item.media.width.is_some())
        .unwrap();
    let photo = photo.media.id.as_str().to_owned();
    app.media
        .put(&photo.as_str().into(), TURNED_PHOTO.to_vec().into())
        .await
        .unwrap();
    let size = "UPDATE media SET data=JSON_REMOVE(data,'$.width','$.height')";
    let mut db = Pool::new(app.db.url.as_str()).unwrap().get_conn().unwrap();
    db.query_drop(size).unwrap();
    let state = AppState::open(&app.db.url, None, false, app.media.clone()).unwrap();
    state.measure_images().await;
    let library = bootstrap(&app).await.media;
    let mut sizes: Vec<_> = library
        .iter()
        .map(|item| {
            (
                item.media.filename.as_str(),
                item.media.width,
                item.media.height,
            )
        })
        .collect();
    sizes.sort_unstable();
    assert_eq!(
        sizes,
        [
            ("a.pdf", None, None),
            ("broken.png", None, None),
            ("photo.webp", Some(1000), Some(500))
        ]
    );
    let uri = format!("/media/{photo}?w=640");
    let copy = call(&app.app, "GET", &uri, None, None::<&Value>).await;
    let (width, height, _) = webp_pixels(&body_bytes(copy).await);
    assert_eq!((width, height), (640, 320));
}

#[tokio::test]
async fn only_media_fields_take_a_display_size() {
    let app = setup().await;
    let define = |kind: &str, size: Value| {
        json!({"id":"","name":"Banner","description":"","renderer":"external","fields":[
            {"name":"field","label":"Field","kind":kind,"required":false,"display_size":size}]})
    };
    for (kind, size, expected) in [
        ("media", json!({"width":800}), StatusCode::CREATED),
        (
            "media",
            json!({"width":800,"height":450}),
            StatusCode::CREATED,
        ),
        ("text", json!({"width":800}), StatusCode::BAD_REQUEST),
        ("media", json!({"width":0}), StatusCode::BAD_REQUEST),
        (
            "media",
            json!({"width":800,"height":10001}),
            StatusCode::BAD_REQUEST,
        ),
        ("media", json!({"height":450}), StatusCode::BAD_REQUEST),
    ] {
        let body = define(kind, size.clone());
        let status = send(&app, "POST", "/api/admin/component-types", Some(&body)).await;
        assert_eq!(status, expected, "{kind} {size}");
    }
}

#[tokio::test]
async fn pdfs_download_under_their_filename_and_never_open_on_the_cms_origin() {
    let app = setup().await;
    // The bytes make it a PDF, and its name follows, so visitors save a file that opens.
    let response = upload(&app.app, &app.cookie, "Pris%20liste", PDF.to_vec()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let pdf: baddiecore::media::Media = read(response).await;
    assert_eq!(
        (pdf.filename.as_str(), pdf.content_type.as_str()),
        ("Pris liste.pdf", "application/pdf")
    );
    let bare = format!("/media/{}", pdf.id.as_str());
    assert_eq!(pdf.path(), format!("{bare}/Pris%20liste.pdf"));
    for uri in [&bare, &pdf.path()] {
        let response = call(&app.app, "GET", uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(body_bytes(response).await, PDF);
    }
    let image: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let image_uri = format!("/media/{}", image.id.as_str());
    assert_eq!(image.path(), image_uri);
    let response = call(&app.app, "GET", &image_uri, None, None::<&Value>).await;
    assert!(!response.headers().contains_key(header::CONTENT_DISPOSITION));
    // A link cannot make a PDF save as another type, nor give an image a PDF's name.
    for uri in [format!("{bare}/setup.exe"), format!("{image_uri}/a.pdf")] {
        assert_eq!(
            call(&app.app, "GET", &uri, None, None::<&Value>)
                .await
                .status(),
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn pdfs_fit_file_fields_and_links_and_stay_while_anything_points_to_them() {
    let app = setup().await;
    let pdf: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "report.pdf", PDF.to_vec()).await).await;
    let image: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let data = bootstrap(&app).await;
    let mut template = serde_json::to_value(&data.templates[0]).unwrap();
    template["fields"] =
        json!([{"name":"report", "label":"Report", "kind":"file", "required":false}]);
    let uri = format!("/api/admin/templates/{}", data.templates[0].id);
    assert_eq!(
        send(&app, "PUT", &uri, Some(&template)).await,
        StatusCode::OK
    );
    let home = data.pages.into_iter().find(|p| p.id == "home").unwrap();
    let mut home = serde_json::to_value(home).unwrap();
    let link = |href: &str| {
        json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Read it","marks":[{"type":"link","attrs":{"href":href}}]}]}]})
        .to_string()
    };
    let save = async |page: &Value| {
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(page),
        )
        .await
    };

    // Each place takes only its own kind of file, and links only what exists.
    let gone = "/media/00000000-0000-4000-8000-000000000000/gone.pdf";
    for (at, value, error) in [
        (
            "/fields/report",
            image.id.as_str().to_owned(),
            "field report must reference an uploaded PDF",
        ),
        (
            "/components/0/fields/image",
            pdf.id.as_str().to_owned(),
            "field image must reference an uploaded image",
        ),
        (
            "/seo/image",
            pdf.id.as_str().to_owned(),
            "social image must reference an uploaded image",
        ),
        (
            "/components/0/fields/body",
            link(gone),
            "field body links to a file that is not in the media library",
        ),
        (
            "/components/0/fields/button_url",
            gone.to_owned(),
            "field button_url links to a file that is not in the media library",
        ),
    ] {
        let mut bad = home.clone();
        let (parent, key) = at.rsplit_once('/').unwrap();
        bad.pointer_mut(parent).unwrap()[key] = value.into();
        let response = save(&bad).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{at}");
        assert_eq!(read::<Value>(response).await["error"], error);
    }

    // Any one of them keeps the PDF and lists it with the page.
    let uri = format!("/api/admin/media/{}", pdf.id.as_str());
    for (at, value) in [
        ("/fields/report", pdf.id.as_str().to_owned()),
        (
            "/components/0/fields/body",
            link(&format!("{}#page=2", pdf.path())),
        ),
        (
            "/components/0/fields/button_url",
            format!("/media/{}", pdf.id.as_str()),
        ),
    ] {
        let (parent, key) = at.rsplit_once('/').unwrap();
        let before = home.pointer(at).cloned().unwrap_or_else(|| "".into());
        home.pointer_mut(parent).unwrap()[key] = value.into();
        home = read(save(&home).await).await;
        let publish = json!({"revision": home["revision"]});
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages/home/publish",
                Some(&publish)
            )
            .await,
            StatusCode::OK,
            "{at}"
        );
        let content: Content =
            read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
        assert_eq!(content.media, vec![pdf.clone()], "{at}");
        // The live page still links to it after the draft stops.
        home.pointer_mut(parent).unwrap()[key] = before;
        home = read(save(&home).await).await;
        assert_eq!(
            send(&app, "DELETE", &uri, None).await,
            StatusCode::CONFLICT,
            "{at}"
        );
    }
    let publish = json!({"revision": home["revision"]});
    send(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(&publish),
    )
    .await;

    // A link in a draft counts however its JSON spells the address.
    let (first, rest) = pdf.id.as_str().split_at(1);
    let escaped = format!("\\u{:04x}{rest}", first.as_bytes()[0]);
    let before = home["components"][0]["fields"]["body"].clone();
    home["components"][0]["fields"]["body"] =
        link(&pdf.path()).replace(pdf.id.as_str(), &escaped).into();
    home = read(save(&home).await).await;
    assert_eq!(send(&app, "DELETE", &uri, None).await, StatusCode::CONFLICT);
    home["components"][0]["fields"]["body"] = before;
    save(&home).await;
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
}

/// Every version of a page or item keeps its files, each under the path or name it had. Text
/// that MySQL holds decides, whichever server wrote it.
#[tokio::test]
async fn a_file_stays_while_any_version_of_a_page_or_item_uses_it() {
    let app = setup().await;
    let image = async || -> String {
        let media: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
        media["id"].as_str().unwrap().into()
    };
    let used_by = async |id: &str| -> String {
        let uri = format!("/api/admin/media/{id}");
        let (status, error) = ask(&app, "DELETE", &uri, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT, "{error}");
        let error = error["error"].as_str().unwrap();
        error
            .strip_prefix("media is still used by ")
            .unwrap()
            .into()
    };
    let save = async |url: &str, change: &dyn Fn(&mut Value)| -> Value {
        let mut draft = admin_call(&app, "GET", url, None).await;
        change(&mut draft);
        admin_call(&app, "PUT", url, Some(draft)).await
    };
    let at = |saved: &Value| json!({"revision": saved["revision"]});
    let rejected = |review: &Value, content: &str| {
        json!({"revision": review["content"][content]["revision"], "approve": false,
            "submission_id": review["submission_id"], "feedback": "No"})
    };
    let page = |id: &baddiecore::PageId| format!("/api/admin/pages/{id}");

    let url = page(&create_test_page(&app, "/new").await.id);
    let [live, reviewed, scheduled, draft] =
        [image().await, image().await, image().await, image().await];
    let version = async |path: &str, image: &str| {
        save(&url, &|page| {
            page["slug"] = json!(path);
            page["seo"]["image"] = json!(image);
        })
        .await
    };
    let saved = version("/live", &live).await;
    admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&saved))).await;
    let saved = version("/reviewed", &reviewed).await;
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(at(&saved))).await;
    let decision = format!("/api/admin/reviews/{}", review["id"].as_str().unwrap());
    admin_call(&app, "POST", &decision, Some(rejected(&review, "page"))).await;
    let saved = version("/scheduled", &scheduled).await;
    let schedule = json!({"revision": saved["revision"], "publish_at": unix_now() + 3600});
    admin_call(&app, "PUT", &format!("{url}/schedule"), Some(schedule)).await;
    version("/draft", &draft).await;
    for (image, path) in [
        (&live, "/live"),
        (&reviewed, "/reviewed"),
        (&scheduled, "/scheduled"),
        (&draft, "/draft"),
    ] {
        assert_eq!(used_by(image).await, path);
    }

    let photo = json!({"name":"photo", "label":"Photo", "kind":"media", "required":false});
    let kind = json!({"name":"Teacher", "description":"", "fields":[photo]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let [live, reviewed, draft] = [image().await, image().await, image().await];
    let new = json!({"type_id":"teacher", "name":"Live", "fields":{"photo":live}});
    let mut item = admin_call(&app, "POST", "/api/admin/items", Some(new)).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&item))).await;
    item["name"] = json!("Reviewed");
    item["fields"]["photo"] = json!(reviewed);
    let mut item = admin_call(&app, "PUT", &url, Some(item)).await;
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(at(&item))).await;
    let decision = rejected(&review, "item");
    admin_call(&app, "POST", &format!("{url}/review"), Some(decision)).await;
    item["name"] = json!("Draft");
    item["fields"]["photo"] = json!(draft);
    admin_call(&app, "PUT", &url, Some(item)).await;
    for (image, name) in [(live, "Live"), (reviewed, "Reviewed"), (draft, "Draft")] {
        assert_eq!(used_by(&image).await, format!("item {name}"));
    }

    // Only members see the first page, and only they see the second page's component.
    let link = |ids: &[String]| {
        let links = ids.iter().map(|id| {
            json!({"type":"paragraph", "content":[{"type":"text", "text":"a", "marks":[
                {"type":"link", "attrs":{"href":format!("/media/{id}")}}]}]})
        });
        json!({"type":"doc", "content":links.collect::<Vec<_>>()}).to_string()
    };
    let text = |ids: &[String]| {
        json!([{"id":"a", "type_id":"text", "region":"main",
            "fields":{"title":"Files", "body":link(ids)}}])
    };
    // MySQL cannot index this many files of one page.
    let mut many = Vec::new();
    for _ in 0..150 {
        many.push(image().await);
    }
    for (path, ids, change) in [
        ("/members", &many[..1], json!({"audience":"members"})),
        ("/parts", &many[1..2], json!({"shown_to":"members"})),
        ("/many", &many[2..], json!({})),
    ] {
        let url = page(&create_test_page(&app, path).await.id);
        let saved = save(&url, &|page| {
            page["components"] = text(ids);
            if let Some(audience) = change.get("audience") {
                page["audience"] = audience.clone();
            }
            if let Some(shown_to) = change.get("shown_to") {
                page["components"][0]["shown_to"] = shown_to.clone();
            }
        })
        .await;
        assert_eq!(used_by(ids.last().unwrap()).await, path);
        admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&saved))).await;
        save(&url, &|page| page["components"] = json!([])).await;
        assert_eq!(used_by(ids.last().unwrap()).await, path);
    }

    // A server from before the index saves a draft without telling it.
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let id = create_test_page(&app, "/older").await.id;
    let older = image().await;
    sql.exec_drop(
        "UPDATE pages SET data=JSON_SET(data,'$.seo.image',?,'$.revision',2) WHERE id=?",
        (&older, &id),
    )
    .unwrap();
    assert_eq!(used_by(&older).await, "/older");

    // A stored text becomes a link when its field does.
    let notes = json!({"name":"Note", "description":"", "renderer":"text",
        "fields":[{"name":"link", "label":"Link", "kind":"text", "required":false}]});
    let mut notes = admin_call(&app, "POST", "/api/admin/component-types", Some(notes)).await;
    let mut template =
        admin_call(&app, "GET", "/api/admin/bootstrap", None).await["templates"][0].take();
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(notes["id"].clone());
    let uri = format!("/api/admin/templates/{}", template["id"].as_str().unwrap());
    admin_call(&app, "PUT", &uri, Some(template)).await;
    let linked = image().await;
    let url = page(&create_test_page(&app, "/note").await.id);
    save(&url, &|page| {
        page["components"] = json!([{"id":"a", "type_id":notes["id"], "region":"main",
            "fields":{"link":format!("/media/{linked}")}}]);
    })
    .await;
    notes["fields"][0]["kind"] = json!("url");
    let uri = format!(
        "/api/admin/component-types/{}",
        notes["id"].as_str().unwrap()
    );
    admin_call(&app, "PUT", &uri, Some(notes)).await;
    assert_eq!(used_by(&linked).await, "/note");

    let unused = format!("/api/admin/media/{}", image().await);
    let (status, _) = ask(&app, "DELETE", &unused, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A server from before the index changes a field's type during an upgrade or after a rollback.
/// Its drafts keep their text and revision, but what they use differs.
#[tokio::test]
async fn a_file_stays_after_an_older_server_turns_the_text_that_names_it_into_a_link() {
    let app = setup().await;
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let mut older_server_makes_it = |table: &str, id: &str, kind: &str| {
        sql.exec_drop(
            format!("UPDATE {table} SET data=JSON_SET(data,'$.fields[0].kind',?) WHERE id=?"),
            (kind, id),
        )
        .unwrap();
        assert_eq!(sql.affected_rows(), 1);
    };
    let field = json!([{"name":"link", "label":"Link", "kind":"text", "required":false}]);
    let regions = json!([{"name":"main", "allowed_component_types":["text"], "max_components":3}]);
    let upgrade = async || drop(AppState::open(&app.db.url, None, false, memory()).unwrap());

    for (case, table) in [
        ("overlap", "templates"),
        ("overlap", "item_types"),
        ("rollback", "templates"),
        ("rollback", "item_types"),
        ("and back", "templates"),
        ("and back", "item_types"),
    ] {
        let media: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
        let media = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
        let fields = json!({"link": media.replace("/api/admin", "")});
        let is_page = table == "templates";
        let (types, drafts, type_key) = if is_page {
            ("templates", "pages", "template_id")
        } else {
            ("item-types", "items", "type_id")
        };
        let kind = json!({"name":case, "description":"", "fields":field, "regions":regions});
        let kind = create_id(&app, &format!("/api/admin/{types}"), kind).await;
        let mut draft = json!({"title":case, "name":case, "slug":format!("/{}", kind)});
        draft[type_key] = json!(kind);
        let mut draft =
            admin_call(&app, "POST", &format!("/api/admin/{drafts}"), Some(draft)).await;
        let url = format!("/api/admin/{drafts}/{}", draft["id"].as_str().unwrap());
        draft["fields"] = fields;
        let save = || admin_call(&app, "PUT", &url, Some(draft.clone()));
        if case == "and back" {
            // This server saves the draft while the text is no link, and nobody asks meanwhile.
            older_server_makes_it(table, &kind, "url");
            upgrade().await;
            older_server_makes_it(table, &kind, "text");
            save().await;
        } else {
            save().await;
        }
        older_server_makes_it(table, &kind, "url");
        if case == "rollback" {
            upgrade().await;
        }
        let (status, error) = ask(&app, "DELETE", &media, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT, "{case} {table}");
        let user = if is_page {
            format!("/{kind}")
        } else {
            format!("item {case}")
        };
        assert_eq!(error["error"], format!("media is still used by {user}"));

        // Nothing uses the file once the field is text again.
        older_server_makes_it(table, &kind, "text");
        let (status, error) = ask(&app, "DELETE", &media, Value::Null).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{case} {table}: {error}");
    }
}

#[tokio::test]
async fn media_fields_reference_uploads_and_block_deleting_used_media() {
    let app = setup().await;
    members(&app).await;
    let media: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "hero.png", PNG.to_vec()).await).await;
    let mut page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    for unknown in ["00000000-0000-4000-8000-000000000000", "hero.png"] {
        page.components[0]
            .fields
            .insert("image".into(), unknown.into());
        let response = call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let error: Value = read(response).await;
        assert!(
            error["error"].as_str().unwrap().contains("image"),
            "{error}"
        );
    }
    page.components[0]
        .fields
        .insert("image".into(), media.id.as_str().into());
    page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;

    // A package that references media the target installation lacks is refused.
    let package = export_package(&app, "/").await;
    let other = setup().await;
    let response = raw_call(
        &other.app,
        "POST",
        "/api/admin/package",
        &other.cookie,
        package,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error: Value = read(response).await;
    assert!(
        error["error"].as_str().unwrap().contains("image"),
        "{error}"
    );

    let publish = json!({"revision": page.revision});
    assert_eq!(
        send(
            &app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&publish)
        )
        .await,
        StatusCode::OK
    );
    let content: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(content.media, vec![media.clone()]);

    let uri = format!("/api/admin/media/{}", media.id.as_str());
    let response = call(&app.app, "DELETE", &uri, Some(&app.cookie), None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: Value = read(response).await;
    assert_eq!(error["error"], "media is still used by /");
    // The live snapshot still shows the image after the draft drops it.
    page.components[0].fields.remove("image");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app.app, "DELETE", &uri, Some(&app.cookie), None::<&Value>)
            .await
            .status(),
        StatusCode::CONFLICT
    );

    // Editors may upload and describe media, but only administrators delete it.
    let members = member_app(&app);
    let response = upload(
        &members,
        "editor",
        "editor.png&folder=%20Logos%2FOld%20",
        PNG.to_vec(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let uploaded: baddiecore::media::LibraryItem = read(response).await;
    assert_eq!(uploaded.folder, "Logos/Old");
    let uploaded = uploaded.media;
    assert_eq!(uploaded.uploaded_by, "editor");
    let stored = object_store::path::Path::from(uploaded.id.as_str());
    assert!(app.media.head(&stored).await.is_ok());
    let uri = format!("/api/admin/media/{}", uploaded.id.as_str());
    let moved = call(
        &members,
        "PUT",
        &uri,
        Some("editor"),
        Some(&json!({"folder":" Brand "})),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    let response = call(
        &members,
        "PUT",
        &uri,
        Some("editor"),
        Some(&json!({"alt":"A logo"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        read::<baddiecore::media::Media>(response).await.alt,
        "A logo"
    );
    // The home page is outside the editor's paths, and only its live version still uses this one.
    let live = format!("/api/admin/media/{}", media.id.as_str());
    for edit in [json!({"alt": "Changed"}), json!({"folder": "Changed"})] {
        for (member, expected) in [
            ("editor", StatusCode::FORBIDDEN),
            ("reviewer", StatusCode::OK),
        ] {
            let response = call(&members, "PUT", &live, Some(member), Some(&edit)).await;
            assert_eq!(response.status(), expected, "{member} {edit}");
        }
    }
    // Several files move together, and the ones that the member may not change stay.
    let missing = "00000000-0000-4000-8000-000000000000";
    let together = |folder: &str| json!({"media": [media.id.as_str(), uploaded.id.as_str(), missing], "folder": folder});
    let all = "/api/admin/media/move";
    let response = call(
        &members,
        "POST",
        all,
        Some("editor"),
        Some(&together("A/B")),
    )
    .await;
    assert_eq!(
        read::<Value>(response).await,
        json!({"moved": [uploaded.id.as_str()], "kept": [media.id.as_str()]})
    );
    let folder_of = |library: &[baddiecore::media::LibraryItem],
                     id: &baddiecore::media::MediaId| {
        let item = library.iter().find(|item| &item.media.id == id).unwrap();
        item.folder.clone()
    };
    let library = bootstrap(&app).await.media;
    assert_eq!(folder_of(&library, &uploaded.id), "A/B");
    assert_eq!(folder_of(&library, &media.id), "Changed");
    let response = call(
        &members,
        "POST",
        all,
        Some("reviewer"),
        Some(&together(" Brand ")),
    )
    .await;
    let answer: Value = read(response).await;
    assert_eq!(answer["moved"].as_array().unwrap().len(), 2);
    assert_eq!(answer["kept"], json!([]));
    let long = together(&"x".repeat(81));
    let response = call(&members, "POST", all, Some("admin"), Some(&long)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    // A page within the editor's paths does not stop them.
    let mut own = create_test_page(&app, "/other").await;
    own.seo.image = Some(uploaded.id.clone());
    let uri_own = format!("/api/admin/pages/{}", own.id);
    let own: Page = {
        let response = call(&members, "PUT", &uri_own, Some("editor"), Some(&own)).await;
        assert_eq!(response.status(), StatusCode::OK);
        read(response).await
    };
    let edit = json!({"alt": "A logo"});
    let response = call(&members, "PUT", &uri, Some("editor"), Some(&edit)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut own = own;
    own.seo.image = None;
    assert_eq!(
        send(&app, "PUT", &uri_own, Some(&json!(own))).await,
        StatusCode::OK
    );
    let library = bootstrap(&app).await.media;
    let item = library
        .iter()
        .find(|item| item.media.id == uploaded.id)
        .unwrap();
    assert_eq!(item.folder, "Brand");
    assert_eq!(item.media.alt, "A logo");
    assert_eq!(
        call(&members, "DELETE", &uri, Some("editor"), None::<&Value>)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&members, "DELETE", &uri, Some("admin"), None::<&Value>)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&members, "DELETE", &uri, Some("admin"), None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    // Deleting the row also deletes the bytes from the media store.
    assert!(matches!(
        app.media.head(&stored).await,
        Err(object_store::Error::NotFound { .. })
    ));
    let public = format!("/media/{}", uploaded.id.as_str());
    assert_eq!(
        call(&app.app, "GET", &public, None, None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn alt_text_and_saves_without_a_change_do_not_invalidate_a_pending_review() {
    let app = setup().await;
    let media: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "hero.png", PNG.to_vec()).await).await;
    let mut home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    home.components[0]
        .fields
        .insert("image".into(), media.id.as_str().into());
    let home: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&home),
        )
        .await,
    )
    .await;
    let submitted: Value = read(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/submit",
            Some(&app.cookie),
            Some(&json!({"revision": home.revision})),
        )
        .await,
    )
    .await;
    let unchanged = serde_json::to_value(&home).unwrap();
    let url = "/api/admin/pages/home";
    assert_eq!(
        admin_call(&app, "PUT", url, Some(unchanged.clone())).await,
        unchanged
    );
    let uri = format!("/api/admin/media/{}", media.id.as_str());
    assert_eq!(
        send(
            &app,
            "PUT",
            &uri,
            Some(&json!({"alt": "A new description"}))
        )
        .await,
        StatusCode::OK
    );
    let approved = call(
        &app.app,
        "POST",
        "/api/admin/reviews/home",
        Some(&app.cookie),
        Some(&json!({"revision": home.revision, "submission_id": submitted["submission_id"], "approve": true, "feedback": ""})),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
}

/// A valid site path for building `Page` values in tests.
fn path(value: &str) -> SitePath {
    value.parse().unwrap()
}

#[tokio::test]
async fn unpublishing_a_page_takes_it_and_its_aliases_offline_and_keeps_the_draft() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let url = format!("/api/admin/pages/{}", page.id);
    assert!(
        !bootstrap(&app)
            .await
            .previously_published
            .contains(&page.id.to_string())
    );
    page.aliases = vec![path("/news/offer")];
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    let revision = json!({"revision": page.revision});
    for (method, path) in [("POST", "publish"), ("PUT", "schedule")] {
        let body = if path == "schedule" {
            json!({"revision": page.revision, "publish_at": unix_now() + 600})
        } else {
            revision.clone()
        };
        let response = call(
            &app.app,
            method,
            &format!("{url}/{path}"),
            Some(&app.cookie),
            Some(&body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let outside = create_test_page(&app, "/elsewhere").await;
    assert_eq!(
        call(
            &scoped,
            "POST",
            &format!("/api/admin/pages/{}/unpublish", outside.id),
            Some("editor"),
            None::<&Value>,
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );

    for _ in 0..2 {
        let response = call(
            &scoped,
            "POST",
            &format!("{url}/unpublish"),
            Some("editor"),
            None::<&Value>,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let unpublished: Page = read(response).await;
        assert!(
            bootstrap(&app)
                .await
                .previously_published
                .contains(&page.id.to_string())
        );
        assert_eq!(
            (unpublished.revision, unpublished.published_revision),
            (page.revision, None)
        );
        assert_eq!(unpublished.aliases, page.aliases);
    }
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_ne!(
        call(&app.app, "GET", "/news/offer", None, None::<&Value>)
            .await
            .status(),
        StatusCode::MOVED_PERMANENTLY
    );
    assert!(bootstrap(&app).await.schedules.is_empty());
}

/// Expiry requests as `who`: PUT with a time, DELETE without one.
async fn change_expiry(
    app: &Router,
    page: &Page,
    who: &str,
    unpublish_at: Option<i64>,
) -> StatusCode {
    let url = format!("/api/admin/pages/{}/expiry", page.id);
    let body = unpublish_at.map(|at| json!({"unpublish_at": at}));
    let method = if body.is_some() { "PUT" } else { "DELETE" };
    call(app, method, &url, Some(who), body.as_ref())
        .await
        .status()
}

async fn expiries(app: &TestApp) -> Vec<(i64, String)> {
    let found = bootstrap(app).await.expiries;
    found
        .into_iter()
        .map(|expiry| (expiry.unpublish_at, expiry.set_by))
        .collect()
}

#[tokio::test]
async fn a_page_unpublishes_at_its_expiry_which_editors_cannot_extend() {
    let (receiver, url) = Receiver::start().await;
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(Some(url.clone()), Some(WEBHOOK_SECRET.into()), None)
            .unwrap()
    };
    let app = setup_with(|state| state.with_webhooks(hooks())).await;
    members(&app).await;
    let scoped = member_app(&app);
    let state = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_webhooks(hooks());
    let mut page = create_test_page(&app, "/news/offer").await;
    let page_url = format!("/api/admin/pages/{}", page.id);
    let far = unix_now() + 10_000;

    // Only a live page has an expiry, and it lies ahead.
    assert_eq!(
        change_expiry(&scoped, &page, "admin", Some(far)).await,
        StatusCode::CONFLICT
    );
    for (publish_at, unpublish_at) in [(None, unix_now() - 1), (Some(far), far)] {
        let (method, path) = match publish_at {
            Some(_) => ("PUT", "schedule"),
            None => ("POST", "publish"),
        };
        let body = json!({"revision": 1, "publish_at": publish_at, "unpublish_at": unpublish_at});
        let uri = format!("{page_url}/{path}");
        let response = call(&scoped, method, &uri, Some("admin"), Some(&body)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let publish = json!({"revision": 1, "unpublish_at": far});
    admin_call(&app, "POST", &format!("{page_url}/publish"), Some(publish)).await;
    assert_eq!(expiries(&app).await, [(far, "admin".into())]);

    // An editor may end the page sooner, as with Unpublish, but never keep it longer.
    let outside = create_test_page(&app, "/elsewhere").await;
    let uri = format!("/api/admin/pages/{}/publish", outside.id);
    admin_call(&app, "POST", &uri, Some(json!({"revision": 1}))).await;
    for (page, who, unpublish_at, status) in [
        (&outside, "editor", Some(far), StatusCode::FORBIDDEN),
        (&page, "editor", Some(far + 1), StatusCode::FORBIDDEN),
        (&page, "editor", None, StatusCode::FORBIDDEN),
        (&page, "editor", Some(far - 1), StatusCode::OK),
        (&page, "editor", Some(far), StatusCode::FORBIDDEN),
        (&page, "reviewer", Some(far), StatusCode::OK),
        (&page, "reviewer", None, StatusCode::NO_CONTENT),
        (&page, "reviewer", None, StatusCode::NOT_FOUND),
        (&page, "editor", Some(far), StatusCode::OK),
    ] {
        assert_eq!(
            change_expiry(&scoped, page, who, unpublish_at).await,
            status,
            "{who} {unpublish_at:?}"
        );
    }

    // Editing, moving and publishing again keep it. Unpublishing by hand ends it.
    page.slug = path("/news/moved");
    page = serde_json::from_value(admin_call(&app, "PUT", &page_url, Some(json!(page))).await)
        .unwrap();
    let revision = json!({"revision": page.revision});
    let publish_url = format!("{page_url}/publish");
    let publish = || admin_call(&app, "POST", &publish_url, Some(revision.clone()));
    publish().await;
    assert_eq!(expiries(&app).await, [(far, "editor".into())]);
    admin_call(&app, "POST", &format!("{page_url}/unpublish"), None).await;
    publish().await;
    assert_eq!(expiries(&app).await, []);

    let unpublish_at = unix_now() + 2;
    assert_eq!(
        change_expiry(&scoped, &page, "editor", Some(unpublish_at)).await,
        StatusCode::OK
    );
    assert_eq!(state.publish_due().await, Ok(0));
    while state.deliver_due_webhooks().await.unwrap() > 0 {}
    receiver.take();
    wait_until(unpublish_at).await;
    assert_eq!(state.publish_due().await, Ok(1));
    assert_eq!(state.publish_due().await, Ok(0));
    let uri = "/api/content?slug=/news/moved";
    let live = call(&app.app, "GET", uri, None, None::<&Value>).await;
    assert_eq!(live.status(), StatusCode::NOT_FOUND);
    let draft = find_page(&app, page.id.as_str()).await;
    assert_eq!(
        (draft.revision, draft.published_revision),
        (page.revision, None)
    );
    state.deliver_due_webhooks().await.unwrap();
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"page.unpublished","page_id":page.id,"revision":null,"slug":null,"paths":["/news/moved","/news/offer"]})
        ]
    );

    let history = admin_call(&app, "GET", &format!("{page_url}/history"), None).await;
    let summary: Vec<(&str, &str, Option<&str>, Option<i64>)> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["event"].as_str().unwrap(),
                e["by"].as_str().unwrap(),
                e["via"].as_str(),
                e["unpublish_at"].as_i64(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("unpublished", "editor", Some("schedule"), None),
            ("expiry_changed", "editor", None, Some(unpublish_at)),
            ("published", "admin", Some("publish"), None),
            ("unpublished", "admin", None, None),
            ("published", "admin", Some("publish"), Some(far)),
            ("expiry_changed", "editor", None, Some(far)),
            ("expiry_changed", "reviewer", None, None),
            ("expiry_changed", "reviewer", None, Some(far)),
            ("expiry_changed", "editor", None, Some(far - 1)),
            ("published", "admin", Some("publish"), Some(far)),
        ]
    );
}

#[tokio::test]
async fn missed_publications_and_expiries_end_as_if_the_server_had_been_running() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    // Hours from now: the live version's expiry, the scheduled version's publication
    // and its own expiry. Then: is a version live, with which expiry, and is the
    // schedule still pending?
    type Case = (Option<i64>, i64, Option<i64>, bool, Option<i64>, bool);
    let cases: [Case; 8] = [
        // The scheduled version came and went.
        (None, -3, Some(-1), false, None, false),
        (Some(-1), -3, None, false, None, false),
        (Some(5), -3, Some(-1), false, None, false),
        // It took over from the expired version, also at the very same moment.
        (Some(-3), -1, None, true, None, false),
        (Some(-3), -3, None, true, None, false),
        // It took over before the expiry, which it keeps or replaces.
        (Some(5), -1, None, true, Some(5), false),
        (Some(5), -1, Some(9), true, Some(9), false),
        // An expiry leaves the next version waiting.
        (Some(-1), 3, None, false, None, true),
    ];
    let start = unix_now();
    let at = |hours: i64| start + hours * 3600;
    let mut pages = Vec::new();
    for (index, (old, publish_at, unpublish_at, ..)) in cases.iter().enumerate() {
        let page = create_test_page(&app, &format!("/case-{index}")).await;
        let url = format!("/api/admin/pages/{}", page.id);
        let publish = json!({"revision": 1, "unpublish_at": old.map(|_| at(100))});
        admin_call(&app, "POST", &format!("{url}/publish"), Some(publish)).await;
        let schedule = json!({"revision": 1, "publish_at": at(100)});
        admin_call(&app, "PUT", &format!("{url}/schedule"), Some(schedule)).await;
        conn.exec_drop(
            "UPDATE snapshots SET unpublish_at=? WHERE page_id=?",
            (old.map(at), page.id.as_str()),
        )
        .unwrap();
        conn.exec_drop(
            "UPDATE scheduled_publications SET publish_at=?,unpublish_at=? WHERE page_id=?",
            (at(*publish_at), unpublish_at.map(at), page.id.as_str()),
        )
        .unwrap();
        pages.push(page);
    }
    state.publish_due().await.unwrap();
    let data = bootstrap(&app).await;
    for (index, (page, case)) in pages.iter().zip(&cases).enumerate() {
        let live = data.pages.iter().find(|p| p.id == page.id).unwrap();
        let uri = format!("/api/content?slug=/case-{index}");
        let served = call(&app.app, "GET", &uri, None, None::<&Value>).await;
        assert_eq!(served.status().is_success(), case.3, "case {index}");
        assert_eq!(
            (
                live.published_revision.is_some(),
                data.expiries
                    .iter()
                    .find(|e| e.page_id == page.id)
                    .map(|e| e.unpublish_at),
                data.schedules.iter().any(|s| s.page_id == page.id),
            ),
            (case.3, case.4.map(at), case.5),
            "case {index}"
        );
    }
}

#[tokio::test]
async fn one_page_that_cannot_change_does_not_hold_back_the_others() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    // In the order they are due. The first of each pair holds data this version cannot read.
    for (index, slug) in ["/broken-new", "/new", "/broken-old", "/old"]
        .iter()
        .enumerate()
    {
        let page = create_test_page(&app, slug).await;
        let url = format!("/api/admin/pages/{}", page.id);
        let table = if index < 2 {
            let schedule = json!({"revision": 1, "publish_at": unix_now() + 1000});
            admin_call(&app, "PUT", &format!("{url}/schedule"), Some(schedule)).await;
            "scheduled_publications SET publish_at"
        } else {
            let publish = json!({"revision": 1, "unpublish_at": unix_now() + 1000});
            admin_call(&app, "POST", &format!("{url}/publish"), Some(publish)).await;
            "snapshots SET unpublish_at"
        };
        let data = if index % 2 == 0 { "'{}'" } else { "data" };
        conn.exec_drop(
            format!("UPDATE {table}=?,data={data} WHERE page_id=?"),
            (1000 + index, page.id.as_str()),
        )
        .unwrap();
    }
    assert!(state.publish_due().await.is_err());
    for (slug, status) in [("/new", StatusCode::OK), ("/old", StatusCode::NOT_FOUND)] {
        let uri = format!("/api/content?slug={slug}");
        let served = call(&app.app, "GET", &uri, None, None::<&Value>).await;
        assert_eq!(served.status(), status, "{slug}");
    }
}

#[tokio::test]
async fn approval_applies_the_requested_expiry_unless_it_has_passed() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let page = create_test_page(&app, "/news/offer").await;
    let submit = |unpublish_at: Option<i64>| {
        let (scoped, url) = (&scoped, format!("/api/admin/pages/{}/submit", page.id));
        async move {
            let body = json!({"revision": 1, "unpublish_at": unpublish_at});
            read::<Value>(call(scoped, "POST", &url, Some("editor"), Some(&body)).await).await
        }
    };
    let decide = |review: Value, approve: bool| {
        let (scoped, url) = (&scoped, format!("/api/admin/reviews/{}", page.id));
        async move {
            let body = json!({"revision": 1, "submission_id": review["submission_id"], "approve": approve, "feedback": "Choose a later date"});
            call(scoped, "POST", &url, Some("reviewer"), Some(&body))
                .await
                .status()
        }
    };
    let soon = unix_now() + 2;
    let late = submit(Some(soon)).await;
    wait_until(soon).await;
    assert_eq!(decide(late.clone(), true).await, StatusCode::CONFLICT);
    assert_eq!(decide(late, false).await, StatusCode::OK);
    assert_eq!(expiries(&app).await, []);

    // A request without an expiry keeps the one the page has, so an edit cannot drop it.
    let far = unix_now() + 10_000;
    for (requested, expected) in [
        (Some(far), (far, "reviewer".to_string())),
        (None, (far, "reviewer".into())),
        (Some(far + 5), (far + 5, "reviewer".into())),
    ] {
        let review = submit(requested).await;
        assert_eq!(decide(review, true).await, StatusCode::OK);
        assert_eq!(expiries(&app).await, [expected]);
    }
}

#[tokio::test]
async fn unpublishing_a_component_removes_it_from_the_live_page_and_later_publications() {
    let app = setup().await;
    let publish = |revision: i64| {
        let app = &app;
        async move {
            call(
                &app.app,
                "POST",
                "/api/admin/pages/home/publish",
                Some(&app.cookie),
                Some(&json!({"revision": revision})),
            )
            .await
            .status()
        }
    };
    let unpublish = |component: &'static str, revision: i64| {
        let app = &app;
        async move {
            call(
                &app.app,
                "POST",
                &format!("/api/admin/pages/home/components/{component}/unpublish"),
                Some(&app.cookie),
                Some(&json!({"revision": revision})),
            )
            .await
        }
    };
    let live = || async {
        read::<Content>(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await)
            .await
    };
    assert_eq!(publish(1).await, StatusCode::OK);
    let scheduled = call(
        &app.app,
        "PUT",
        "/api/admin/pages/home/schedule",
        Some(&app.cookie),
        Some(&json!({"revision": 1, "publish_at": unix_now() + 600})),
    )
    .await;
    assert_eq!(scheduled.status(), StatusCode::OK);

    let response = unpublish("welcome-hero", 1).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut home: Page = read(response).await;
    assert_eq!((home.revision, home.published_revision), (2, Some(2)));
    let hero = home
        .components
        .iter()
        .find(|b| b.id == "welcome-hero")
        .unwrap();
    assert!(hero.hidden);
    let content = live().await;
    let ids: Vec<_> = content
        .page
        .components
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    assert_eq!(ids, ["welcome-text"]);
    assert_eq!(content.page.published_revision, Some(2));
    let component_types: Vec<_> = content
        .component_types
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(component_types, ["text"]);
    let scheduled: String = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query_first("SELECT data FROM scheduled_publications WHERE page_id='home'")
        .unwrap()
        .unwrap();
    let scheduled: Content = serde_json::from_str(&scheduled).unwrap();
    assert!(
        scheduled
            .page
            .components
            .iter()
            .all(|b| b.id != "welcome-hero")
    );
    assert!(scheduled.component_types.iter().all(|c| c.id != "hero"));

    assert_eq!(
        unpublish("welcome-text", 1).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        unpublish("missing", 2).await.status(),
        StatusCode::NOT_FOUND
    );

    home.title = "Edited".into();
    home = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&home),
        )
        .await,
    )
    .await;
    assert_eq!(publish(home.revision).await, StatusCode::OK);
    let content = live().await;
    assert_eq!(content.page.title, "Edited");
    assert!(
        content
            .page
            .components
            .iter()
            .all(|b| b.id != "welcome-hero")
    );
    let draft = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    assert!(
        draft
            .components
            .iter()
            .any(|b| b.id == "welcome-hero" && b.hidden)
    );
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

#[tokio::test]
async fn structured_fields_validate_on_every_write_path_and_page_links_follow_moves() {
    let app = headless_setup().await;
    let register = |component_type: Value| {
        let app = app.app.clone();
        async move {
            key_call(
                &app,
                "PUT",
                "/api/headless/component-types/faq",
                COMPONENT_KEY,
                Some(&component_type),
            )
            .await
        }
    };
    let text_option = json!([{"value":"a", "label":"A"}]);
    let nested_group = json!({"name":"sub", "label":"Sub", "kind":"group", "required":false,
        "fields":[{"name":"x", "label":"X", "kind":"text", "required":false}]});
    for (path, value) in [
        ("/fields/1/required", json!(true)),
        ("/fields/4/options", json!([])),
        ("/fields/4/options/1/value", json!("calm")),
        ("/fields/0/options", text_option),
        ("/fields/5/fields", json!([])),
        ("/fields/5/fields/2", nested_group),
    ] {
        let mut invalid = faq_component_type();
        set(&mut invalid, path, value);
        let response = register(invalid).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    assert_eq!(
        register(faq_component_type()).await.status(),
        StatusCode::CREATED
    );
    let mut homepage = template(&app, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .push("faq".parse().unwrap());
    assert_eq!(
        send(
            &app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&serde_json::to_value(&homepage).unwrap())
        )
        .await,
        StatusCode::OK
    );
    let about = create_test_page(&app, "/about").await;
    let fields = json!({"heading":"Spørgsmål", "open":true, "limit":3, "updated":"2024-02-29",
        "tone":"warm", "items":[
            {"question":"Hvad koster det?", "answer":"Intet.", "more":about.id.as_str()},
            {"question":"Hvor er I?"}]});
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let mut page = serde_json::to_value(&home).unwrap();
    page["components"].as_array_mut().unwrap().push(json!({
        "id":"faq-1", "type_id":"faq", "region":"main", "fields":fields}));
    let save = |page: Value| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            call(
                &app,
                "PUT",
                "/api/admin/pages/home",
                Some(&cookie),
                Some(&page),
            )
            .await
        }
    };
    for (path, value, error) in [
        ("/open", json!("true"), "field open must be true or false"),
        ("/limit", json!("3"), "field limit must be a number"),
        ("/heading", json!(3), "field heading must be a string"),
        (
            "/updated",
            json!("2023-02-29"),
            "field updated must be a date",
        ),
        (
            "/tone",
            json!("hot"),
            "field tone must be one of its options",
        ),
        ("/items", json!([]), "field items is required"),
        (
            "/items",
            json!("one per line"),
            "field items must be a list",
        ),
        (
            "/items/1/question",
            json!(" "),
            "field items entry 2 question is required",
        ),
        (
            "/items/0/more",
            json!("no-such-page"),
            "field items entry 1 more must reference an existing page",
        ),
        (
            "/items/1/extra",
            json!("x"),
            "unknown field: items entry 2 extra",
        ),
    ] {
        let mut invalid = page.clone();
        set(&mut invalid["components"][2]["fields"], path, value);
        let response = save(invalid).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
        let body: Value = read(response).await;
        assert!(body["error"].as_str().unwrap().contains(error), "{body}");
    }
    // Objects are reserved for per-language values, so none parse yet.
    let mut localized = page.clone();
    localized["components"][2]["fields"]["heading"] = json!({"da":"Spørgsmål"});
    assert_eq!(save(localized).await.status(), StatusCode::BAD_REQUEST);

    let response = save(page.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let saved: Value = read(response).await;
    assert_eq!(saved["components"][2]["fields"], fields);

    // A linked page cannot be deleted while a draft links to it.
    let uri = format!("/api/admin/pages/{}", about.id.as_str());
    let response = call(&app.app, "DELETE", &uri, Some(&app.cookie), None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = read(response).await;
    assert_eq!(body["error"], "page is still linked from /");

    // Removing an option the draft uses is refused like any breaking schema change.
    let mut narrowed = faq_component_type();
    narrowed["fields"][4]["options"] = json!([{"value":"calm", "label":"Calm"}]);
    assert_eq!(register(narrowed).await.status(), StatusCode::BAD_REQUEST);

    let publish = |id: String, revision: i64| {
        let app = &app;
        async move {
            let uri = format!("/api/admin/pages/{id}/publish");
            send(app, "POST", &uri, Some(&json!({"revision": revision}))).await
        }
    };
    assert_eq!(
        publish("home".into(), saved["revision"].as_i64().unwrap()).await,
        StatusCode::OK
    );
    let links = |key: Option<&'static str>| {
        let app = app.app.clone();
        async move {
            let response = match key {
                Some(key) => key_call(&app, "GET", "/api/headless/content?slug=/", key, None).await,
                None => call(&app, "GET", "/api/content?slug=/", None, None::<&Value>).await,
            };
            assert_eq!(response.status(), StatusCode::OK);
            let content: Value = read(response).await;
            content["links"].clone()
        }
    };
    // An unpublished target is left out, so renderers show plain text.
    assert_eq!(links(None).await, json!([]));
    assert_eq!(
        publish(about.id.to_string(), about.revision).await,
        StatusCode::OK
    );
    let link = |slug: &str| json!([{"id":about.id.as_str(), "slug":slug, "title":"/about", "audience":"public"}]);
    assert_eq!(links(None).await, link("/about"));
    // Moving and republishing the target updates the link without republishing home.
    let mut moved = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == about.id)
        .unwrap();
    moved.slug = path("/om-os");
    let moved: Page = read(
        call(
            &app.app,
            "PUT",
            &uri,
            Some(&app.cookie),
            Some(&serde_json::to_value(&moved).unwrap()),
        )
        .await,
    )
    .await;
    assert_eq!(links(None).await, link("/about"));
    assert_eq!(
        publish(about.id.to_string(), moved.revision).await,
        StatusCode::OK
    );
    assert_eq!(links(None).await, link("/om-os"));
    assert_eq!(links(Some(CONTENT_KEY)).await, link("/om-os"));
    let content: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(content.page.components[2].fields["heading"], "Spørgsmål");

    // Packages validate the same rules: a link to a page the target lacks fails.
    let package = export_package(&app, "/").await;
    let broken = repack(&package, |files| {
        files.get_mut("pages/home.yaml").unwrap()["data"]["components"][2]["fields"]["items"][0]
            ["more"] = json!("no-such-page");
    });
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, broken).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = read(response).await;
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("items entry 1 more"),
        "{body}"
    );
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, package).await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(result["unchanged"], json!(["/", "/om-os"]));

    // Git push validates drafts against the pushed definitions and rolls back.
    use baddiecore::serialization::{pull, push};
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    let faq_file = dir.path().join("component-types/faq.yaml");
    let yaml = std::fs::read_to_string(&faq_file).unwrap();
    assert!(yaml.contains("kind: group"), "{yaml}");
    edit_yaml(&faq_file, |v| v["fields"][2]["kind"] = json!("text"));
    let error = push(&pool, dir.path(), false, false).unwrap_err();
    assert!(
        error.to_string().contains("field limit must be a string"),
        "{error}"
    );
    let faq = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "faq")
        .unwrap();
    assert_eq!(faq.fields[2].kind, FieldKind::Number);
}

#[tokio::test]
async fn public_pages_get_seo_head_real_404s_sitemap_and_robots() {
    let app = setup().await;
    std::fs::write(
        app._dir.path().join("index.html"),
        "<!doctype html><html lang=\"en\"><head><meta charset=\"UTF-8\"><title>Baddiecore</title></head><body><div id=\"root\"></div></body></html>",
    )
    .unwrap();
    let image: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "share.png", PNG.to_vec()).await).await;
    let alt = call(
        &app.app,
        "PUT",
        &format!("/api/admin/media/{}", image.id.as_str()),
        Some(&app.cookie),
        Some(&json!({"alt": "Sol & hav"})),
    )
    .await;
    assert_eq!(alt.status(), StatusCode::OK);
    let mut page = create_test_page(&app, "/om").await;
    page.seo.title = "Om os <Baddie>".into();
    page.seo.description = "Hvem vi er & \"hvorfor\"".into();
    page.seo.image = Some(image.id.clone());
    let saved = call(
        &app.app,
        "PUT",
        &format!("/api/admin/pages/{}", page.id),
        Some(&app.cookie),
        Some(&page),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let page: Page = read(saved).await;
    // A social image must exist in the library.
    let mut bad = page.clone();
    bad.seo.image = baddiecore::media::MediaId::parse("00000000-0000-4000-8000-000000000000");
    let response = call(
        &app.app,
        "PUT",
        &format!("/api/admin/pages/{}", page.id),
        Some(&app.cookie),
        Some(&bad),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Unpublished: the shell with a real 404 and noindex.
    let response = call(&app.app, "GET", "/om", None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let html = String::from_utf8(body_bytes(response).await).unwrap();
    assert!(
        html.contains("<meta name=\"robots\" content=\"noindex\">"),
        "{html}"
    );
    assert!(html.contains("<div id=\"root\">"), "{html}");

    let published = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", page.id),
        Some(&app.cookie),
        Some(&json!({"revision": page.revision})),
    )
    .await;
    assert_eq!(published.status(), StatusCode::OK);
    // Media used only as a social image is still a reference.
    let response = call(
        &app.app,
        "DELETE",
        &format!("/api/admin/media/{}", image.id.as_str()),
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    let response = call(&app.app, "GET", "/om", None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
    let html = String::from_utf8(body_bytes(response).await).unwrap();
    let id = image.id.as_str();
    let head = format!(
        "<html lang=\"en\"><head><meta charset=\"UTF-8\"><title>Om os &lt;Baddie&gt;</title>\
<meta name=\"description\" content=\"Hvem vi er &amp; &quot;hvorfor&quot;\">\
<meta property=\"og:type\" content=\"website\">\
<meta property=\"og:title\" content=\"Om os &lt;Baddie&gt;\">\
<meta property=\"og:description\" content=\"Hvem vi er &amp; &quot;hvorfor&quot;\">\
<meta name=\"twitter:card\" content=\"summary_large_image\">\
<meta property=\"og:url\" content=\"http://example.test/om\">\
<meta property=\"og:image\" content=\"http://example.test/media/{id}\">\
<meta property=\"og:image:alt\" content=\"Sol &amp; hav\">\
<link rel=\"canonical\" href=\"http://example.test/om\">\
<link rel=\"preload\" as=\"fetch\" crossorigin href=\"/api/content?slug=%2Fom\"></head>"
    );
    assert!(html.contains(&head), "{html}");
    assert!(!html.contains("Baddiecore"), "{html}");

    // Without SEO fields the page title is used and nothing else is invented.
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.slug == "/")
        .unwrap();
    let response = call(
        &app.app,
        "POST",
        &format!("/api/admin/pages/{}/publish", home.id),
        Some(&app.cookie),
        Some(&json!({"revision": home.revision})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html =
        String::from_utf8(body_bytes(call(&app.app, "GET", "/", None, None::<&Value>).await).await)
            .unwrap();
    assert!(html.contains("<title>Home</title>"), "{html}");
    assert!(!html.contains("name=\"description\""), "{html}");
    assert!(
        html.contains("<link rel=\"canonical\" href=\"http://example.test/\">"),
        "{html}"
    );

    // Sitemap lists published canonical paths only.
    create_test_page(&app, "/kladde").await;
    let response = call(&app.app, "GET", "/sitemap.xml", None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/xml; charset=utf-8"
    );
    let xml = String::from_utf8(body_bytes(response).await).unwrap();
    assert_eq!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n\
<url><loc>http://example.test/</loc></url>\n<url><loc>http://example.test/om</loc></url>\n</urlset>\n"
    );
    let robots = String::from_utf8(
        body_bytes(call(&app.app, "GET", "/robots.txt", None, None::<&Value>).await).await,
    )
    .unwrap();
    assert_eq!(
        robots,
        "User-agent: *\nDisallow: /admin\n\nSitemap: http://example.test/sitemap.xml\n"
    );
}

#[tokio::test]
async fn pages_of_your_own_app_are_not_also_published_on_the_cms() {
    let keys = baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), None)
        .unwrap()
        .with_preview_url(Some("https://app.example/cms-preview".into()))
        .unwrap();
    let app = setup_with(|state| state.with_headless_keys(keys)).await;
    std::fs::write(
        app._dir.path().join("index.html"),
        "<html lang=\"en\"><head><title>Baddiecore</title></head></html>",
    )
    .unwrap();
    assert_eq!(bootstrap(&app).await.site_url, "https://app.example");
    let mut page = create_test_page(&app, "/about").await;
    page.aliases = vec![path("/om")];
    let url = format!("/api/admin/pages/{}", page.id);
    page = read(call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await).await;
    let revision = json!({"revision": page.revision});
    admin_call(&app, "POST", &format!("{url}/publish"), Some(revision)).await;

    for uri in ["/about", "/om", "/api/content?slug=/about", "/sitemap.xml"] {
        let response = call(&app.app, "GET", uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
    let robots = body_bytes(call(&app.app, "GET", "/robots.txt", None, None::<&Value>).await).await;
    assert_eq!(robots, b"User-agent: *\nDisallow: /admin\n");
    let root = call(&app.app, "GET", "/", None, None::<&Value>).await;
    assert_eq!(root.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(root.headers()[header::LOCATION], "/admin");

    // The app still reads the page with its key.
    let request = Request::builder()
        .uri("/api/headless/content?slug=/about")
        .header(header::AUTHORIZATION, format!("Bearer {CONTENT_KEY}"))
        .body(Body::empty())
        .unwrap();
    let response = app.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// The status, address and body that a visitor gets for `uri`.
async fn visitor_gets(app: &TestApp, uri: &str) -> (StatusCode, String) {
    let response = call(&app.app, "GET", uri, None, None::<&Value>).await;
    let status = response.status();
    let location = response.headers().get(header::LOCATION);
    let location = location.map_or("", |l| l.to_str().unwrap()).to_owned();
    let body = String::from_utf8(body_bytes(response).await).unwrap();
    (status, location + &body)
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

/// More pages than a listing reads when it can find the first ones in `live_fields`. MySQL
/// inserts them as a server from before that table does, so until the next start listings
/// read every page, and both ways must answer the same.
#[tokio::test]
async fn listings_of_a_large_site_answer_the_same_from_the_field_table() {
    let app = headless_setup().await;
    let first = create_test_page(&app, "/news").await.id.to_string();
    publish_changed(&app, &first, |_| {}).await;
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    sql.query_drop("SET SESSION cte_max_recursion_depth=5000")
        .unwrap();
    // `word` has many pages per value and is unset on every fifth page; `long` differs only after
    // the part that fits in an index; `mixed` is a number on some pages.
    for (table, column, wrap) in [("pages", "id", "'$'"), ("snapshots", "page_id", "'$.page'")] {
        sql.query_drop(
            format!(
                "INSERT INTO {table}({column},slug,data)
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2600)
             SELECT CONCAT('n',i),CONCAT(IF(i%4=0,'/other/p','/news/p'),i),JSON_SET(data,
               CONCAT({wrap},'.id'),CONCAT('n',i),
               CONCAT({wrap},'.slug'),CONCAT(IF(i%4=0,'/other/p','/news/p'),i),
               CONCAT({wrap},'.fields'),JSON_OBJECT(
                 'date',CONCAT('2026-',LPAD(1+i%12,2,'0'),'-',LPAD(1+i%28,2,'0')),
                 'word',ELT(1+i%5,'','a','B','å','😀'),
                 'long',CONCAT(REPEAT('x',255),i%7),
                 'mixed',CAST(IF(i%2=0,'\"text\"',i%9) AS JSON),
                 'tags',CAST(IF(i%3=0,'[\"t1\",\"t2\"]','[\"t2\"]') AS JSON)))
             FROM n JOIN {table} t WHERE t.{column}=?"
            )
            .replace('?', &format!("'{first}'")),
        )
        .unwrap();
    }
    let queries = [
        "sort=-field.date&limit=7",
        "sort=field.date,-slug&limit=7&offset=300",
        "sort=field.word&limit=5&offset=1000",
        // Reaches the pages that do not set the field.
        "sort=-field.word&limit=5&offset=2078",
        "sort=field.long,-slug&limit=9",
        "sort=-field.mixed&limit=9",
        "sort=field.mixed&limit=9",
        "sort=field.tags&limit=9",
        "limit=3&offset=1500",
        "sort=-slug&limit=3",
        "sort=-title&limit=3",
        "under=/news&sort=-field.date&limit=4",
        "parent=/news&field.word=a&field.word=B&sort=field.date&limit=4",
        "field.tags=t1&field.tags=t2&sort=field.date&limit=4",
        "field.tags=t1&sort=-field.date",
        "template=homepage&field.date.gte=2026-05-10&sort=field.date&limit=4",
        "field.date.lt=2026-11-01&field.word.gt=a&sort=-field.date&limit=4",
        "field.mixed=text&field.mixed.gte=a&sort=field.date&limit=4",
        "field.word=&sort=field.date&limit=4",
        "field.word=none",
    ];
    // Another parameter each time, so that no answer comes from memory.
    let ask_all = async |round: &str| {
        let mut answers = Vec::new();
        for query in queries {
            let uri = format!("/api/headless/query?{query}&fields=date,word,{round}");
            let (status, listing) = app_reads(&app, &uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            answers.push((query, listing));
        }
        answers
    };
    let total = |answers: &[(&str, Value)], query: &str| {
        let (_, listing) = answers.iter().find(|(q, _)| *q == query).unwrap();
        listing["total"].as_u64().unwrap()
    };
    let reopen = || drop(AppState::open(&app.db.url, None, false, memory()).unwrap());

    let read_all = ask_all("a").await;
    assert_eq!(total(&read_all, "limit=3&offset=1500"), 2600 + 1);
    assert_eq!(total(&read_all, "field.tags=t1&sort=-field.date"), 2600 / 3);
    reopen();
    let missing: i64 = sql
        .query_first("SELECT COUNT(*) FROM snapshots WHERE NOT indexed")
        .unwrap()
        .unwrap();
    assert_eq!(missing, 0);
    for (before, after) in read_all.iter().zip(ask_all("b").await) {
        assert_eq!(*before, after);
    }

    // A publication is in the next listing, and what it replaced or took offline is not.
    let newest = async |round: &str| {
        let uri = format!("/api/headless/query?sort=-field.date&limit=2&fields=date,{round}");
        let listing = app_reads(&app, &uri).await.1;
        let slugs = listing["pages"].as_array().unwrap().iter();
        let slugs: Vec<String> = slugs
            .map(|page| page["slug"].as_str().unwrap().into())
            .collect();
        (slugs, listing["total"].as_u64().unwrap())
    };
    let before = newest("c").await;
    let old_server = "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by) SELECT page_id,slug,JSON_SET(data,'$.page.fields.date',?),NULL,NULL FROM kept";
    sql.query_drop(
        "CREATE TEMPORARY TABLE kept AS SELECT page_id,slug,data FROM snapshots WHERE page_id='n1'",
    )
    .unwrap();
    sql.query_drop("DELETE FROM snapshots WHERE page_id='n1'")
        .unwrap();
    assert_eq!(newest("d").await, (before.0.clone(), before.1 - 1));
    sql.exec_drop(old_server, ("2027-01-01",)).unwrap();
    let after = (vec!["/news/p1".to_owned(), before.0[0].clone()], before.1);
    assert_eq!(newest("e").await, after);
    reopen();
    assert_eq!(newest("f").await, after);
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/n1/unpublish",
        Some(json!({"revision": 1})),
    )
    .await;
    assert_eq!(newest("g").await, (before.0, before.1 - 1));
}

#[tokio::test]
async fn a_page_for_members_is_missing_from_everything_that_does_not_ask_for_it() {
    let app = headless_setup().await;
    std::fs::write(
        app._dir.path().join("index.html"),
        "<html lang=\"en\"><head><title>Baddiecore</title></head></html>",
    )
    .unwrap();
    let image: Value = read(upload(&app.app, &app.cookie, "secret.png", PNG.to_vec()).await).await;
    let links = json!([
        {"name":"related", "label":"Related", "kind":"page", "required":false},
        {"name":"link", "label":"Link", "kind":"url", "required":false},
        {"name":"body", "label":"Body", "kind":"richtext", "required":false},
        {"name":"rows", "label":"Rows", "kind":"group", "required":false, "fields":[
            {"name":"link", "label":"Link", "kind":"url", "required":false}]},
    ]);
    create_id(
        &app,
        "/api/admin/item-types",
        json!({"name":"Promo", "description":"", "fields":links}),
    )
    .await;
    let mut fields = links.clone();
    fields.as_array_mut().unwrap().push(json!(
        {"name":"promo", "label":"Promo", "kind":"item", "required":false, "item_types":["promo"]}));
    let template = create_id(
        &app,
        "/api/admin/templates",
        json!({"name":"Article", "description":"", "fields":fields,
            "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":5}]}),
    )
    .await;
    let new = |title: &str, slug: &str| json!({"title":title, "slug":slug, "template_id":template});
    let secret = create_id(&app, "/api/admin/pages", new("Secret", "/inside/secret")).await;
    let news = create_id(&app, "/api/admin/pages", new("News", "/news")).await;
    let rich = |href: &str| {
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[{"type":"bold"}, {"type":"link", "attrs":{"href":href}}]},
            {"type":"text", "text":"Contact", "marks":[{"type":"link", "attrs":{"href":"/contact"}}]}]}]})
        .to_string()
    };
    // Every way that a page or a shared item can point at another page, the old address included.
    let pointing = json!({"related":secret, "link":"/inside/secret?from=news#top",
        "body":rich("/old-secret"), "rows":[{"link":"/inside/secret"}, {"link":"/contact"}]});
    let promo = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":"promo", "name":"Promo", "fields":pointing}),
    )
    .await;
    let publish_item = format!("/api/admin/items/{promo}/publish");
    admin_call(&app, "POST", &publish_item, Some(json!({"revision":1}))).await;
    publish_changed(&app, &secret, |page| {
        page["aliases"] = json!(["/old-secret"]);
        page["seo"] = json!({"title":"Secret offer", "description":"", "image":image["id"]});
        page["components"] = json!([{"id":"t", "type_id":"text", "region":"main",
            "fields":{"title":"Secret text", "body":""}}]);
    })
    .await;
    publish_changed(&app, &news, |page| {
        page["fields"] = pointing.clone();
        page["fields"]["promo"] = json!(promo);
        page["components"] = json!([{"id":"t", "type_id":"text", "region":"main",
            "fields":{"title":"Text", "body":rich("/inside/secret")}}]);
    })
    .await;

    let hidden = [
        "/inside/secret",
        "/old-secret",
        "/api/content?slug=/inside/secret",
        "/api/content?slug=/inside/secret&audience=members",
    ];
    let public = ["/sitemap.xml", "/news", "/api/content?slug=/news"];
    let item = format!("/api/headless/items/{promo}");
    let headless = [
        "/api/headless/pages",
        "/api/headless/query",
        "/api/headless/query?sort=title&under=/",
        "/api/headless/content?slug=/news",
        "/api/headless/items",
        &item,
    ];
    let names_it = |body: &str| body.to_lowercase().contains("secret");
    // While the page is public, everything but the head of /news names it. These answers are
    // now in the server's memory too.
    for uri in hidden.iter().chain(&public).filter(|uri| **uri != "/news") {
        assert!(names_it(&visitor_gets(&app, uri).await.1), "{uri}");
    }
    for uri in headless {
        assert!(names_it(&app_reads(&app, uri).await.1.to_string()), "{uri}");
    }

    // A saved draft changes nothing yet, and the admin can tell.
    let url = format!("/api/admin/pages/{secret}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    assert_eq!(page["audience"], "public");
    page["audience"] = json!("members");
    admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(visitor_gets(&app, "/inside/secret").await.0, StatusCode::OK);
    assert!(bootstrap(&app).await.live_for_members.is_empty());
    publish_changed(&app, &secret, |_| {}).await;
    assert_eq!(
        bootstrap(&app).await.live_for_members,
        std::slice::from_ref(&secret)
    );

    // An app that asks for members first must not leave the page in what others get.
    let with = |uri: &str| {
        let mark = if uri.contains('?') { '&' } else { '?' };
        format!("{uri}{mark}audience=members")
    };
    for uri in headless {
        let (status, body) = app_reads(&app, &with(uri)).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert!(names_it(&body.to_string()), "{uri}: {body}");
        // The app can see whom each page and link is for.
        assert!(
            body.to_string().contains(r#""audience":"members""#),
            "{uri}: {body}"
        );
    }
    let (status, body) = app_reads(
        &app,
        "/api/headless/content?slug=/inside/secret&audience=members",
    )
    .await;
    assert_eq!(
        (status, &body["page"]["audience"]),
        (StatusCode::OK, &json!("members"))
    );

    for _ in 0..2 {
        for uri in hidden {
            // The same answer as for a page that never existed.
            let unknown = uri.replace("secret", "unknown");
            let answer = visitor_gets(&app, uri).await;
            assert_eq!(answer, visitor_gets(&app, &unknown).await, "{uri}");
            assert_eq!(answer.0, StatusCode::NOT_FOUND, "{uri}");
        }
        for uri in public {
            let (status, body) = visitor_gets(&app, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(!names_it(&body), "{uri}: {body}");
        }
        for uri in headless {
            for uri in [uri.to_owned(), with(uri).replace("=members", "=public")] {
                let (status, body) = app_reads(&app, &uri).await;
                assert_eq!(status, StatusCode::OK, "{uri}");
                assert!(!names_it(&body.to_string()), "{uri}: {body}");
            }
        }
        let (status, body) = app_reads(&app, "/api/headless/content?slug=/inside/secret").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["error"].as_str().unwrap().contains("audience=members"));
    }
    // Only the links are gone: their words, other formatting and other links stay.
    let (_, body) = visitor_gets(&app, "/api/content?slug=/news").await;
    let content: Value = serde_json::from_str(&body).unwrap();
    for text in [
        &content["page"]["fields"]["body"],
        &content["page"]["components"][0]["fields"]["body"],
        &content["items"][0]["fields"]["body"],
    ] {
        let text: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
        let words = &text["content"][0]["content"];
        assert_eq!(words[0]["text"], "Read more");
        assert_eq!(words[0]["marks"], json!([{"type":"bold"}]));
        assert_eq!(words[1]["marks"][0]["attrs"]["href"], "/contact");
    }
    assert_eq!(content["page"]["fields"]["link"], "");
    assert_eq!(
        content["page"]["fields"]["rows"],
        json!([{"link":""}, {"link":"/contact"}])
    );
    // The file itself has no audience. Anyone who knows its address can open it.
    let file = format!("/media/{}", image["id"].as_str().unwrap());
    let response = call(&app.app, "GET", &file, None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);

    // An editing preview keeps typed links, because the app sends the text back to be saved.
    let preview = format!("/api/admin/pages/{news}/preview?edit=true");
    let link = admin_call(&app, "POST", &preview, None).await;
    let uri = format!(
        "/api/headless/preview?token={}",
        link["token"].as_str().unwrap()
    );
    let (_, draft) = app_reads(&app, &uri).await;
    assert_eq!(draft["page"]["fields"]["link"], pointing["link"]);
    assert_eq!(draft["links"], json!([]));

    // Public again: the page is back everywhere.
    publish_changed(&app, &secret, |page| page["audience"] = json!("public")).await;
    for uri in hidden.iter().chain(&public).filter(|uri| **uri != "/news") {
        assert!(names_it(&visitor_gets(&app, uri).await.1), "{uri}");
    }
}

/// Each visitor gets their own version of a component, and no answer holds another one.
#[tokio::test]
async fn a_visitor_gets_only_their_version_of_a_component() {
    let app = headless_setup().await;
    let component = |id: &str, more: Value| {
        let mut component = json!({"id":id, "type_id":"text", "region":"main",
            "fields":{"title":format!("Word-{id}"), "body":""}});
        let more = more.as_object().unwrap().clone();
        component.as_object_mut().unwrap().extend(more);
        component
    };
    let components = json!([
        component(
            "student",
            json!({"shown_to":{"groups":["students"]}, "version_of":"base"})
        ),
        component("member", json!({"shown_to":"members", "version_of":"base"})),
        component("base", json!({})),
        component("guest", json!({"shown_to":"guests"})),
        component("retired", json!({"shown_to":{"groups":["retired"]}})),
    ]);
    let all = ["student", "member", "base", "guest", "retired"];
    let groups = "/api/admin/member-groups";
    let names = |ids: &[&str]| -> Value {
        ids.iter()
            .map(|id| json!({"id":id, "name":format!("{id}!")}))
            .collect()
    };
    admin_call(
        &app,
        "PUT",
        groups,
        Some(json!({"revision":0, "groups":names(&["students", "retired"])})),
    )
    .await;
    let pay = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Pay", "slug":"/pay", "template_id":"homepage"}),
    )
    .await;
    publish_changed(&app, &pay, |page| page["components"] = components.clone()).await;

    let content = "/api/headless/content?slug=/pay";
    let visitors: [(&str, &[&str]); 6] = [
        ("", &["base", "guest"]),
        ("&audience=public", &["base", "guest"]),
        ("&audience=members", &["member"]),
        ("&audience=members&groups=private", &["member"]),
        ("&audience=members&groups=students", &["student"]),
        (
            "&audience=members&groups=retired,students",
            &["student", "retired"],
        ),
    ];
    let sees = |body: &str, expected: &[&str], who: &str| {
        for id in all {
            let word = format!("Word-{id}");
            assert_eq!(
                body.contains(&word),
                expected.contains(&id),
                "{who} {id}: {body}"
            );
        }
        assert!(
            !body.contains("shown_to") && !body.contains("version_of"),
            "{who}: {body}"
        );
    };
    // Twice, because the second answers come from the server's memory.
    for _ in 0..2 {
        for (who, expected) in visitors {
            let (status, body) = app_reads(&app, &format!("{content}{who}")).await;
            assert_eq!(status, StatusCode::OK, "{who}");
            sees(&body.to_string(), expected, who);
        }
        sees(
            &visitor_gets(&app, "/api/content?slug=/pay").await.1,
            &["base", "guest"],
            "site",
        );
        for uri in ["/api/headless/pages", "/api/headless/query"] {
            for who in ["", "?audience=members&groups=students"] {
                let (_, body) = app_reads(&app, &format!("{uri}{who}")).await;
                assert_eq!(
                    body.to_string().matches("\"/pay\"").count(),
                    1,
                    "{uri}{who}"
                );
                sees(&body.to_string(), &[], uri);
            }
        }
    }

    // Taking one version offline leaves the others where they were.
    let page = admin_call(&app, "GET", &format!("/api/admin/pages/{pay}"), None).await;
    assert_eq!(page["components"], components);
    let hide = format!("/api/admin/pages/{pay}/components/student/unpublish");
    admin_call(
        &app,
        "POST",
        &hide,
        Some(json!({"revision":page["revision"]})),
    )
    .await;
    let (_, body) = app_reads(&app, &format!("{content}&audience=members&groups=students")).await;
    sees(&body.to_string(), &["member"], "student");
    let (_, body) = app_reads(&app, content).await;
    sees(&body.to_string(), &["base", "guest"], "public");

    // A client that does not say who sees a component changes nothing about it, and null opens it.
    publish_changed(&app, &pay, |page| {
        for component in page["components"].as_array_mut().unwrap() {
            component.as_object_mut().unwrap().remove("shown_to");
            component.as_object_mut().unwrap().remove("version_of");
        }
    })
    .await;
    let (_, body) = app_reads(&app, content).await;
    sees(&body.to_string(), &["base", "guest"], "silent client");
    // Nobody can name a group that does not exist, or remove one that a page is for.
    let url = format!("/api/admin/pages/{pay}");
    for wrong in [json!({"groups":["nobody"]}), json!({"groups":[]})] {
        let mut page = admin_call(&app, "GET", &url, None).await;
        page["components"][4]["shown_to"] = wrong;
        let answer = call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await;
        assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
    }
    let fewer = json!({"revision":1, "groups":names(&["students"])});
    let answer = call(&app.app, "PUT", groups, Some(&app.cookie), Some(&fewer)).await;
    assert_eq!(answer.status(), StatusCode::CONFLICT);
    let refusal: Value = read(answer).await;
    assert!(refusal["error"].as_str().unwrap().contains("/pay"));

    // For a group, the page does not exist for other members, and its versions still differ.
    publish_changed(&app, &pay, |page| {
        page["audience"] = json!({"groups":["retired"]})
    })
    .await;
    for who in ["", "&audience=members", "&audience=members&groups=students"] {
        let (status, body) = app_reads(&app, &format!("{content}{who}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{who}");
        assert_eq!(body["audience"], json!({"groups":["retired"]}));
        let who = who.replacen('&', "?", 1);
        for uri in ["/api/headless/pages", "/api/headless/query"] {
            let (_, body) = app_reads(&app, &format!("{uri}{who}")).await;
            assert!(!body.to_string().contains("/pay"), "{uri}{who}: {body}");
        }
    }
    let (status, body) =
        app_reads(&app, &format!("{content}&audience=members&groups=retired")).await;
    assert_eq!(status, StatusCode::OK);
    sees(&body.to_string(), &["member", "retired"], "retired");

    // A page in the trash still needs its group, or nobody could restore it.
    let status = send(&app, "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let status = send(&app, "PUT", groups, Some(&fewer)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let restore = format!("/api/admin/trash/pages/{pay}/restore");
    let status = send(&app, "POST", &restore, Some(&json!({}))).await;
    assert_eq!(status, StatusCode::OK);
}

/// An editor's choice of visitor is signed into the preview, so whoever has the link gets that
/// visitor's version and cannot ask for another one.
#[tokio::test]
async fn a_preview_shows_the_page_as_the_chosen_visitor_and_nobody_else() {
    let app = headless_setup().await;
    let named = json!([{"id":"students", "name":"Students"}, {"id":"retired", "name":"Retired"}]);
    let groups = json!({"revision":0, "groups":named});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(groups)).await;
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] = json!([{"name":"link", "label":"Link", "kind":"url", "required":false},
        {"name":"report", "label":"Report", "kind":"file", "required":false}]);
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    let page = |slug: &str| json!({"title":"Pay", "slug":slug, "template_id":"homepage"});
    let offers = create_id(&app, "/api/admin/pages", page("/offers")).await;
    let only_students = json!({"groups":["students"]});
    publish_changed(&app, &offers, |page| {
        page["audience"] = only_students.clone()
    })
    .await;
    let file: Value = read(upload(&app.app, &app.cookie, "pay.pdf", PDF.to_vec()).await).await;
    let closed = format!("/api/admin/media/{}", file["id"].as_str().unwrap());
    let audience = json!({ "audience": only_students });
    admin_call(&app, "PUT", &closed, Some(audience)).await;
    let pay = create_id(&app, "/api/admin/pages", page("/pay")).await;
    publish_changed(&app, &pay, |page| {
        let component = |id: &str| {
            json!({"id":id, "type_id":"text", "region":"main", "version_of":"base",
                "fields":{"title":format!("Word-{id}"), "body":""}})
        };
        let mut components = [component("student"), component("member"), component("base")];
        components[0]["shown_to"] = only_students.clone();
        components[1]["shown_to"] = json!("members");
        components[2]["version_of"] = Value::Null;
        page["components"] = json!(components);
        page["fields"]["link"] = json!("/offers");
        page["fields"]["report"] = file["id"].clone();
    })
    .await;
    let data = bootstrap(&app).await;
    assert_eq!(data.personalized, std::slice::from_ref(&pay));
    let live_groups = serde_json::to_value(&data.live_groups).unwrap();
    assert_eq!(live_groups, json!({ offers.as_str(): ["students"] }));

    let url = format!("/api/admin/pages/{pay}");
    let submission = json!({"revision":2});
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(submission)).await;
    let submission = json!({"submission_id":review["submission_id"]});
    let previews = [
        (format!("{url}/preview?"), None),
        (format!("{url}/preview?live=true&"), None),
        (
            format!("/api/admin/reviews/{pay}/preview?"),
            Some(submission),
        ),
    ];
    let content = "/api/headless/content?slug=/pay";
    let (_, before) = app_reads(&app, content).await;
    // What the visitor gets, and whether the link typed to a page for students stays.
    let visitors = [
        ("audience=public", "Word-base", ""),
        ("audience=members", "Word-member", ""),
        ("audience=members&groups=retired", "Word-member", ""),
        (
            "audience=members&groups=students",
            "Word-student",
            "/offers",
        ),
    ];
    let mut links = Vec::new();
    for (uri, body) in &previews {
        for (visitor, word, link) in visitors {
            let made = admin_call(&app, "POST", &format!("{uri}{visitor}"), body.clone()).await;
            let read = format!(
                "/api/headless/preview?token={}",
                made["token"].as_str().unwrap()
            );
            // The site's own words for the visitor, or a changed link, open nothing more.
            for asked in [
                "",
                "&audience=public",
                "&audience=members&groups=students,retired",
            ] {
                let (status, shown) = app_reads(&app, &format!("{read}{asked}")).await;
                assert_eq!(status, StatusCode::OK, "{uri}{visitor}{asked}");
                let words: Vec<&Value> = shown["page"]["components"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|component| &component["fields"]["title"])
                    .collect();
                assert_eq!(words, [word], "{uri}{visitor}{asked}");
                assert_eq!(shown["page"]["fields"]["link"], link, "{uri}{visitor}");
                assert!(!shown.to_string().contains("shown_to"));
            }
            links.push((visitor, read));
        }
    }
    // A preview of the live page is exactly what the visitor gets, closed PDF included. So it is
    // when all versions are for everyone, and the first one is for every visitor.
    let live = |visitor: &'static str| {
        let (app, url) = (&app, &url);
        async move {
            let made = format!("{url}/preview?live=true&{visitor}");
            let made = admin_call(app, "POST", &made, None).await;
            let token = made["token"].as_str().unwrap();
            let shown = app_reads(app, &format!("/api/headless/preview?token={token}")).await;
            let real = app_reads(app, &format!("{content}&{visitor}")).await;
            assert_eq!(shown, real, "{visitor}");
            real.1
        }
    };
    for (visitor, word, _) in visitors {
        let real = live(visitor).await;
        assert_eq!(real["page"]["components"][0]["fields"]["title"], word);
        assert_eq!(real["media"][0]["audience"], only_students);
    }
    // Without a choice the site still names the visitor, as before.
    let made = admin_call(&app, "POST", &format!("{url}/preview"), None).await;
    let read = format!(
        "/api/headless/preview?token={}&audience=members&groups=students",
        made["token"].as_str().unwrap()
    );
    let (_, shown) = app_reads(&app, &read).await;
    assert_eq!(
        shown["page"]["components"][0]["fields"]["title"],
        "Word-student"
    );
    assert_eq!(app_reads(&app, content).await.1, before);

    // Shared items that a site loads itself hide the same links, also beside a submitted item,
    // and cannot be found by them. What the request says does not count, not even when wrong.
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    let link = json!([{"name":"link", "label":"Link", "kind":"url", "required":false}]);
    let kind = json!({"name":"Fact", "description":"", "fields":link});
    let fact = create_id(&app, types, kind).await;
    let mut ids = Vec::new();
    for name in ["Submitted", "Other"] {
        let item = json!({"type_id":fact, "name":name, "fields":{"link":"/offers"}});
        let id = create_id(&app, items, item).await;
        let publish = format!("{items}/{id}/publish");
        admin_call(&app, "POST", &publish, Some(json!({"revision":1}))).await;
        ids.push(id);
    }
    let item_url = format!("{items}/{}", ids[0]);
    let submission = Some(json!({"revision":1}));
    let review = admin_call(&app, "POST", &format!("{item_url}/submit"), submission).await;
    let submission = json!({"submission_id":review["submission_id"], "page_id":pay});
    for (visitor, _, link) in visitors.into_iter().chain([("", "", "/offers")]) {
        let made = format!("{item_url}/review/preview?{visitor}");
        let made = admin_call(&app, "POST", &made, Some(submission.clone())).await;
        let token = format!("token={}", made["token"].as_str().unwrap());
        let asked = if visitor.is_empty() {
            ""
        } else {
            "&groups=stud"
        };
        for id in &ids {
            let uri = format!("/api/headless/items/{id}?{token}{asked}");
            let (status, shown) = app_reads(&app, &uri).await;
            assert_eq!(status, StatusCode::OK, "{visitor}");
            assert_eq!(shown["item"]["fields"]["link"], link, "{visitor}");
        }
        let uri = format!("/api/headless/items?type={fact}&{token}{asked}");
        let (_, listed) = app_reads(&app, &uri).await;
        assert_eq!(listed["total"], 2);
        for item in listed["items"].as_array().unwrap() {
            assert_eq!(item["fields"]["link"], link, "{visitor}");
        }
        let (_, found) = app_reads(&app, &format!("{uri}&field.link=/offers")).await;
        assert_eq!(found["total"], if link.is_empty() { 0 } else { 2 });
        let uri = format!("/api/headless/preview?{token}{asked}");
        assert_eq!(app_reads(&app, &uri).await.0, StatusCode::OK, "{visitor}");
    }
    let (status, _) = app_reads(&app, "/api/headless/items?groups=stud").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    for wrong in [
        "?edit=true&audience=members",
        "?groups=students",
        "?audience=students",
        "?audience=members&groups=Not%20one",
    ] {
        let status = send(&app, "POST", &format!("{url}/preview{wrong}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    }

    publish_changed(&app, &pay, |page| {
        for component in page["components"].as_array_mut().unwrap() {
            component["shown_to"] = Value::Null;
        }
    })
    .await;
    assert_eq!(
        bootstrap(&app).await.personalized,
        std::slice::from_ref(&pay)
    );
    for (visitor, ..) in visitors {
        let components = live(visitor).await["page"]["components"].clone();
        assert_eq!(components.as_array().unwrap().len(), 1, "{visitor}");
        assert_eq!(
            components[0]["fields"]["title"], "Word-student",
            "{visitor}"
        );
    }

    // Once the page is for students only, links made for others stop showing its draft.
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = only_students;
    admin_call(&app, "PUT", &url, Some(page)).await;
    for (visitor, read) in &links[..visitors.len()] {
        let expected = if visitor.contains("students") {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(app_reads(&app, read).await.0, expected, "{visitor}");
    }
}

/// A PDF for members has no public address, whatever the page that names it says.
#[tokio::test]
async fn a_pdf_for_members_leaves_its_public_address_and_opens_for_whom_it_is() {
    let app = headless_setup().await;
    let file: Value =
        read(upload(&app.app, &app.cookie, "L%C3%B8n%202026.pdf", PDF.to_vec()).await).await;
    let id = file["id"].as_str().unwrap();
    let edit = format!("/api/admin/media/{id}");
    let public = [format!("/media/{id}"), format!("/media/{id}/pay.pdf")];
    let groups = "/api/admin/member-groups";
    let named = json!([{"id":"students", "name":"Students"}, {"id":"retired", "name":"Retired"}]);
    admin_call(
        &app,
        "PUT",
        groups,
        Some(json!({"revision":0, "groups":named})),
    )
    .await;
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] =
        json!([{"name":"report", "label":"Report", "kind":"file", "required":false}]);
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    publish_changed(&app, "home", |page| page["fields"]["report"] = id.into()).await;
    let answers = ["/api/headless/content?slug=/", "/api/headless/query"];
    let shown = async || {
        let mut found = Vec::new();
        for uri in answers {
            found.push(app_reads(&app, uri).await.1["media"][0]["audience"].clone());
        }
        found.push(Value::Null);
        found.dedup();
        found.remove(0)
    };
    // What each visitor gets, through the app that signs them in.
    let visitors = [
        "",
        "?audience=members",
        "?audience=members&groups=retired",
        "?audience=members&groups=students",
    ];
    let opens_for = async || {
        let mut opened = Vec::new();
        for who in visitors {
            let uri = format!("/api/headless/media/{id}{who}");
            let answer = key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store", "{who}");
            let status = answer.status();
            let (headers, body) = (answer.headers().clone(), body_bytes(answer).await);
            if status == StatusCode::OK {
                assert_eq!(body, PDF);
                assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
                let saved_as = "attachment; filename*=UTF-8''L%C3%B8n%202026.pdf";
                assert_eq!(headers[header::CONTENT_DISPOSITION], saved_as);
            } else {
                assert_eq!(status, StatusCode::NOT_FOUND);
                assert!(!body.starts_with(b"%PDF"));
            }
            opened.push(status == StatusCode::OK);
        }
        opened
    };
    let status_of = async |uri: &str| {
        call(&app.app, "GET", uri, None, None::<&Value>)
            .await
            .status()
    };
    assert_eq!(shown().await, Value::Null);
    assert_eq!(opens_for().await, [true; 4]);
    // Asking for a smaller copy, which only images have, must not leave one of the PDF.
    let smaller = format!("/media/{id}?w=640");
    assert_eq!(status_of(&smaller).await, StatusCode::OK);

    // The answers were in memory; they follow without a publication.
    for (audience, expected) in [
        (json!("members"), [false, true, true, true]),
        (json!({"groups":["students"]}), [false, false, false, true]),
        // Twice, as after a failure halfway.
        (json!({"groups":["students"]}), [false, false, false, true]),
    ] {
        admin_call(&app, "PUT", &edit, Some(json!({"audience":audience}))).await;
        assert_eq!(shown().await, audience);
        assert_eq!(opens_for().await, expected, "{audience}");
        for uri in &public {
            assert_eq!(status_of(uri).await, StatusCode::NOT_FOUND, "{uri}");
        }
    }
    for uri in [
        smaller,
        format!("/media/members/{id}"),
        format!("/media/members%2F{id}"),
    ] {
        assert_eq!(status_of(&uri).await, StatusCode::NOT_FOUND, "{uri}");
    }
    // Neither the key nor a session is optional.
    assert_eq!(
        status_of(&format!(
            "/api/headless/media/{id}?audience=members&groups=students"
        ))
        .await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(&format!("{edit}/file")).await,
        StatusCode::UNAUTHORIZED
    );
    let own = call(
        &app.app,
        "GET",
        &format!("{edit}/file"),
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(own.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(body_bytes(own).await, PDF);

    // Other edits leave it closed, and its group stays while it needs it.
    admin_call(&app, "PUT", &edit, Some(json!({"folder":"Pay"}))).await;
    assert_eq!(opens_for().await, [false, false, false, true]);
    let fewer = json!({"revision":1, "groups":[{"id":"retired", "name":"Retired"}]});
    let answer = call(&app.app, "PUT", groups, Some(&app.cookie), Some(&fewer)).await;
    assert_eq!(answer.status(), StatusCode::CONFLICT);
    let refusal: Value = read(answer).await;
    assert!(
        refusal["error"].as_str().unwrap().contains("2026.pdf"),
        "{refusal}"
    );
    let image: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let image = format!("/api/admin/media/{}", image["id"].as_str().unwrap());
    for (uri, audience) in [
        (&image, json!("members")),
        (&edit, json!({"groups":[]})),
        (&edit, json!({"groups":["nobody"]})),
    ] {
        let status = send(&app, "PUT", uri, Some(&json!({"audience":audience}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{audience}");
    }

    // A change that MySQL refuses leaves no public copy.
    let mut db = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    db.query_drop(
        "CREATE TRIGGER refuse BEFORE UPDATE ON media FOR EACH ROW SIGNAL SQLSTATE '45000'",
    )
    .unwrap();
    let status = send(&app, "PUT", &edit, Some(&json!({"audience":"public"}))).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    db.query_drop("DROP TRIGGER refuse").unwrap();
    assert_eq!(status_of(&public[0]).await, StatusCode::NOT_FOUND);
    assert_eq!(opens_for().await, [false, false, false, true]);

    // It can open again, and deleting it leaves no copy behind.
    admin_call(&app, "PUT", &edit, Some(json!({"audience":"public"}))).await;
    assert_eq!(status_of(&public[0]).await, StatusCode::OK);
    assert_eq!(shown().await, Value::Null);
    publish_changed(&app, "home", |page| page["fields"]["report"] = "".into()).await;
    assert_eq!(
        send(&app, "DELETE", &edit, None).await,
        StatusCode::NO_CONTENT
    );
    for key in [id.to_owned(), format!("members/{id}")] {
        assert!(app.media.head(&key.into()).await.is_err());
    }
}

/// An import must not put a protected file at its public address, not even one it already has.
#[tokio::test]
async fn imports_and_exports_keep_a_pdf_for_members_closed() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let id = IMPORTED_IMAGE;
    let (open, closed) = (store.join(id), store.join("members").join(id));
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    let package = |audience: Option<Value>| {
        let mut data = json!({"id":id, "filename":"pay.pdf"});
        if let Some(audience) = audience {
            data["audience"] = audience;
        }
        let page = json!({"schema_version":2,"kind":"page","data":{"id":"first","title":"First","slug":"/first",
            "template_id":"homepage","components":[{"id":"t","type_id":"text","region":"main","fields":{"title":"T","body":
            json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Pay","marks":[
                {"type":"link","attrs":{"href":format!("/media/{id}/pay.pdf")}}]}]}]}).to_string()}}]}});
        let media = json!({"schema_version":2,"kind":"media","data":data});
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        for (name, bytes) in [
            (
                "pages/first.yaml".to_owned(),
                serde_yaml_ng::to_string(&page).unwrap().into_bytes(),
            ),
            (
                format!("media/{id}.yaml"),
                serde_yaml_ng::to_string(&media).unwrap().into_bytes(),
            ),
            (format!("media/{id}"), PDF.to_vec()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, &bytes).unwrap();
        }
        zip.finish().unwrap();
    };
    // Said, or left out later: closed. Only a package that says so opens it.
    for (audience, is_open) in [
        (None, true),
        (Some(json!("members")), false),
        (None, false),
        (Some(json!("public")), true),
        (Some(json!("members")), false),
    ] {
        package(audience.clone());
        let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
        assert!(ok, "{text}");
        assert_eq!(open.exists(), is_open, "{audience:?}: {text}");
        assert_eq!(
            bootstrap(&app).await.media[0].media.audience.is_public(),
            is_open
        );
    }
    // An import that was stopped left a public copy of a file that has no row yet.
    let late = setup().await;
    let late_store = dir.path().join("late");
    std::fs::create_dir(&late_store).unwrap();
    std::fs::write(late_store.join(id), PDF).unwrap();
    package(Some(json!("members")));
    let (ok, text) = package_cli(&late, &late_store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    assert!(!late_store.join(id).exists() && late_store.join("members").join(id).exists());

    // Groups are written as in JSON, for pages, components and files alike.
    let students = json!({"groups":["students"]});
    let named = json!({"revision":0, "groups":[{"id":"students", "name":"Students"}]});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(named.clone())).await;
    package(Some(students.clone()));
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    let mut first = admin_call(&app, "GET", "/api/admin/pages/first", None).await;
    first["audience"] = students.clone();
    first["components"][0]["shown_to"] = students.clone();
    admin_call(&app, "PUT", "/api/admin/pages/first", Some(first)).await;
    package(Some(json!({"groups":["nobody"]})));
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains("no member group nobody"), "{text}");

    let copy = dir.path().join("copy.zip");
    let (ok, text) = package_cli(&app, &store, &["export", "/first", copy.to_str().unwrap()]);
    assert!(ok, "{text}");
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&copy).unwrap()).unwrap();
    let entry = archive.by_name("pages/first.yaml").unwrap();
    let page: Value = serde_yaml_ng::from_reader(entry).unwrap();
    let page = &page["data"];
    assert_eq!(page["audience"], students);
    assert_eq!(page["components"][0]["shown_to"], students);
    let other = setup().await;
    let other_store = dir.path().join("other");
    let import = ["import", copy.to_str().unwrap(), "--apply"];
    // Another installation needs the group first, and says so.
    let (ok, text) = package_cli(&other, &other_store, &import);
    assert!(!ok && text.contains("no member group students"), "{text}");
    assert!(!other_store.join("members").join(id).exists());
    admin_call(&other, "PUT", "/api/admin/member-groups", Some(named)).await;
    let (ok, text) = package_cli(&other, &other_store, &import);
    assert!(ok, "{text}");
    assert!(closed.exists() && !other_store.join(id).exists());
    assert_eq!(
        std::fs::read(other_store.join("members").join(id)).unwrap(),
        PDF
    );
}

#[tokio::test]
async fn versions_that_are_all_for_everyone_show_only_the_first() {
    let app = headless_setup().await;
    let id = create_test_page(&app, "/pay").await.id.to_string();
    publish_changed(&app, &id, |page| {
        page["components"] = json!([
            {"id":"new", "type_id":"text", "region":"main", "version_of":"old", "fields":{"title":"Word-new", "body":""}},
            {"id":"old", "type_id":"text", "region":"main", "fields":{"title":"Word-old", "body":""}},
        ]);
    })
    .await;
    // The draft is still whole and for everyone.
    let page = find_page(&app, &id).await;
    assert_eq!(
        (page.components.len(), json!(page.audience)),
        (2, json!("public"))
    );
    let headless = "/api/headless/content?slug=/pay";
    for body in [
        app_reads(&app, headless).await.1.to_string(),
        app_reads(&app, &format!("{headless}&audience=members"))
            .await
            .1
            .to_string(),
        visitor_gets(&app, "/api/content?slug=/pay").await.1,
    ] {
        assert!(body.contains("Word-new"), "{body}");
        assert!(
            !body.contains("Word-old") && !body.contains("version_of"),
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_package_that_does_not_say_who_sees_a_component_opens_nothing() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let id = create_test_page(&app, "/pay").await.id.to_string();
    let url = format!("/api/admin/pages/{id}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["components"] = json!([
        {"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "version_of":"g", "fields":{"title":"M", "body":""}},
        {"id":"g", "type_id":"text", "region":"main", "fields":{"title":"G", "body":""}},
    ]);
    admin_call(&app, "PUT", &url, Some(page)).await;
    let exported = export_package(&app, "/pay").await;
    let entry = |name: &str| {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&exported)).unwrap();
        let value: Value = serde_yaml_ng::from_reader(archive.by_name(name).unwrap()).unwrap();
        value
    };
    let name = format!("pages/{id}.yaml");
    let said = entry(&name);
    // Null says "everyone", which a missing key does not.
    let components = &said["data"]["components"];
    assert_eq!(components[0]["shown_to"], "members");
    assert_eq!(components[1].get("shown_to"), Some(&Value::Null));
    let package = |title: &str, shown_to: Option<Value>| {
        let mut value = said.clone();
        value["data"]["title"] = title.into();
        for component in value["data"]["components"].as_array_mut().unwrap() {
            let component = component.as_object_mut().unwrap();
            component.remove("shown_to");
            component.remove("version_of");
            component.extend(shown_to.clone().map(|to| ("shown_to".to_owned(), to)));
        }
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(&name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut zip,
            serde_yaml_ng::to_string(&value).unwrap().as_bytes(),
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    };
    let install = async |body: Vec<u8>| {
        let answer = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, body).await;
        assert_eq!(answer.status(), StatusCode::OK);
    };
    let kept = async |title: &str| {
        let page = admin_call(&app, "GET", &url, None).await;
        assert_eq!(page["title"], title);
        assert_eq!(page["components"][0]["shown_to"], "members", "{title}");
        assert_eq!(page["components"][0]["version_of"], "g", "{title}");
    };
    install(package("Browser", None)).await;
    kept("Browser").await;
    let file = dir.path().join("site.zip");
    for (title, more) in [("Forced", &["--force"][..]), ("Later", &[])] {
        std::fs::write(&file, package(title, None)).unwrap();
        let args = [&["import", file.to_str().unwrap(), "--apply"], more].concat();
        let (ok, text) = package_cli(&app, &store, &args);
        assert!(ok, "{text}");
        kept(title).await;
    }
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    install(package("Trashed", None)).await;
    kept("Trashed").await;
    install(package("Opened", Some(Value::Null))).await;
    let page = admin_call(&app, "GET", &url, None).await;
    assert_eq!(page["components"][0].get("shown_to"), None);
}

/// Closing counts at once and nobody reviews it, so editors can do only that.
#[tokio::test]
async fn editors_close_pdfs_but_do_not_open_them_to_more_people() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let named = json!([{"id":"a", "name":"A"}, {"id":"b", "name":"B"}]);
    let groups = json!({"revision":0, "groups":named});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(groups)).await;
    let file: Value = read(upload(&app.app, &app.cookie, "a.pdf", PDF.to_vec()).await).await;
    let uri = format!("/api/admin/media/{}", file["id"].as_str().unwrap());
    let set = async |who: &str, audience: Value| {
        let body = json!({"audience": audience});
        call(&scoped, "PUT", &uri, Some(who), Some(&body))
            .await
            .status()
    };
    let (both, one) = (json!({"groups":["a", "b"]}), json!({"groups":["a"]}));
    for (audience, status) in [
        (json!("members"), StatusCode::OK),
        (json!("public"), StatusCode::FORBIDDEN),
        (both.clone(), StatusCode::OK),
        (json!("members"), StatusCode::FORBIDDEN),
        (one.clone(), StatusCode::OK),
        (one, StatusCode::OK),
        (both, StatusCode::FORBIDDEN),
    ] {
        assert_eq!(set("editor", audience.clone()).await, status, "{audience}");
    }
    assert_eq!(set("reviewer", json!("members")).await, StatusCode::OK);
    assert_eq!(set("admin", json!("public")).await, StatusCode::OK);

    // One request makes one change, so nobody takes a file for closed that is not.
    let both = json!({"alt":"A", "audience":"members"});
    assert_eq!(
        send(&app, "PUT", &uri, Some(&both)).await,
        StatusCode::BAD_REQUEST
    );
}

/// What a stopped server or a slow store leaves behind.
#[tokio::test]
async fn pdfs_return_to_where_their_audience_needs_them() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, app.media.clone()).unwrap();
    let mut ids = Vec::new();
    for name in ["closed.pdf", "open.pdf", "never.pdf", "edited.pdf"] {
        let file: Value = read(upload(&app.app, &app.cookie, name, PDF.to_vec()).await).await;
        ids.push(file["id"].as_str().unwrap().to_owned());
    }
    for (id, audience) in [
        (&ids[0], "members"),
        (&ids[1], "members"),
        (&ids[1], "public"),
        (&ids[3], "members"),
    ] {
        let uri = format!("/api/admin/media/{id}");
        admin_call(&app, "PUT", &uri, Some(json!({"audience":audience}))).await;
    }
    app.media
        .put(&ids[0].clone().into(), PDF.to_vec().into())
        .await
        .unwrap();
    app.media.delete(&ids[1].clone().into()).await.unwrap();
    // A server from before audiences edits the last one, and a later edit does not open it either.
    let mut db = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    db.exec_drop(
        "UPDATE media SET data=JSON_REMOVE(data,'$.audience','$.opened') WHERE id=?",
        (&ids[3],),
    )
    .unwrap();
    let uri = format!("/api/admin/media/{}", ids[3]);
    admin_call(&app, "PUT", &uri, Some(json!({"folder":"New"}))).await;
    state.place_files().await.unwrap();
    for (id, status) in ids.iter().zip([
        StatusCode::NOT_FOUND,
        StatusCode::OK,
        StatusCode::OK,
        StatusCode::NOT_FOUND,
    ]) {
        assert_eq!(
            call(
                &app.app,
                "GET",
                &format!("/media/{id}"),
                None,
                None::<&Value>
            )
            .await
            .status(),
            status
        );
    }
    // Someone who may open files decides again.
    admin_call(&app, "PUT", &uri, Some(json!({"audience":"public"}))).await;
    let again = format!("/media/{}", ids[3]);
    let again = call(&app.app, "GET", &again, None, None::<&Value>).await;
    assert_eq!(again.status(), StatusCode::OK);
    let own = format!("/api/admin/media/{}/file", ids[0]);
    let own = call(&app.app, "GET", &own, Some(&app.cookie), None::<&Value>).await;
    assert_eq!(body_bytes(own).await, PDF);
}

/// The address of a page for members must not be confirmed by asking for it.
#[tokio::test]
async fn filters_and_sorting_do_not_tell_what_an_answer_hides() {
    let app = headless_setup().await;
    let fields = json!([
        {"name":"u", "label":"U", "kind":"url", "required":false},
        {"name":"r", "label":"R", "kind":"richtext", "required":false},
    ]);
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] = fields.clone();
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    let kind = json!({"id":"tip", "name":"Tip", "description":"", "fields":fields});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let secret = create_test_page(&app, "/closed").await.id.to_string();
    publish_changed(&app, &secret, |page| page["audience"] = json!("members")).await;
    let link = |href: &str, page: Option<&str>| {
        let mut attrs = json!({"href":href});
        if let Some(page) = page {
            attrs["page"] = page.into();
        }
        json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"w","marks":[{"type":"link","attrs":attrs}]}]}]}).to_string()
    };
    for (slug, u, r) in [
        ("/a", " /closed", link("/closed", Some(&secret))),
        ("/b", "/c", link("/c", None)),
        ("/c", "/b", String::new()),
    ] {
        let id = create_test_page(&app, slug).await.id.to_string();
        let values = json!({"u":u, "r":r});
        publish_changed(&app, &id, |page| page["fields"] = values.clone()).await;
        let item = json!({"type_id":"tip", "name":slug, "fields":values});
        let id = create_id(&app, "/api/admin/items", item).await;
        let publish = format!("/api/admin/items/{id}/publish");
        admin_call(&app, "POST", &publish, Some(json!({"revision":1}))).await;
    }
    let ask = async |list: &str, query: &str| {
        let uri = format!("/api/headless/{list}?{query}");
        let (status, body) = app_reads(&app, &uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert!(!body.to_string().contains("/closed\""), "{uri}: {body}");
        let rows = if list == "query" { "pages" } else { "items" };
        let name = if list == "query" { "slug" } else { "name" };
        let rows = body[rows].as_array().unwrap().iter();
        let names: Vec<String> = rows.map(|row| row[name].as_str().unwrap().into()).collect();
        assert_eq!(body["total"], names.len());
        names
            .into_iter()
            .filter(|name| ["/a", "/b", "/c"].contains(&name.as_str()))
            .collect::<Vec<_>>()
    };
    // `{"content"` is in every rich text, so only what follows could tell two addresses apart.
    let guess = |href: &str| {
        let encoded: String =
            url::form_urlencoded::byte_serialize(link(href, Some(&secret)).as_bytes()).collect();
        format!("field.r.gte={encoded}")
    };
    for list in ["query", "items"] {
        assert_eq!(ask(list, "field.u=/b").await, ["/c"], "{list}");
        for query in [
            "field.u=/closed",
            "field.u=%20/closed",
            "field.u.gte=/closea&field.u.lt=/closez",
        ] {
            assert!(ask(list, query).await.is_empty(), "{list} {query}");
        }
        // Unset values go last, whichever way.
        assert_eq!(
            ask(list, "sort=field.u").await,
            ["/c", "/b", "/a"],
            "{list}"
        );
        assert_eq!(
            ask(list, "sort=-field.u").await,
            ["/b", "/c", "/a"],
            "{list}"
        );
        assert_eq!(
            ask(list, &guess("/closec")).await,
            ask(list, &guess("/closez")).await,
            "{list}"
        );
        // Whoever may read the page may ask for it.
        let member = format!("/api/headless/{list}?audience=members&field.u=%20/closed");
        assert_eq!(app_reads(&app, &member).await.1["total"], 1, "{list}");
    }
}

/// Moves, copies, the trash and actions on many pages write live versions and addresses too.
#[tokio::test]
async fn a_page_for_members_stays_hidden_through_moves_copies_and_the_trash() {
    let app = headless_setup().await;
    let template = create_id(
        &app,
        "/api/admin/templates",
        json!({"name":"Note", "description":"", "regions":[],
            "fields":[{"name":"body", "label":"Body", "kind":"richtext", "required":false}]}),
    )
    .await;
    let new = |title: &str, slug: &str| json!({"title":title, "slug":slug, "template_id":template});
    let club = create_id(&app, "/api/admin/pages", new("Secret club", "/club")).await;
    let url = format!("/api/admin/pages/{club}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = json!("members");
    admin_call(&app, "PUT", &url, Some(page)).await;
    let deal = create_id(&app, "/api/admin/pages", new("Secret deal", "/club/deal")).await;
    let about = create_id(&app, "/api/admin/pages", new("About", "/about")).await;
    // The link names the page, so it keeps an address of long ago in the stored text.
    publish_changed(&app, &about, |page| {
        page["fields"]["body"] = json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[
                {"type":"link", "attrs":{"href":"/long-ago/club", "page":deal}}]}]}]})
        .to_string()
        .into();
    })
    .await;

    let ids = format!("/api/headless/query?id={club}&id={deal}");
    let hidden = async |after: &str, addresses: &[&str]| {
        for address in addresses {
            for uri in ["/api/content", "/api/headless/content"] {
                let uri = format!("{uri}?slug={address}");
                let (status, body) = app_reads(&app, &uri).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{after}: {uri}");
                assert_eq!(body["moved_to"], Value::Null, "{after}: {uri}");
            }
            let (status, body) = visitor_gets(&app, address).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{after}: {address}: {body}");
        }
        for uri in [
            "/sitemap.xml",
            "/api/content?slug=/about",
            "/api/headless/content?slug=/about",
            "/api/headless/pages",
            "/api/headless/query",
            &ids,
        ] {
            let response = key_call(&app.app, "GET", uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{after}: {uri}");
            let body = String::from_utf8(body_bytes(response).await).unwrap();
            let body = body.to_lowercase();
            assert!(
                !body.contains("secret") && !body.contains("club"),
                "{after}: {uri}: {body}"
            );
        }
    };
    let member_page = async |address: &str| {
        let uri = format!("/api/headless/content?slug={address}&audience=members");
        app_reads(&app, &uri).await.1
    };
    let publish_both = async |ids: [&str; 2]| {
        let pages = [find_page(&app, ids[0]).await, find_page(&app, ids[1]).await];
        for page in &pages {
            assert_eq!(json!(page.audience), "members", "{}", page.slug);
        }
        let (status, body) =
            batch(&app, json!({"action":"publish"}), &[&pages[0], &pages[1]]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };

    publish_both([&club, &deal]).await;
    hidden("published together", &["/club", "/club/deal"]).await;
    assert_eq!(
        member_page("/club/deal").await["page"]["title"],
        "Secret deal"
    );
    let (_, found) = app_reads(&app, &format!("{ids}&audience=members")).await;
    assert_eq!(found["total"], 2);

    // A move that goes live at once. Only an app that asks for members hears the new address.
    let section = find_page(&app, &club).await;
    let (status, body) = move_section(&app, &section, "/inner/club", true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut addresses = vec!["/club", "/club/deal", "/inner/club", "/inner/club/deal"];
    hidden("moved live", &addresses).await;
    assert_eq!(
        member_page("/club/deal").await["moved_to"],
        "/inner/club/deal"
    );

    // A move of the drafts keeps the live address as an alias for when they are published.
    let section = find_page(&app, &club).await;
    let (status, body) = batch(
        &app,
        json!({"action":"move", "parent":"/vault"}),
        &[&section],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    addresses.extend(["/vault/club", "/vault/club/deal"]);
    hidden("moved drafts", &addresses).await;
    publish_both([&club, &deal]).await;
    hidden("published the move", &addresses).await;
    assert_eq!(
        member_page("/inner/club/deal").await["moved_to"],
        "/vault/club/deal"
    );

    // Another page that names it still counts as one that points at it.
    let club_link = create_id(&app, "/api/admin/pages", new("Secret list", "/vault/list")).await;
    publish_changed(&app, &club_link, |page| {
        assert_eq!(page["audience"], "public", "nothing is above /vault/list");
        page["audience"] = json!("members");
        page["fields"]["body"] = json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Deal", "marks":[
                {"type":"link", "attrs":{"href":"/vault/club/deal"}}]}]}]})
        .to_string()
        .into();
    })
    .await;
    let list_url = format!("/api/admin/pages/{club_link}");
    let mut draft = admin_call(&app, "GET", &list_url, None).await;
    draft["fields"] = json!({});
    admin_call(&app, "PUT", &list_url, Some(draft)).await;
    let plan = format!("/api/admin/pages/{club}/move?to=/elsewhere");
    let plan = admin_call(&app, "GET", &plan, None).await;
    let pointing: Vec<_> = plan["dependents"].as_array().unwrap().iter().collect();
    assert!(
        pointing.iter().any(|page| page["id"] == club_link),
        "{plan}"
    );

    // Copies are for members too.
    let input = json!({"title":"Secret copy", "slug":"/copy", "descendants":true});
    let copy = create_id(&app, &format!("/api/admin/pages/{club}/duplicate"), input).await;
    let pages = bootstrap(&app).await.pages;
    let below = pages.iter().find(|page| page.slug == "/copy/deal").unwrap();
    publish_both([&copy, below.id.as_str()]).await;
    addresses.extend(["/copy", "/copy/deal"]);
    hidden("copied", &addresses).await;

    // Deleted, listed in the trash with its audience, and back as a draft for members.
    let section = find_page(&app, &club).await;
    let (status, body) = batch(&app, json!({"action":"delete"}), &[&section]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    hidden("deleted", &addresses).await;
    assert_eq!(member_page("/vault/club").await["page"], Value::Null);
    let trash = admin_call(&app, "GET", "/api/admin/trash", None).await;
    let trashed = trash["pages"].as_array().unwrap();
    assert_eq!(trashed.len(), 2);
    assert!(trashed.iter().all(|page| page["audience"] == "members"));
    let restore = format!("/api/admin/trash/pages/{club}/restore");
    let (status, body) = ask(&app, "POST", &restore, json!({"descendants":true})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    publish_both([&club, &deal]).await;
    hidden("restored", &addresses).await;
    assert_eq!(
        member_page("/vault/club").await["page"]["title"],
        "Secret club"
    );
}

#[tokio::test]
async fn no_client_makes_a_page_for_members_public_without_saying_so() {
    let app = mcp_setup().await;
    let club = create_test_page(&app, "/club").await;
    let url = format!("/api/admin/pages/{}", club.id);
    let mut page = json!(club);
    page["audience"] = json!("members");
    page = admin_call(&app, "PUT", &url, Some(page)).await;
    // A client from before audiences sends the page back without one.
    page.as_object_mut().unwrap().remove("audience");
    page = admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(page["audience"], "members");
    let token = agent_token(&app, &app.cookie, true).await;
    page.as_object_mut().unwrap().remove("audience");
    let saved = tool(&app, &token, "save_page", page.clone()).await.unwrap();
    assert_eq!(saved["audience"], "members");
    page["audience"] = json!("everyone");
    assert_eq!(
        send(&app, "PUT", &url, Some(&page)).await,
        StatusCode::BAD_REQUEST
    );

    // A new page starts with the audience of the nearest page above it.
    for (slug, audience) in [
        ("/club/offers", "members"),
        ("/club/2027/january", "members"),
        ("/clubs", "public"),
    ] {
        assert_eq!(
            json!(create_test_page(&app, slug).await.audience),
            audience,
            "{slug}"
        );
    }

    // The audience travels in a package.
    let package = export_package(&app, "/club").await;
    let other = setup().await;
    let response = raw_call(
        &other.app,
        "POST",
        "/api/admin/package",
        &other.cookie,
        package,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json!(find_page(&other, club.id.as_str()).await.audience),
        "members"
    );

    // Without one, as in a package from before audiences, a page keeps what it has, and a new
    // page starts as one made in the editor does.
    let new_id = "0b9e6a6e-6f0c-4c58-9d0e-3f7a7f0b6d11";
    let stripped = repack(&export_package(&app, "/").await, |files| {
        let mut new_page = None;
        for (name, file) in files
            .iter_mut()
            .filter(|(name, _)| name.starts_with("pages/"))
        {
            let audience = file["data"].as_object_mut().unwrap().remove("audience");
            assert!(audience.is_some(), "{name} does not say whom it is for");
            if file["data"]["slug"] == "/club" {
                let mut copy = file.clone();
                copy["data"]["id"] = json!(new_id);
                copy["data"]["slug"] = json!("/club/new");
                new_page = Some(copy);
                file["data"]["title"] = json!("Club, renamed");
            }
        }
        files.insert(format!("pages/{new_id}.yaml"), new_page.unwrap());
    });
    for target in [&app, &other, &setup().await] {
        let uri = "/api/admin/package";
        let response = raw_call(&target.app, "POST", uri, &target.cookie, stripped.clone()).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    for (target, id, audience) in [
        (&app, club.id.as_str(), "members"),
        (&app, new_id, "members"),
        (&app, "home", "public"),
        (&other, club.id.as_str(), "members"),
        (&other, new_id, "members"),
    ] {
        let page = find_page(target, id).await;
        assert_eq!(json!(page.audience), audience, "{}", page.slug);
    }
    assert_eq!(
        find_page(&app, club.id.as_str()).await.title,
        "Club, renamed"
    );

    // Nor does a page that comes back from such a package while it is in the trash.
    let page = find_page(&app, new_id).await;
    let (status, body) = batch(&app, json!({"action":"move", "parent":"/"}), &[&page]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let moved = export_package(&app, "/new").await;
    let moved = repack(&moved, |files| {
        for file in files.values_mut() {
            file["data"].as_object_mut().unwrap().remove("audience");
        }
    });
    let url = format!("/api/admin/pages/{new_id}");
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, moved).await;
    assert_eq!(response.status(), StatusCode::OK);
    let back = find_page(&app, new_id).await;
    assert_eq!(
        (back.slug.as_str(), json!(back.audience)),
        ("/new", json!("members"))
    );
}

/// The statements are those of a server from before audiences.
#[tokio::test]
async fn an_older_server_can_neither_show_nor_open_a_page_for_members() {
    let app = headless_setup().await;
    let secret = create_test_page(&app, "/secret").await.id.to_string();
    let publish = format!("/api/admin/pages/{secret}/publish");
    publish_changed(&app, &secret, |_| {}).await;
    publish_changed(&app, &secret, |page| page["audience"] = json!("members")).await;
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();

    // It finds no live page, whether by path, in the sitemap or by an old address.
    let live: Option<i64> = old_server
        .exec_first("SELECT 1 FROM snapshots WHERE page_id=?", (&secret,))
        .unwrap();
    assert_eq!(live, None);

    // It writes back a page without its audience. The setting stays.
    let without = "UPDATE pages SET slug=slug,data=JSON_REMOVE(data,'$.audience') WHERE id=?";
    old_server.exec_drop(without, (&secret,)).unwrap();
    let stored = find_page(&app, &secret).await;
    assert_eq!(json!(stored.audience), "members");

    // It cannot publish the page, by hand or on schedule.
    let mut content: Value = {
        let uri = "/api/headless/content?slug=/secret&audience=members";
        app_reads(&app, uri).await.1
    };
    content["page"].as_object_mut().unwrap().remove("audience");
    let insert = "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by) VALUES(?,'/secret',?,NULL,NULL)";
    let refused = old_server.exec_drop(insert, (&secret, content.to_string()));
    assert!(refused.unwrap_err().to_string().contains("not_for_members"));

    // Its trash would forget the audience, so it cannot delete the page. It does not see one
    // that this version deleted.
    let refused = old_server.exec_drop("DELETE FROM pages WHERE id=?", (&secret,));
    assert!(refused.unwrap_err().to_string().contains("member_pages"));
    let gone = create_test_page(&app, "/secret/gone").await;
    let gone_url = format!("/api/admin/pages/{}", gone.id);
    assert_eq!(
        send(&app, "DELETE", &gone_url, None).await,
        StatusCode::NO_CONTENT
    );
    let listed: Option<i64> = old_server
        .query_first("SELECT 1 FROM trash WHERE kind='page'")
        .unwrap();
    assert_eq!(listed, None);

    // What it scheduled goes live for members once this version runs again.
    old_server
        .exec_drop(
            "REPLACE INTO scheduled_publications(page_id,publish_at,unpublish_at,revision,scheduled_by,error,data) VALUES(?,1,NULL,?,'admin',NULL,?)",
            (&secret, stored.revision, content.to_string()),
        )
        .unwrap();
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    assert_eq!(state.publish_due().await, Ok(1));
    assert_eq!(
        bootstrap(&app).await.live_for_members,
        std::slice::from_ref(&secret)
    );
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::NOT_FOUND
    );

    // A draft that is for everyone again is open to it. Its publication replaces the one for
    // members when this version starts.
    let url = format!("/api/admin/pages/{secret}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = json!("public");
    let page = admin_call(&app, "PUT", &url, Some(page)).await;
    old_server
        .exec_drop(insert, (&secret, content.to_string()))
        .unwrap();
    drop(AppState::open(&app.db.url, None, false, memory()).unwrap());
    let (_, listed) = app_reads(&app, "/api/headless/pages?audience=members").await;
    let listed: Vec<&Value> = listed.as_array().unwrap().iter().collect();
    let found: Vec<_> = listed
        .iter()
        .filter(|page| page["slug"] == "/secret")
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["audience"], "public");

    // This version can close a page that the older one published, and publish it later.
    let mut page = page;
    page["audience"] = json!("members");
    let page = admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::OK
    );
    admin_call(
        &app,
        "POST",
        &publish,
        Some(json!({"revision": page["revision"]})),
    )
    .await;
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::NOT_FOUND
    );
}

/// The older server's site shows what guests see, and it cannot put the rest there.
#[tokio::test]
async fn an_older_server_shows_only_what_guests_see_of_a_page_with_versions() {
    let app = headless_setup().await;
    let id = create_test_page(&app, "/pay").await.id.to_string();
    publish_changed(&app, &id, |page| {
        page["components"] = json!([
            {"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "version_of":"g",
                "fields":{"title":"For-members", "body":""}},
            {"id":"g", "type_id":"text", "region":"main", "fields":{"title":"For-guests", "body":""}},
        ]);
    })
    .await;
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let live: String = old_server
        .exec_first("SELECT data FROM snapshots WHERE page_id=?", (&id,))
        .unwrap()
        .unwrap();
    assert!(
        live.contains("For-guests") && !live.contains("For-members"),
        "{live}"
    );
    let publish = "UPDATE snapshots SET older_server=DEFAULT WHERE page_id=?";
    let refused = old_server.exec_drop(publish, (&id,));
    assert!(refused.unwrap_err().to_string().contains("not_for_members"));
    let refused = old_server.exec_drop("DELETE FROM pages WHERE id=?", (&id,));
    assert!(refused.unwrap_err().to_string().contains("member_pages"));

    // A server that knows pages for members but no versions does not list it in the trash.
    let trashed = create_test_page(&app, "/pay/trashed").await.id.to_string();
    let url = format!("/api/admin/pages/{trashed}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["components"] = json!([{"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "fields":{"title":"M", "body":""}}]);
    admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    let listed: Option<i64> = old_server
        .query_first("SELECT 1 FROM trash WHERE kind IN ('page','members')")
        .unwrap();
    assert_eq!(listed, None);

    // It writes back a draft without saying who sees what. Until someone looks at it, the page
    // is for members rather than all of it for everyone.
    let mut draft = serde_json::to_value(find_page(&app, &id).await).unwrap();
    for component in draft["components"].as_array_mut().unwrap() {
        component.as_object_mut().unwrap().remove("shown_to");
        component.as_object_mut().unwrap().remove("version_of");
    }
    old_server
        .exec_drop(
            "UPDATE pages SET data=? WHERE id=?",
            (draft.to_string(), &id),
        )
        .unwrap();
    assert_eq!(json!(find_page(&app, &id).await.audience), "members");
}

#[tokio::test]
async fn site_language_is_configurable() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<html lang=\"en\"><head><title>x</title></head></html>",
    )
    .unwrap();
    let state = AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap();
    assert!(state.clone().with_language("da\" onload=\"x").is_err());
    let app = router(state.with_language("da").unwrap(), dir.path());
    let html = String::from_utf8(
        body_bytes(call(&app, "GET", "/missing", None, None::<&Value>).await).await,
    )
    .unwrap();
    assert!(html.starts_with("<html lang=\"da\">"), "{html}");
}

#[tokio::test]
async fn history_records_every_publication_and_review_and_restores_through_the_draft() {
    let app = setup().await;
    members(&app).await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let page_url = format!("/api/admin/pages/{}", page.id);
    let history_url = format!("{page_url}/history");
    let publish = |revision: i64| {
        let app = &app;
        let url = format!("{page_url}/publish");
        async move {
            let response = call(
                &app.app,
                "POST",
                &url,
                Some(&app.cookie),
                Some(&json!({"revision": revision})),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Page>(response).await
        }
    };
    let save = |page: Page, who: &'static str| {
        let (scoped, url) = (&scoped, &page_url);
        async move { read::<Page>(call(scoped, "PUT", url, Some(who), Some(&page)).await).await }
    };
    let original_title = page.title.clone();
    page = publish(page.revision).await;
    page.title = "Mistaken copy".into();
    page = save(page, "admin").await;
    page = publish(page.revision).await;

    // Review: changes requested, resubmitted, then approved and published.
    page.title = "Reviewed copy".into();
    page = save(page, "editor").await;
    let submit = || {
        let (scoped, url, revision) = (&scoped, format!("{page_url}/submit"), page.revision);
        async move {
            read::<Value>(
                call(
                    scoped,
                    "POST",
                    &url,
                    Some("editor"),
                    Some(&json!({"revision": revision, "message": " New figures\n"})),
                )
                .await,
            )
            .await
        }
    };
    let decide = |review: Value, approve: bool, feedback: &'static str| {
        let (scoped, url) = (&scoped, format!("/api/admin/reviews/{}", page.id));
        async move {
            assert_eq!(review["message"], "New figures");
            let response = call(scoped, "POST", &url, Some("reviewer"), Some(&json!({"revision": review["content"]["page"]["revision"], "submission_id": review["submission_id"], "approve": approve, "feedback": feedback}))).await;
            assert_eq!(response.status(), StatusCode::OK);
        }
    };
    decide(submit().await, false, "Tighten the intro").await;
    decide(submit().await, true, "").await;

    // Scheduled publication is recorded as the member who scheduled it.
    let publish_at = unix_now() + 2;
    let scheduled = call(
        &app.app,
        "PUT",
        &format!("{page_url}/schedule"),
        Some(&app.cookie),
        Some(&json!({"revision": page.revision, "publish_at": publish_at})),
    )
    .await;
    assert_eq!(scheduled.status(), StatusCode::OK);
    wait_until(publish_at).await;
    assert_eq!(state.publish_due().await, Ok(1));

    let history: Vec<Value> =
        read(call(&scoped, "GET", &history_url, Some("editor"), None::<&Value>).await).await;
    let summary: Vec<(&str, i64, &str, &str, &str)> = history
        .iter()
        .map(|e| {
            (
                e["event"].as_str().unwrap(),
                e["revision"].as_i64().unwrap(),
                e["by"].as_str().unwrap(),
                e["via"].as_str().unwrap_or(""),
                match e["event"].as_str().unwrap() {
                    "submitted" => e["message"].as_str().unwrap(),
                    _ => e["feedback"].as_str().unwrap(),
                },
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("published", 3, "admin", "schedule", ""),
            ("published", 3, "reviewer", "review", ""),
            ("approved", 3, "reviewer", "", ""),
            ("submitted", 3, "editor", "", "New figures"),
            ("changes_requested", 3, "reviewer", "", "Tighten the intro"),
            ("submitted", 3, "editor", "", "New figures"),
            ("published", 2, "admin", "publish", ""),
            ("published", 1, "admin", "publish", ""),
        ]
    );
    assert!(history.iter().all(|e| e["at"].as_i64().unwrap() > 0));

    // The first version keeps the copy it published, not the current draft's.
    let first = history.last().unwrap()["id"].as_i64().unwrap();
    let version: Value = read(
        call(
            &scoped,
            "GET",
            &format!("{history_url}/{first}"),
            Some("editor"),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(version["content"]["page"]["title"], original_title.as_str());
    assert_eq!(version["content"]["page"]["revision"], 1);
    let submission = history[3]["id"].as_i64().unwrap();
    for (entry, status) in [
        (submission.to_string(), StatusCode::NOT_FOUND),
        ("999999".into(), StatusCode::NOT_FOUND),
        ("abc".into(), StatusCode::NOT_FOUND),
    ] {
        let uri = format!("{history_url}/{entry}");
        assert_eq!(
            call(&scoped, "GET", &uri, Some("editor"), None::<&Value>)
                .await
                .status(),
            status,
            "{entry}"
        );
    }

    // Restore goes through a normal draft save and publication.
    let old: Page = serde_json::from_value(version["content"]["page"].clone()).unwrap();
    page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == page.id)
        .unwrap();
    page.title = old.title;
    page.components = old.components;
    page = save(page, "editor").await;
    publish(page.revision).await;
    let live: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(live.page.title, original_title);

    // History follows page access, and deleting the page permanently deletes it.
    let mut private = create_test_page(&app, "/private").await;
    go_live(&app, &private).await;
    let private_url = format!("/api/admin/pages/{}/history", private.id);
    let entries = admin_call(&app, "GET", &private_url, None).await;
    let version_url = format!("{private_url}/{}", entries[0]["id"]);
    let preview_url = format!("{version_url}/preview");
    let as_editor = |method: &'static str, uri: &str| {
        let (scoped, uri) = (&scoped, uri.to_owned());
        async move { call(scoped, method, &uri, Some("editor"), None::<&Value>).await }
    };
    for (method, uri) in [
        ("GET", &private_url),
        ("GET", &version_url),
        ("POST", &preview_url),
    ] {
        let status = as_editor(method, uri).await.status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    // Once the page has moved to their section, what was published outside it stays hidden.
    private = draft(&app, &private).await;
    private.slug = "/news/private".parse().unwrap();
    let (status, _) = ask(
        &app,
        "PUT",
        &format!("/api/admin/pages/{}", private.id),
        serde_json::to_value(&private).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let listed: Value = read(as_editor("GET", &private_url).await).await;
    assert_eq!(listed, json!([]));
    for (method, uri) in [("GET", &version_url), ("POST", &preview_url)] {
        let status = as_editor(method, uri).await.status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    let response = call(
        &app.app,
        "DELETE",
        &page_url,
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let purge = page_url.replace("/admin/pages/", "/admin/trash/pages/");
    let (status, _) = ask(&app, "DELETE", &purge, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let rows: Option<i64> = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query_first(format!(
            "SELECT COUNT(*) FROM page_history WHERE page_id='{}'",
            page.id
        ))
        .unwrap();
    assert_eq!(rows, Some(0));
}

#[tokio::test]
async fn history_versions_keep_typed_fields_and_seo_resolve_links_now_and_read_legacy_rows() {
    let app = headless_setup().await;
    let response = key_call(
        &app.app,
        "PUT",
        "/api/headless/component-types/faq",
        COMPONENT_KEY,
        Some(&faq_component_type()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut homepage = template(&app, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .push("faq".parse().unwrap());
    let homepage = serde_json::to_value(&homepage).unwrap();
    let url = "/api/admin/templates/homepage";
    assert_eq!(
        send(&app, "PUT", url, Some(&homepage)).await,
        StatusCode::OK
    );
    let publish = |id: String, revision: i64| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let uri = format!("/api/admin/pages/{id}/publish");
            let body = json!({"revision": revision});
            let response = call(&app, "POST", &uri, Some(&cookie), Some(&body)).await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Value>(response).await
        }
    };
    let save = |page: Value| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let uri = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
            let response = call(&app, "PUT", &uri, Some(&cookie), Some(&page)).await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Value>(response).await
        }
    };
    let about = create_test_page(&app, "/about").await;
    publish(about.id.to_string(), about.revision).await;

    let fields = json!({"heading":"Spørgsmål", "open":true, "limit":3, "updated":"2024-02-29",
        "tone":"warm", "items":[
            {"question":"Hvad koster det?", "answer":"Intet.", "more":about.id.as_str()},
            {"question":"Hvor er I?"}]});
    let seo = json!({"title":"FAQ title", "description":"Old description", "image":null});
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let mut page = serde_json::to_value(&home).unwrap();
    page["components"].as_array_mut().unwrap().push(json!({
        "id":"faq-1", "type_id":"faq", "region":"main", "fields":fields}));
    page["seo"] = seo.clone();
    let page = save(page).await;
    let old_revision = page["revision"].as_i64().unwrap();
    let mut page = publish("home".into(), old_revision).await;

    // The linked page moves and republishes; then the home page drops its FAQ and SEO copy.
    let mut moved = serde_json::to_value(&about).unwrap();
    moved["slug"] = json!("/about-us");
    let moved = save(moved).await;
    publish(about.id.to_string(), moved["revision"].as_i64().unwrap()).await;
    page["components"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "faq-1");
    page["seo"] = json!({"title":"", "description":"New", "image":null});
    let page = save(page).await;
    publish("home".into(), page["revision"].as_i64().unwrap()).await;

    let history: Vec<Value> = read(
        call(
            &app.app,
            "GET",
            "/api/admin/pages/home/history",
            Some(&app.cookie),
            None::<&Value>,
        )
        .await,
    )
    .await;
    let entry = history
        .iter()
        .find(|e| e["event"] == "published" && e["revision"] == old_revision)
        .unwrap()
        .clone();
    let version_url = |id: i64| format!("/api/admin/pages/home/history/{id}");
    let get = |uri: String| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move { read::<Value>(call(&app, "GET", &uri, Some(&cookie), None::<&Value>).await).await }
    };
    let version = get(version_url(entry["id"].as_i64().unwrap())).await;
    let old = &version["content"]["page"];
    let faq = old["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "faq-1")
        .unwrap();
    assert_eq!(faq["fields"], fields);
    assert_eq!(old["seo"], seo);
    // Links resolve to where the target is published now, as on the live site.
    assert_eq!(
        version["content"]["links"],
        json!([{"id": about.id.as_str(), "slug": "/about-us", "title": "/about", "audience": "public"}])
    );

    // Restoring the old title, template, components and SEO saves as a valid draft.
    let mut restored = page.clone();
    for key in ["title", "template_id", "components", "seo"] {
        restored[key] = old[key].clone();
    }
    let restored = save(restored).await;
    assert_eq!(restored["seo"], seo);
    let draft = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let draft = serde_json::to_value(&draft).unwrap();
    let faq_draft = draft["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "faq-1")
        .unwrap();
    assert_eq!(faq_draft["fields"], fields);

    // A row written before SEO and page links existed: no `seo`, no `links`, string fields only.
    let mut legacy = version["content"].clone();
    legacy.as_object_mut().unwrap().remove("links");
    legacy["page"].as_object_mut().unwrap().remove("seo");
    legacy["page"]["components"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "faq-1");
    let mut legacy_entry = entry.clone();
    legacy_entry.as_object_mut().unwrap().remove("id");
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    conn.exec_drop(
        "INSERT INTO page_history(page_id,data,content) VALUES('home',?,?)",
        (legacy_entry.to_string(), legacy.to_string()),
    )
    .unwrap();
    let legacy_id: i64 = conn
        .query_first("SELECT MAX(id) FROM page_history")
        .unwrap()
        .unwrap();
    let version = get(version_url(legacy_id)).await;
    assert_eq!(
        version["content"]["page"]["seo"],
        json!({"title":"", "description":"", "image":null})
    );
    assert_eq!(version["content"]["links"], json!([]));
    assert_eq!(
        version["content"]["page"]["components"],
        legacy["page"]["components"]
    );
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

#[tokio::test]
async fn webhooks_sign_each_live_change_and_deliver_without_blocking_editors() {
    let (receiver, url) = Receiver::start().await;
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(Some(url.clone()), Some(WEBHOOK_SECRET.into()), None)
            .unwrap()
    };
    let app = setup_with(|state| state.with_webhooks(hooks())).await;
    // Another instance on the same database delivers and runs scheduled publishing.
    let worker = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_webhooks(hooks());

    // Draft saves change nothing live, so they send nothing.
    let mut home = find_page(&app, "home").await;
    home.title = "Welcome".into();
    let home: Page = serde_json::from_value(
        admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await,
    )
    .unwrap();
    assert_eq!(worker.deliver_due_webhooks().await, Ok(0));
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(json!({"revision": home.revision})),
    )
    .await;

    // While the app is slow to answer, editors keep saving and publishing.
    let held = receiver.hold.lock().await;
    let delivery = tokio::spawn({
        let worker = worker.clone();
        async move { worker.deliver_due_webhooks().await }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while receiver.arrived.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let news = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let news = create_test_page(&app, "/news").await;
        admin_call(
            &app,
            "POST",
            &format!("/api/admin/pages/{}/publish", news.id),
            Some(json!({"revision": 1})),
        )
        .await;
        news
    })
    .await
    .expect("editorial writes waited for a webhook delivery");
    drop(held);
    assert_eq!(delivery.await.unwrap(), Ok(1));
    assert_eq!(worker.deliver_due_webhooks().await, Ok(1));
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"page.published","page_id":"home","revision":home.revision,"slug":"/","paths":["/"]}),
            json!({"event":"page.published","page_id":news.id,"revision":1,"slug":"/news","paths":["/news"]}),
        ]
    );

    // A move reports the old and new paths so caches drop both.
    let mut moved = find_page(&app, news.id.as_str()).await;
    moved.slug = path("/latest");
    let moved: Page = serde_json::from_value(
        admin_call(
            &app,
            "PUT",
            &format!("/api/admin/pages/{}", news.id),
            Some(json!(moved)),
        )
        .await,
    )
    .unwrap();
    admin_call(
        &app,
        "POST",
        &format!("/api/admin/pages/{}/publish", news.id),
        Some(json!({"revision": moved.revision})),
    )
    .await;
    let component = home.components[0].id.clone();
    admin_call(
        &app,
        "POST",
        &format!("/api/admin/pages/home/components/{component}/unpublish"),
        Some(json!({"revision": home.revision})),
    )
    .await;
    for _ in 0..2 {
        admin_call(
            &app,
            "POST",
            &format!("/api/admin/pages/{}/unpublish", news.id),
            None,
        )
        .await;
    }
    assert_eq!(worker.deliver_due_webhooks().await, Ok(3));
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"page.published","page_id":news.id,"revision":moved.revision,"slug":"/latest","paths":["/latest","/news"]}),
            json!({"event":"component.unpublished","page_id":"home","revision":home.revision + 1,"slug":"/","paths":["/"],"component_id":component}),
            json!({"event":"page.unpublished","page_id":news.id,"revision":null,"slug":null,"paths":["/latest","/news"]}),
        ]
    );

    // Scheduled publication reports from whichever instance publishes it.
    let home = find_page(&app, "home").await;
    assert_eq!(home.title, "Welcome");
    let publish_at = unix_now() + 1;
    admin_call(
        &app,
        "PUT",
        "/api/admin/pages/home/schedule",
        Some(json!({"revision": home.revision, "publish_at": publish_at})),
    )
    .await;
    wait_until(publish_at).await;
    assert_eq!(worker.publish_due().await, Ok(1));
    assert_eq!(worker.deliver_due_webhooks().await, Ok(1));
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"page.published","page_id":"home","revision":home.revision,"slug":"/","paths":["/"]})
        ]
    );

    // A failure stays in the admin's delivery log and is retried later.
    receiver
        .status
        .store(500, std::sync::atomic::Ordering::SeqCst);
    admin_call(
        &app,
        "POST",
        &format!("/api/admin/pages/{}/publish", news.id),
        Some(json!({"revision": moved.revision})),
    )
    .await;
    assert_eq!(worker.deliver_due_webhooks().await, Ok(0));
    receiver.take();
    let log: baddiecore::webhooks::DeliveryLog =
        serde_json::from_value(admin_call(&app, "GET", "/api/admin/webhooks", None).await).unwrap();
    assert_eq!(
        log.url.as_deref(),
        Some(url.strip_suffix("?app=test").unwrap())
    );
    assert_eq!(log.deliveries.len(), 7);
    let failed = &log.deliveries[0];
    assert_eq!(
        (
            failed.attempts,
            failed.error.as_deref(),
            failed.delivered_at
        ),
        (1, Some("HTTP 500"), None)
    );
    assert!(failed.next_attempt_at.unwrap() >= unix_now() + 25);
    assert!(
        log.deliveries[1..]
            .iter()
            .all(|d| d.delivered_at.is_some() && d.error.is_none() && d.next_attempt_at.is_none())
    );
    // The page's own editor learns the same, and other pages' deliveries stay theirs.
    let news_delivery = format!("/api/admin/pages/{}/delivery", news.id);
    let known = admin_call(&app, "GET", &news_delivery, None).await;
    assert_eq!(known["enabled"], true);
    assert_eq!(known["delivery"]["error"], "HTTP 500");
    assert_eq!(known["delivery"]["payload"]["revision"], moved.revision);
    let other = admin_call(&app, "GET", "/api/admin/pages/home/delivery", None).await;
    assert_eq!(other["delivery"]["payload"]["page_id"], "home");
    assert!(other["delivery"]["delivered_at"].is_i64());
    // Not due yet, so nothing is sent.
    assert_eq!(worker.deliver_due_webhooks().await, Ok(0));
    assert!(receiver.take().is_empty());
    Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query_drop(
            "UPDATE webhook_deliveries SET next_attempt_at=0, attempts=200 WHERE error IS NOT NULL",
        )
        .unwrap();
    // After hours of failures the app is still told, and soon after it is back.
    assert_eq!(worker.deliver_due_webhooks().await, Ok(0));
    receiver.take();
    let log: baddiecore::webhooks::DeliveryLog =
        serde_json::from_value(admin_call(&app, "GET", "/api/admin/webhooks", None).await).unwrap();
    let next = log.deliveries[0].next_attempt_at.expect("gave up");
    assert!(next <= unix_now() + 600);
    Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query_drop("UPDATE webhook_deliveries SET next_attempt_at=0 WHERE error IS NOT NULL")
        .unwrap();
    receiver
        .status
        .store(0, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(worker.deliver_due_webhooks().await, Ok(1));
    assert_eq!(receiver.take().len(), 1);
    let log: baddiecore::webhooks::DeliveryLog =
        serde_json::from_value(admin_call(&app, "GET", "/api/admin/webhooks", None).await).unwrap();
    let retried = &log.deliveries[0];
    assert_eq!(retried.payload.id, failed.payload.id);
    assert_eq!(
        (
            retried.attempts,
            retried.error.as_deref(),
            retried.next_attempt_at
        ),
        (202, None, None)
    );

    members(&app).await;
    // Neither the log nor a page outside their paths is open to an editor.
    for uri in ["/api/admin/webhooks", "/api/admin/pages/home/delivery"] {
        let response = call(
            &member_app(&app),
            "GET",
            uri,
            Some("editor"),
            None::<&Value>,
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }
}

#[tokio::test]
async fn webhooks_are_off_without_configuration() {
    let app = setup().await;
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(json!({"revision": 1})),
    )
    .await;
    let log: Value = admin_call(&app, "GET", "/api/admin/webhooks", None).await;
    assert_eq!(
        log,
        json!({"url": null, "review_url": null, "deliveries": []})
    );
    let page = admin_call(&app, "GET", "/api/admin/pages/home/delivery", None).await;
    assert_eq!(page, json!({"enabled": false, "delivery": null}));
}

#[tokio::test]
async fn people_hear_about_reviews_at_their_own_address_while_the_site_is_down() {
    let (site, site_url) = Receiver::start().await;
    let (chat, chat_url) = Receiver::start().await;
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(
            Some(site_url.clone()),
            Some(WEBHOOK_SECRET.into()),
            Some(chat_url.clone()),
        )
        .unwrap()
    };
    let app = setup().await;
    members(&app).await;
    let scoped = member_app_with(&app, |state| state.with_webhooks(hooks()));
    let worker = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_webhooks(hooks());
    let page = create_test_page(&app, "/news/hours").await;
    let post = |member: &'static str, uri: String, body: Value| {
        let scoped = &scoped;
        async move {
            let response = call(scoped, "POST", &uri, Some(member), Some(&body)).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let submit = format!("/api/admin/pages/{}/submit", page.id);
    let decide = format!("/api/admin/reviews/{}", page.id);
    let decision = |review: &Value, approve: bool, feedback: &str| json!({"revision": 1, "submission_id": review["submission_id"], "approve": approve, "feedback": feedback});
    site.status.store(500, std::sync::atomic::Ordering::SeqCst);

    let long = "å".repeat(30_000);
    let first = post(
        "editor",
        submit.clone(),
        json!({"revision": 1, "message": long}),
    )
    .await;
    post(
        "reviewer",
        decide.clone(),
        decision(&first, false, "Add Sunday"),
    )
    .await;
    let second = post("editor", submit.clone(), json!({"revision": 1})).await;
    post("reviewer", decide.clone(), decision(&second, true, "")).await;
    let later = unix_now() + 5000;
    let third = post(
        "reviewer",
        submit,
        json!({"revision": 1, "publish_at": later}),
    )
    .await;
    post("reviewer", decide, decision(&third, true, "")).await;

    // Whoever knows a chat's whole address can post there.
    let log: Value = read(
        call(
            &scoped,
            "GET",
            "/api/admin/webhooks",
            Some("admin"),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(log["review_url"], chat_url.split("/hook").next().unwrap());

    // The site hears only that the page went live, and its failure holds nothing else back.
    assert_eq!(worker.deliver_due_webhooks().await, Ok(6));
    let events: Vec<Value> = site
        .take()
        .into_iter()
        .map(|e| e["event"].clone())
        .collect();
    assert_eq!(events, ["page.published"]);
    let told = chat.take();
    let title = page.title.as_str();
    let summary: Vec<(&str, &str)> = told
        .iter()
        .map(|e| (e["event"].as_str().unwrap(), e["text"].as_str().unwrap()))
        .collect();
    assert_eq!(
        summary[1..],
        [
            (
                "review.changes_requested",
                format!("Reviewer asked for changes to “{title}” from Editor.\nAdd Sunday")
                    .as_str()
            ),
            (
                "review.submitted",
                &format!("Editor submitted “{title}” for review.")
            ),
            (
                "review.approved",
                &format!("Reviewer approved “{title}” from Editor. It is live now.")
            ),
            (
                "review.submitted",
                &format!("Reviewer submitted “{title}” for review.")
            ),
            (
                "review.approved",
                &format!(
                    "Reviewer approved “{title}”. It goes live at the time that was asked for."
                )
            ),
        ]
    );
    assert_eq!(
        (
            &told[1]["page_id"],
            &told[1]["slug"],
            &told[1]["by"],
            &told[1]["submitted_by"],
            &told[1]["message"],
            &told[1]["paths"],
            &told[5]["publish_at"]
        ),
        (
            &json!(page.id),
            &json!("/news/hours"),
            &json!("reviewer"),
            &json!("editor"),
            &json!("Add Sunday"),
            &json!([]),
            &json!(later)
        )
    );
    // Teams takes the body as it is, up to 28 KB.
    assert_eq!(told[0]["type"], "message");
    let card = &told[0]["attachments"][0]["content"];
    assert_eq!(
        card["body"][0]["text"],
        format!("Editor submitted “{title}” for review.")
    );
    assert!(told[0].to_string().len() < 20_000);

    let log: baddiecore::webhooks::DeliveryLog =
        serde_json::from_value(admin_call(&app, "GET", "/api/admin/webhooks", None).await).unwrap();
    assert_eq!(log.deliveries.len(), 7);
    // The page editor asks whether the site knows, which news of a review says nothing about.
    let uri = format!("/api/admin/pages/{}/delivery", page.id);
    let latest = admin_call(&app, "GET", &uri, None).await;
    assert_eq!(
        latest["delivery"]["payload"]["event"], "page.published",
        "{latest}"
    );
}

#[tokio::test]
async fn activity_changes_with_reviews_and_publications_but_not_with_drafts() {
    let app = setup().await;
    let activity = || admin_call(&app, "GET", "/api/admin/activity", None);
    let start = activity().await;
    let mut home = find_page(&app, "home").await;
    home.title = "Welcome".into();
    admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await;
    assert_eq!(activity().await, start);
    let submission = json!({"revision": home.revision + 1});
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/submit",
        Some(submission),
    )
    .await;
    assert_ne!(activity().await, start);
}

#[tokio::test]
async fn preview_tokens_let_the_app_read_one_current_draft() {
    let keys =
        baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), Some(COMPONENT_KEY.into()))
            .unwrap()
            .with_preview_url(Some("https://app.example/api/preview?mode=draft".into()))
            .unwrap();
    let app = setup_with(|state| state.with_headless_keys(keys)).await;
    assert!(bootstrap(&app).await.app_preview);
    let mut home = find_page(&app, "home").await;
    home.title = "Unpublished title".into();
    home.components[1].hidden = true;
    let hidden = home.components[1].id.clone();
    admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await;

    let link = admin_call(&app, "POST", "/api/admin/pages/home/preview", None).await;
    let expires_at = link["expires_at"].as_i64().unwrap();
    assert!((expires_at - unix_now() - 3600).abs() < 5);
    let token = link["token"].as_str().unwrap();
    let url = url::Url::parse(link["url"].as_str().unwrap()).unwrap();
    assert_eq!(
        (url.origin().ascii_serialization(), url.path()),
        ("https://app.example".into(), "/api/preview")
    );
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    assert_eq!(
        query,
        [
            ("mode".into(), "draft".into()),
            ("token".into(), token.into()),
            ("slug".into(), "/".into())
        ]
    );

    let uri = |token: &str| {
        format!(
            "/api/headless/preview?token={}",
            url::form_urlencoded::byte_serialize(token.as_bytes()).collect::<String>()
        )
    };
    let response = key_call(&app.app, "GET", &uri(token), CONTENT_KEY, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let preview: Content = read(response).await;
    assert_eq!(preview.page.title, "Unpublished title");
    assert_eq!(preview.page.published_revision, None);
    assert!(!preview.page.components.is_empty());
    assert!(preview.page.components.iter().all(|b| b.id != hidden));
    assert_eq!(preview.template.id, "homepage");
    // The draft is still not live.
    let response = key_call(
        &app.app,
        "GET",
        "/api/headless/content?slug=/",
        CONTENT_KEY,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Later saves show up under the same token.
    let mut home = find_page(&app, "home").await;
    home.title = "Second draft".into();
    admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await;
    let preview: Content =
        read(key_call(&app.app, "GET", &uri(token), CONTENT_KEY, None).await).await;
    assert_eq!(preview.page.title, "Second draft");

    // Preview is the Content publication will serve: SEO, group values, and
    // page links resolved from current publications like `/api/headless/content`.
    let about = create_test_page(&app, "/about").await;
    admin_call(
        &app,
        "POST",
        &format!("/api/admin/pages/{}/publish", about.id),
        Some(json!({"revision": 1})),
    )
    .await;
    let mut page = serde_json::to_value(find_page(&app, "home").await).unwrap();
    page["seo"] =
        json!({"title":"Draft SEO title", "description":"Draft description", "image":null});
    page["components"].as_array_mut().unwrap().push(json!({
        "id":"preview-cards", "type_id":"cards", "region":"main",
        "fields":{"title":"Cards", "cards":[{"title":"About us", "link":about.id.as_str()}]}}));
    let saved: Page =
        serde_json::from_value(admin_call(&app, "PUT", "/api/admin/pages/home", Some(page)).await)
            .unwrap();
    let preview: Value =
        read(key_call(&app.app, "GET", &uri(token), CONTENT_KEY, None).await).await;
    assert_eq!(preview["page"]["seo"]["title"], "Draft SEO title");
    assert_eq!(
        preview["links"],
        json!([{"id":about.id.as_str(), "slug":"/about", "title":"/about", "audience":"public"}])
    );
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(json!({"revision": saved.revision})),
    )
    .await;
    let live = "/api/headless/content?slug=/";
    let mut live: Value = read(key_call(&app.app, "GET", live, CONTENT_KEY, None).await).await;
    assert_eq!(live["page"]["published_revision"], saved.revision);
    live["page"]["published_revision"] = Value::Null;
    assert_eq!(preview, live);

    // The token works only with the content key, and only unchanged.
    for key in ["", COMPONENT_KEY] {
        let response = key_call(&app.app, "GET", &uri(token), key, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let (rest, signature) = token.rsplit_once('.').unwrap();
    let forged = format!("{rest}.{}", signature.chars().rev().collect::<String>());
    for bad in [forged.as_str(), "", "1.2.3"] {
        let response = key_call(&app.app, "GET", &uri(bad), CONTENT_KEY, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{bad}");
    }

    // Editors can preview only pages they may read.
    members(&app).await;
    let scoped = member_app(&app);
    let response = call(
        &scoped,
        "POST",
        "/api/admin/pages/home/preview",
        Some("editor"),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = call(
        &scoped,
        "POST",
        "/api/admin/pages/missing/preview",
        Some("editor"),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// The editor explains a preview that does not show from what the site answers the server.
#[tokio::test]
async fn a_preview_check_reports_what_the_connected_site_answers() {
    use axum::http::Uri;
    let site = |uri: Uri| async move {
        let refuse = [
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'"),
        ];
        let to = |path: &'static str| [(header::LOCATION, path)];
        assert!(uri.query().unwrap_or_default().contains("token=") || uri.path() == "/moved-here");
        match uri.path() {
            "/framed" => (StatusCode::OK, refuse).into_response(),
            "/moved" => (StatusCode::FOUND, to("/moved-here")).into_response(),
            "/login" => (StatusCode::FOUND, to("https://login.example/sso?next=x")).into_response(),
            "/moved-here" => StatusCode::OK.into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let serving = tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback(site))
            .await
            .unwrap()
    });
    let db = TestDatabase::new();
    let check = |path: &'static str| {
        let keys = baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), None)
            .unwrap()
            .with_preview_url(Some(format!("{origin}{path}")))
            .unwrap();
        let state = AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap();
        let app = router(state.with_headless_keys(keys), &std::env::temp_dir());
        async move {
            let login = json!({"username":"admin","password":PASSWORD});
            let response = call(&app, "POST", "/api/login", None, Some(&login)).await;
            let cookie = response.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .to_owned();
            let cookie = cookie.split(';').next();
            let uri = "/api/admin/pages/home/preview/check";
            let response = call(&app, "POST", uri, cookie, None::<&Value>).await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Value>(response).await
        }
    };
    let answer = |status: u16| {
        json!({"status":status, "error":null, "redirect":null,
            "x_frame_options":null, "content_security_policy":null})
    };
    assert_eq!(check("/missing").await, answer(404));
    // A browser follows a redirect within the site, and the editor cannot work on another one.
    assert_eq!(check("/moved").await, answer(200));
    let mut login = answer(302);
    login["redirect"] = json!("https://login.example");
    assert_eq!(check("/login").await, login);
    let mut framed = answer(200);
    framed["x_frame_options"] = json!("DENY");
    framed["content_security_policy"] = json!("frame-ancestors 'none'");
    assert_eq!(check("/framed").await, framed);
    serving.abort();
    let _ = serving.await;
    let down = check("/missing").await;
    assert_eq!(
        (&down["status"], &down["error"]),
        (&Value::Null, &json!("could not connect"))
    );
}

#[tokio::test]
async fn preview_needs_the_content_key() {
    let app = setup().await;
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages/home/preview",
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn page_fields_drive_headless_listings() {
    let app = headless_setup().await;
    let fields = json!([
        {"name":"date", "label":"Date", "kind":"date", "required":true},
        {"name":"category", "label":"Category", "kind":"select", "required":false,
         "options":[{"value":"jobs", "label":"Jobs"}, {"value":"law", "label":"Law"}]},
        {"name":"teaser", "label":"Teaser", "kind":"textarea", "required":false},
        {"name":"hide_in_nav", "label":"Hide in navigation", "kind":"boolean", "required":false},
        {"name":"related", "label":"Related", "kind":"page", "required":false},
    ]);
    let mut article = json!({"name":"Article", "description":"", "fields":fields,
        "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":5}]});
    article["fields"][1]["name"] = json!("nav-title");
    assert_eq!(
        send(&app, "POST", "/api/admin/templates", Some(&article)).await,
        StatusCode::BAD_REQUEST
    );
    article["fields"] = fields;
    let article: Value = read(
        call(
            &app.app,
            "POST",
            "/api/admin/templates",
            Some(&app.cookie),
            Some(&article),
        )
        .await,
    )
    .await;
    let template = article["id"].as_str().unwrap();

    let create = |slug: &str, fields: Value| json!({"title":format!("Title {slug}"), "slug":slug, "template_id":template, "fields":fields});
    // Required page fields are checked on create, and unknown ones are rejected.
    for fields in [json!({}), json!({"date":"2026-01-01", "author":"x"})] {
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages",
                Some(&create("/news", fields))
            )
            .await,
            StatusCode::BAD_REQUEST
        );
    }
    let mut ids = std::collections::HashMap::new();
    for (slug, fields) in [
        ("/news", json!({"date":"2026-01-01"})),
        (
            "/news/a",
            json!({"date":"2026-03-01", "category":"jobs", "teaser":"A teaser"}),
        ),
        (
            "/news/c",
            json!({"date":"2025-12-01", "category":"jobs", "hide_in_nav":true}),
        ),
        ("/news/d", json!({"date":"2026-04-01", "category":"jobs"})),
    ] {
        let page: Page = read(
            call(
                &app.app,
                "POST",
                "/api/admin/pages",
                Some(&app.cookie),
                Some(&create(slug, fields)),
            )
            .await,
        )
        .await;
        ids.insert(slug, page.id.to_string());
    }
    let b: Page = read(
        call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&create(
                "/news/b",
                json!({"date":"2026-01-15", "category":"law", "related":ids["/news/a"]}),
            )),
        )
        .await,
    )
    .await;
    ids.insert("/news/b", b.id.to_string());
    // /news/d stays a draft, so listings never show it.
    for slug in ["/news", "/news/a", "/news/b", "/news/c"] {
        assert_eq!(
            send(
                &app,
                "POST",
                &format!("/api/admin/pages/{}/publish", ids[slug]),
                Some(&json!({"revision":1}))
            )
            .await,
            StatusCode::OK
        );
    }

    let query = |q: &str| {
        let uri = format!("/api/headless/query?{q}");
        let app = app.app.clone();
        async move {
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let slugs = |listing: &Value| -> Vec<String> {
        listing["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["slug"].as_str().unwrap().to_owned())
            .collect()
    };
    let jobs = query(&format!(
        "parent=/news&template={template}&field.category=jobs&sort=-field.date"
    ))
    .await;
    assert_eq!(slugs(&jobs), ["/news/a", "/news/c"]);
    assert_eq!(jobs["total"], 2);
    assert_eq!(jobs["pages"][0]["fields"]["teaser"], "A teaser");

    let second = query("under=/news&sort=field.date&limit=1&offset=1&fields=date,related").await;
    assert_eq!(slugs(&second), ["/news/b"]);
    assert_eq!(
        (&second["total"], &second["limit"], &second["offset"]),
        (&json!(3), &json!(1), &json!(1))
    );
    assert_eq!(
        second["pages"][0]["fields"],
        json!({"date":"2026-01-15", "related":ids["/news/a"]})
    );
    assert_eq!(
        second["links"],
        json!([{"id":ids["/news/a"], "slug":"/news/a", "title":"Title /news/a", "audience":"public"}])
    );
    let visible = query("under=/news&field.hide_in_nav=false&field.date.gte=2026-01-01").await;
    assert_eq!(slugs(&visible), ["/news/a", "/news/b"]);
    // An empty value also accepts pages that do not set the field.
    let unset = query(&format!(
        "template={template}&field.category=law&field.category="
    ))
    .await;
    assert_eq!(slugs(&unset), ["/news", "/news/b"]);
    let related = query(&format!("field.related={}", ids["/news/a"])).await;
    assert_eq!(slugs(&related), ["/news/b"]);
    let response = key_call(
        &app.app,
        "GET",
        "/api/headless/query?sort=date",
        CONTENT_KEY,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // The route list carries page fields for navigation.
    let pages: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    let c = pages
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["slug"] == "/news/c")
        .unwrap();
    assert_eq!(c["fields"]["hide_in_nav"], true);

    // Page fields count as references and travel in packages.
    assert_eq!(
        send(
            &app,
            "DELETE",
            &format!("/api/admin/pages/{}", ids["/news/a"]),
            None
        )
        .await,
        StatusCode::CONFLICT
    );
    let entries = package_entries(&export_package(&app, "/news").await);
    let page = entries
        .values()
        .find(|entry| entry["data"]["slug"] == "/news/b")
        .unwrap();
    assert_eq!(page["data"]["fields"]["category"], "law");

    // A new required page field would invalidate existing drafts.
    let mut changed = article.clone();
    changed["fields"][2]["required"] = json!(true);
    assert_eq!(
        send(
            &app,
            "PUT",
            &format!("/api/admin/templates/{template}"),
            Some(&changed)
        )
        .await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_default_is_a_value_that_its_field_can_take() {
    let app = setup().await;
    let options = json!([{"value":"news", "label":"News"}]);
    for (kind, default, status) in [
        ("date", json!("today"), StatusCode::CREATED),
        ("date", json!("2026-12-24"), StatusCode::BAD_REQUEST),
        ("date", json!(5), StatusCode::BAD_REQUEST),
        ("text", json!("today"), StatusCode::CREATED),
        ("text", json!(true), StatusCode::BAD_REQUEST),
        ("url", json!("/contact"), StatusCode::CREATED),
        ("url", json!("javascript:alert(1)"), StatusCode::BAD_REQUEST),
        ("number", json!(3.5), StatusCode::CREATED),
        ("number", json!("3"), StatusCode::BAD_REQUEST),
        ("boolean", json!(true), StatusCode::CREATED),
        ("select", json!("news"), StatusCode::CREATED),
        ("select", json!("sport"), StatusCode::BAD_REQUEST),
        ("page", json!("home"), StatusCode::BAD_REQUEST),
        ("richtext", json!("Text"), StatusCode::BAD_REQUEST),
    ] {
        let mut field = json!({"name":"field", "label":"Field", "kind":kind, "required":false, "default":default});
        if kind == "select" {
            field["options"] = options.clone();
        }
        let template = json!({"name":format!("{kind} {default}"), "description":"", "regions":[], "fields":[field]});
        let response = call(
            &app.app,
            "POST",
            "/api/admin/templates",
            Some(&app.cookie),
            Some(&template),
        )
        .await;
        assert_eq!(response.status(), status, "{kind} {default}");
        if status == StatusCode::CREATED {
            assert_eq!(
                read::<Value>(response).await["fields"][0]["default"],
                default
            );
        }
    }
}

#[tokio::test]
async fn pages_fields_hold_ordered_links_and_name_the_templates_they_offer() {
    let app = headless_setup().await;
    let templates = "/api/admin/templates";
    let definition = |name: &str, fields: Value| json!({"name":name, "description":"", "regions":[], "fields":fields});
    let article = create_id(&app, templates, definition("Article", json!([]))).await;
    let teasers = |accepted: Value| json!([{"name":"teasers", "label":"Teasers", "kind":"pages", "required":true, "templates":accepted}]);
    for fields in [
        teasers(json!(["missing"])),
        json!([{"name":"note", "label":"Note", "kind":"text", "required":false, "templates":[article]}]),
    ] {
        let wrong = definition("Front", fields);
        assert_eq!(
            send(&app, "POST", templates, Some(&wrong)).await,
            StatusCode::BAD_REQUEST
        );
    }
    let front = create_id(
        &app,
        templates,
        definition("Front", teasers(json!([article]))),
    )
    .await;

    let mut ids = Vec::new();
    for slug in ["/a", "/b", "/c"] {
        let page = json!({"title":format!("Title {slug}"), "slug":slug, "template_id":article});
        ids.push(create_id(&app, "/api/admin/pages", page).await);
    }
    let page = |teasers: Value| json!({"title":"Front", "slug":"/front", "template_id":front, "fields":{"teasers":teasers}});
    for wrong in [
        json!([]),
        json!(ids[0]),
        json!(["missing"]),
        json!([ids[0], ids[0]]),
    ] {
        assert_eq!(
            send(&app, "POST", "/api/admin/pages", Some(&page(wrong.clone()))).await,
            StatusCode::BAD_REQUEST,
            "{wrong}"
        );
    }
    let chosen = json!([ids[2], ids[0]]);
    let front_page = create_id(&app, "/api/admin/pages", page(chosen.clone())).await;
    for id in [&ids[0], &ids[2], &front_page] {
        let uri = format!("/api/admin/pages/{id}/publish");
        assert_eq!(
            send(&app, "POST", &uri, Some(&json!({"revision":1}))).await,
            StatusCode::OK
        );
    }

    // Readers get the order that was chosen, and links to the pages in it.
    let uri = format!("/api/headless/query?template={front}");
    let listing: Value = read(key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await).await;
    assert_eq!(listing["pages"][0]["fields"]["teasers"], chosen);
    let mut linked: Vec<_> = listing["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| link["slug"].as_str().unwrap())
        .collect();
    linked.sort();
    assert_eq!(linked, ["/a", "/c"]);

    // An app fetches what those fields name in one request, in the order it asks for.
    let query = |q: String| {
        let app = app.app.clone();
        async move {
            let uri = format!("/api/headless/query?{q}");
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            let status = response.status();
            let listing: Value = read(response).await;
            let slugs: Vec<_> = listing["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|page| page["slug"].as_str().unwrap().to_owned())
                .collect();
            (status, slugs, listing)
        }
    };
    // `/b` is not live, and naming a page twice returns it once.
    let (a, b, c) = (&ids[0], &ids[1], &ids[2]);
    let (_, slugs, listing) = query(format!("id={c}&id={b}&id=missing&id={a}&id={c}")).await;
    assert_eq!(slugs, ["/c", "/a"]);
    assert_eq!(listing["total"], 2);
    let (_, slugs, _) = query(format!("id={c}&id={a}&sort=slug")).await;
    assert_eq!(slugs, ["/a", "/c"]);
    let (_, slugs, _) = query(format!("id={c}&id={front_page}&template={article}")).await;
    assert_eq!(slugs, ["/c"]);
    let (_, slugs, _) = query(format!("id={c}&id={a}&limit=1&offset=1")).await;
    assert_eq!(slugs, ["/a"]);
    // More than the usual 20 come back without asking for a limit.
    let many = |count: usize| (0..count).map(|n| format!("id=x{n}&")).collect::<String>();
    let (_, slugs, listing) = query(format!("{}id={a}", many(99))).await;
    assert_eq!(
        (slugs, &listing["limit"]),
        (vec!["/a".to_owned()], &json!(100))
    );
    let (status, ..) = query(format!("{}id={a}", many(100))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A chosen page and an offered template stay while something names them.
    for (uri, status) in [
        (format!("/api/admin/pages/{}", ids[2]), StatusCode::CONFLICT),
        (
            format!("/api/admin/pages/{}", ids[1]),
            StatusCode::NO_CONTENT,
        ),
        (format!("{templates}/{article}"), StatusCode::CONFLICT),
    ] {
        assert_eq!(send(&app, "DELETE", &uri, None).await, status, "{uri}");
    }
    // The branch has no article, but its front page offers them.
    let names = package_names(&export_package(&app, "/front").await);
    assert!(
        names.contains(&format!("templates/{article}.yaml")),
        "{names:?}"
    );
}

async fn mcp_setup() -> TestApp {
    let keys =
        baddiecore::headless::ApiKeys::new(Some(CONTENT_KEY.into()), Some(COMPONENT_KEY.into()))
            .unwrap()
            .with_preview_url(Some("https://app.example/preview".into()))
            .unwrap();
    setup_with(|state| state.with_headless_keys(keys).with_mcp(true)).await
}

/// Gives `member` a password and returns its session.
async fn sign_in_as(app: &TestApp, member: &str) -> String {
    let uri = format!("/api/admin/members/{member}/password");
    let status = send(
        app,
        "PUT",
        &uri,
        Some(&json!({"password": "a-new-password"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    login(&app.app, member, "a-new-password").await.unwrap()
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

async fn tool_names(app: &TestApp, token: &str) -> Vec<String> {
    let (_, body) = mcp(app, token, "tools/list", json!({})).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn form(app: &TestApp, uri: &str, fields: &[(&str, &str)]) -> (StatusCode, Value) {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let request = Request::post(uri)
        .header(header::HOST, "example.test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    let response = app.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = body_bytes(response).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn agents_sign_in_through_the_browser_as_one_member() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let app = mcp_setup().await;
    members(&app).await;
    let editor = sign_in_as(&app, "editor").await;

    // An app starts from the URL alone: 401, then the documents it points to.
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let response = call(&app.app, "POST", "/mcp", None, Some(&request)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let resource = "/.well-known/oauth-protected-resource/mcp";
    assert_eq!(
        response.headers()[header::WWW_AUTHENTICATE],
        format!("Bearer resource_metadata=\"http://example.test{resource}\"")
    );
    let found: Value = read(call(&app.app, "GET", resource, None, None::<&Value>).await).await;
    assert_eq!(found["resource"], "http://example.test/mcp");
    assert_eq!(found["authorization_servers"][0], "http://example.test");
    let uri = "/.well-known/oauth-authorization-server";
    let found: Value = read(call(&app.app, "GET", uri, None, None::<&Value>).await).await;
    assert_eq!(
        found["authorization_endpoint"],
        "http://example.test/admin/connect"
    );

    let registration = json!({"client_name": "Agent", "redirect_uris": ["http://localhost:1/cb"]});
    let response = call(
        &app.app,
        "POST",
        "/api/oauth/register",
        None,
        Some(&registration),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let client: Value = read(response).await;
    let client_id = client["client_id"].as_str().unwrap();

    let verifier = "a-verifier-of-at-least-forty-three-characters-0";
    let approval = json!({
        "approve": true, "write": false, "client_id": client_id, "response_type": "code",
        "redirect_uri": "http://localhost:5000/cb", "state": "s&1", "code_challenge_method": "S256",
        "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        "resource": "http://example.test/mcp",
    });
    let approve = |cookie: Option<String>, change: Value| {
        let mut body = approval.clone();
        for (key, value) in change.as_object().unwrap() {
            body[key] = value.clone();
        }
        let app = &app;
        async move {
            let uri = "/api/admin/agents/approve";
            call(&app.app, "POST", uri, cookie.as_deref(), Some(&body)).await
        }
    };
    let answer = |response: axum::response::Response| async {
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read(response).await;
        let url = url::Url::parse(body["redirect_url"].as_str().unwrap()).unwrap();
        assert!(url.as_str().starts_with("http://localhost:5000/cb?"));
        url.query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<String, String>>()
    };
    assert_eq!(
        approve(None, json!({})).await.status(),
        StatusCode::UNAUTHORIZED
    );
    for wrong in [
        json!({"redirect_uri": "http://localhost:5000/other"}),
        json!({"redirect_uri": "https://evil.example/cb"}),
        json!({"resource": "https://other.example/mcp"}),
        json!({"code_challenge_method": "plain"}),
        json!({"client_id": "made-up"}),
    ] {
        let status = approve(Some(editor.clone()), wrong.clone()).await.status();
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    }
    let denied = answer(approve(Some(editor.clone()), json!({"approve": false})).await).await;
    assert_eq!(denied["error"], "access_denied");
    assert!(!denied.contains_key("code"));

    let trade = |code: String, verifier: &'static str, redirect: &'static str| {
        let app = &app;
        async move {
            let fields = [
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", client_id),
                ("redirect_uri", redirect),
                ("code_verifier", verifier),
            ];
            form(app, "/api/oauth/token", &fields).await
        }
    };
    let redirect = "http://localhost:5000/cb";
    // A wrong verifier or address fails, and uses the code up.
    for (bad_verifier, bad_redirect) in [
        ("another-verifier-of-forty-three-characters-000", redirect),
        (verifier, "http://localhost:1/cb"),
    ] {
        let sent = answer(approve(Some(editor.clone()), json!({})).await).await;
        let code = sent["code"].clone();
        let (status, body) = trade(code.clone(), bad_verifier, bad_redirect).await;
        assert_eq!(
            (status, &body["error"]),
            (StatusCode::BAD_REQUEST, &json!("invalid_grant"))
        );
        let (status, _) = trade(code, verifier, redirect).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let sent = answer(approve(Some(editor.clone()), json!({})).await).await;
    assert_eq!(
        (sent["state"].as_str(), sent["iss"].as_str()),
        ("s&1", "http://example.test")
    );
    let (status, body) = trade(sent["code"].clone(), verifier, redirect).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "read");
    let token = body["access_token"].as_str().unwrap().to_owned();
    let (status, _) = trade(sent["code"].clone(), verifier, redirect).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The agent is the editor, read-only: it sees no write tools and cannot call one.
    let site = tool(&app, &token, "get_site", json!({})).await.unwrap();
    assert_eq!(site["you"]["id"], "editor");
    let names = tool_names(&app, &token).await;
    assert!(names.contains(&"get_page".into()) && !names.contains(&"set_fields".into()));
    let page = json!({"title": "X", "slug": "/news/x", "template_id": "homepage"});
    let error = tool(&app, &token, "create_page", page).await.unwrap_err();
    assert!(error.contains("read-only"), "{error}");
    // Agent tokens and admin sessions do not stand in for one another.
    let uri = "/api/admin/bootstrap";
    assert_eq!(
        key_call(&app.app, "GET", uri, &token, None).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let response = call(&app.app, "POST", "/mcp", Some(&editor), Some(&request)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // The app signs itself out.
    assert_eq!(
        form(&app, "/api/oauth/revoke", &[("token", &token)])
            .await
            .0,
        StatusCode::OK
    );
    let (status, _) = mcp(&app, &token, "tools/list", json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn agents_are_listed_and_disconnected_by_their_member_or_an_admin() {
    let app = mcp_setup().await;
    let mut org = members(&app).await;
    let editor = sign_in_as(&app, "editor").await;
    let agents = |cookie: String| {
        let app = &app;
        async move {
            let uri = "/api/admin/agents";
            let body: Value =
                read(call(&app.app, "GET", uri, Some(&cookie), None::<&Value>).await).await;
            assert_eq!(body["url"], "http://example.test/mcp");
            body["agents"].as_array().unwrap().clone()
        }
    };
    let works = |token: String| {
        let app = &app;
        async move { mcp(app, &token, "tools/list", json!({})).await.0 == StatusCode::OK }
    };
    let admin_token = agent_token(&app, &app.cookie, true).await;
    let editor_token = agent_token(&app, &editor, true).await;
    let too_long = json!({"name": "CI", "write": true, "days": 91});
    assert_eq!(
        send(&app, "POST", "/api/admin/agents", Some(&too_long)).await,
        StatusCode::BAD_REQUEST
    );
    let own = agents(editor.clone()).await;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0]["member_id"], "editor");
    let all = agents(app.cookie.clone()).await;
    assert_eq!(all.len(), 2);
    let admins = all.iter().find(|a| a["member_id"] == "admin").unwrap();
    let uri = format!("/api/admin/agents/{}", admins["id"].as_str().unwrap());
    let response = call(&app.app, "DELETE", &uri, Some(&editor), None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(works(admin_token.clone()).await);
    let uri = format!("/api/admin/agents/{}", own[0]["id"].as_str().unwrap());
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    assert!(!works(editor_token).await);

    // A role change applies to the next call.
    let token = agent_token(&app, &editor, true).await;
    assert!(
        !tool_names(&app, &token)
            .await
            .contains(&"save_template".into())
    );
    org["members"][1]["role"] = json!("admin");
    org = admin_call(&app, "PUT", "/api/admin/organization", Some(org)).await;
    assert!(
        tool_names(&app, &token)
            .await
            .contains(&"save_template".into())
    );

    // A new password, or leaving the organization, disconnects the member's agents.
    sign_in_as(&app, "editor").await;
    assert!(!works(token).await);
    let editor = login(&app.app, "editor", "a-new-password").await.unwrap();
    let token = agent_token(&app, &editor, true).await;
    org["members"].as_array_mut().unwrap().remove(1);
    admin_call(&app, "PUT", "/api/admin/organization", Some(org)).await;
    assert!(!works(token).await);
    assert!(works(admin_token).await);
}

#[tokio::test]
async fn agents_draft_and_submit_only_within_their_grants_and_never_publish() {
    let app = mcp_setup().await;
    members(&app).await;
    create_test_page(&app, "/private").await;
    let editor = sign_in_as(&app, "editor").await;
    let token = agent_token(&app, &editor, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);

    let new = json!({"title": "Hours", "slug": "/news/hours", "template_id": "homepage"});
    let created = run("create_page", new).await.unwrap();
    let site = run("get_site", json!({})).await.unwrap();
    let pages = site["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1, "pages outside the grants are left out");
    assert_eq!(pages[0]["status"], "never_published");
    for (name, arguments) in [
        ("get_page", json!({"page": "/private"})),
        ("get_history", json!({"page": "/private"})),
        ("preview_link", json!({"page": "/private"})),
        (
            "create_page",
            json!({"title": "X", "slug": "/elsewhere", "template_id": "homepage"}),
        ),
    ] {
        let error = run(name, arguments).await.unwrap_err();
        assert!(error.contains("Permission denied"), "{name}: {error}");
    }

    // Read, change and send the whole page back, with rich text as a document.
    let mut page = run("get_page", json!({"page": "/news/hours"}))
        .await
        .unwrap()["page"]
        .take();
    page["components"] = json!([{"id": "a", "type_id": "text", "region": "main", "fields": {
        "title": "Opening hours",
        "body": {"type": "doc", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "Open until "},
            {"type": "text", "text": "five", "marks": [{"type": "bold"}]}]}]}}}]);
    let saved = run("save_page", page.clone()).await.unwrap();
    assert_eq!(saved["revision"], 2);
    let error = run("save_page", page.clone()).await.unwrap_err();
    assert!(error.contains("newer revision"), "{error}");
    // Leaving a list out must not empty it.
    page.as_object_mut().unwrap().remove("aliases");
    let error = run("save_page", page).await.unwrap_err();
    assert!(error.contains("missing required: aliases"), "{error}");

    // The words of one paragraph are found across formatting; other pages are not.
    let found = run("search", json!({"query": "UNTIL five"})).await.unwrap();
    assert_eq!(found["total"], 1);
    assert_eq!(found["results"][0]["component_id"], "a");
    assert_eq!(
        run("search", json!({"query": "private"})).await.unwrap()["total"],
        0
    );

    let fields = |revision: i64, component: Value, fields: Value| json!({"page": "/news/hours", "revision": revision, "component_id": component, "fields": fields});
    let error = run(
        "set_fields",
        fields(1, json!("a"), json!({"title": "Late"})),
    )
    .await;
    assert!(error.unwrap_err().contains("newer revision"));
    let error = run("set_fields", fields(2, json!("b"), json!({}))).await;
    assert!(error.unwrap_err().contains("no component b"));
    let error = run("set_fields", fields(2, json!("a"), json!({"titel": "x"}))).await;
    assert_eq!(error.unwrap_err(), "unknown field: titel");
    let error = run("set_fields", fields(2, json!("a"), json!({"title": null}))).await;
    assert_eq!(error.unwrap_err(), "field title is required");
    let change = fields(2, json!("a"), json!({"title": "New hours", "body": null}));
    assert_eq!(run("set_fields", change).await.unwrap()["revision"], 3);
    let stored = find_page(&app, created["id"].as_str().unwrap()).await;
    assert_eq!(stored.components[0].fields["title"], "New hours");
    assert!(!stored.components[0].fields.contains_key("body"));

    let link = run("preview_link", json!({"page": "/news/hours"}))
        .await
        .unwrap();
    assert!(
        link["url"]
            .as_str()
            .unwrap()
            .starts_with("https://app.example/preview?token=")
    );

    // A submission waits for a person, and its time reaches the reviewer unchanged.
    let mut submission =
        json!({"page": "/news/hours", "revision": 3, "publish_at": "2030-01-01T09:00"});
    let error = run("submit_for_review", submission.clone())
        .await
        .unwrap_err();
    assert!(error.contains("time with a zone"), "{error}");
    submission["publish_at"] = json!("2030-01-01T09:00:00+01:00");
    submission["unpublish_at"] = json!("2030-07-01T09:00:00+02:00");
    submission["message"] = json!("Check the hours");
    let review = run("submit_for_review", submission).await.unwrap();
    assert_eq!(review["message"], "Check the hours");
    assert_eq!(
        (
            &review["status"],
            &review["publish_at"],
            &review["unpublish_at"]
        ),
        (&json!("submitted"), &json!(1893484800), &json!(1909119600))
    );
    assert_eq!(bootstrap(&app).await.reviews[0].submitted_by, "editor");
    let history = run("get_history", json!({"page": "/news/hours"}))
        .await
        .unwrap();
    assert_eq!(history[0]["event"], "submitted");
    let uri = "/api/content?slug=/news/hours";
    let live = call(&app.app, "GET", uri, None, None::<&Value>).await;
    assert_eq!(live.status(), StatusCode::NOT_FOUND);

    // Editors read definitions but cannot change them, whatever a client sends.
    let error = run(
        "save_component_type",
        json!({"name": "X", "description": "", "renderer": "external", "fields": [], "regions": []}),
    );
    assert!(error.await.unwrap_err().contains("Permission denied"));
}

#[tokio::test]
async fn admin_agents_change_definitions_only_from_the_version_they_read() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);

    let mut component_type = faq_component_type();
    component_type["regions"] = json!([]);
    component_type["dry_run"] = json!(true);
    let checked = run("save_component_type", component_type.clone())
        .await
        .unwrap();
    assert_eq!(checked["saved"], false);
    let schema = run("get_schema", json!({})).await.unwrap();
    assert!(
        !schema.to_string().contains("\"faq\""),
        "a dry run saves nothing"
    );
    component_type["dry_run"] = json!(false);
    let first = run("save_component_type", component_type.clone())
        .await
        .unwrap();
    assert_eq!(first["component_type"]["id"], "faq");
    let error = run("save_component_type", component_type.clone())
        .await
        .unwrap_err();
    assert!(error.contains("already exists"), "{error}");

    let schema = run("get_schema", json!({"template_id": "homepage"}))
        .await
        .unwrap();
    let mut template = schema["templates"][0].clone();
    let component_types = schema["component_types"].as_array().unwrap();
    assert!(
        component_types.iter().all(|c| c["id"] != "faq"),
        "only what the template allows"
    );
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("faq"));
    let saved = run("save_template", template.clone()).await.unwrap();
    assert_ne!(saved["revision"], template["revision"]);
    let error = run("save_template", template.clone()).await.unwrap_err();
    assert!(error.contains("newer revision"), "{error}");

    // Every other way of writing a definition changes its revision too.
    let uri = "/api/headless/component-types/faq";
    let mut registered = faq_component_type();
    registered["name"] = json!("Questions");
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&registered)).await;
    assert_eq!(response.status(), StatusCode::OK);
    component_type["revision"] = first["revision"].clone();
    let error = run("save_component_type", component_type)
        .await
        .unwrap_err();
    assert!(error.contains("newer revision"), "{error}");

    // The admin's editor is refused too when an agent saved after it loaded.
    let uri = "/api/admin/templates/homepage";
    let put = |revision: String| {
        let mut body = template.clone();
        body["name"] = json!("Renamed");
        let request = Request::put(uri)
            .header(header::COOKIE, &app.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::IF_MATCH, revision)
            .body(Body::from(body.to_string()))
            .unwrap();
        app.app.clone().oneshot(request)
    };
    let stale = template["revision"].as_str().unwrap().to_owned();
    assert_eq!(put(stale).await.unwrap().status(), StatusCode::CONFLICT);
    let current = bootstrap(&app).await.definition_revisions["templates/homepage"].clone();
    assert_eq!(saved["revision"], current);
    assert_eq!(put(current).await.unwrap().status(), StatusCode::OK);
    let current = bootstrap(&app).await.definition_revisions["templates/homepage"].clone();

    // A dry run finds the draft that a required page field would break.
    template["revision"] = json!(current);
    template["fields"] =
        json!([{"name": "date", "label": "Date", "kind": "date", "required": true}]);
    template["dry_run"] = json!(true);
    let error = run("save_template", template).await.unwrap_err();
    assert_eq!(error, "field date is required");
}

#[tokio::test]
async fn mcp_serves_current_and_older_clients_and_is_off_by_default() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let post = |headers: &[(&str, &str)], body: &Value| {
        let mut request = Request::post("/mcp")
            .header(header::HOST, "example.test")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::from(body.to_string())).unwrap();
        let app = app.app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = body_bytes(response).await;
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };

    // Older clients: initialize, a notification, then requests.
    let hello = |version: &str| json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": version, "capabilities": {}}});
    for (asked, agreed) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let (status, body) = post(&[], &hello(asked)).await;
        assert_eq!((status, &body["id"]), (StatusCode::OK, &json!(0)));
        assert_eq!(body["result"]["protocolVersion"], agreed);
    }
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(
        post(&[("mcp-protocol-version", "2025-11-25")], &note)
            .await
            .0,
        StatusCode::ACCEPTED
    );

    // Current clients name the version in each request, and headers repeat the body.
    let request = |method: &str, version: &str| {
        json!({"jsonrpc": "2.0", "id": "a", "method": method, "params": {
        "name": "get_site", "_meta": {"io.modelcontextprotocol/protocolVersion": version}}})
    };
    let current = "2026-07-28";
    let (status, body) = post(
        &[
            ("mcp-protocol-version", current),
            ("mcp-method", "server/discover"),
        ],
        &request("server/discover", current),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["supportedVersions"][0], current);
    assert_eq!(body["result"]["resultType"], "complete");
    let call_headers = [
        ("mcp-protocol-version", current),
        ("mcp-method", "tools/call"),
    ];
    for (name, status, code) in [
        (Some("get_site"), 200, Value::Null),
        (Some("=?base64?Z2V0X3NpdGU=?="), 200, Value::Null),
        (Some("get_page"), 400, json!(-32020)),
        (None, 400, json!(-32020)),
    ] {
        let mut headers = call_headers.to_vec();
        headers.extend(name.map(|name| ("mcp-name", name)));
        let (found, body) = post(&headers, &request("tools/call", current)).await;
        assert_eq!(
            (found.as_u16(), &body["error"]["code"]),
            (status, &code),
            "{name:?}"
        );
    }
    let (status, body) = post(
        &[
            ("mcp-protocol-version", "2099-01-01"),
            ("mcp-method", "tools/list"),
        ],
        &request("tools/list", "2099-01-01"),
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(-32022))
    );
    let (status, body) = post(
        &[
            ("mcp-protocol-version", current),
            ("mcp-method", "prompts/list"),
        ],
        &request("prompts/list", current),
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!(-32601))
    );

    // Another site's page cannot use a visitor's browser to reach the endpoint.
    let (status, _) = post(&[("origin", "https://evil.example")], &hello("2025-11-25")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = call(&app.app, "GET", "/mcp", None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    let off = setup().await;
    let response = call(&off.app, "POST", "/mcp", None, Some(&note)).await;
    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(!response.status().is_success());
    let listed = admin_call(&off, "GET", "/api/admin/agents", None).await;
    assert_eq!(listed["url"], Value::Null);
    let body = json!({"name": "CI", "write": true, "days": 30});
    assert_eq!(
        send(&off, "POST", "/api/admin/agents", Some(&body)).await,
        StatusCode::NOT_FOUND
    );
}

/// A package or a push can change a page and an item it shows in one transaction. A reader gets
/// both from before it or both from after it, however the server queries them.
#[tokio::test]
async fn one_response_never_mixes_two_moments_of_live_content() {
    let app = headless_setup().await;
    let author = json!({"name":"Author", "description":"", "fields":[]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(author)).await;
    let item = json!({"type_id":"author", "name":"v0", "fields":{}});
    let item = admin_call(&app, "POST", "/api/admin/items", Some(item)).await;
    let template = admin_call(
        &app,
        "POST",
        "/api/admin/templates",
        Some(json!({"name":"Article", "description":"", "regions":[], "fields":[
            {"name":"author", "label":"Author", "kind":"item", "required":false, "item_types":["author"]}
        ]})),
    )
    .await;
    let page = json!({"title":"v0", "slug":"/a", "template_id":template["id"], "fields":{"author":item["id"]}});
    let page = admin_call(&app, "POST", "/api/admin/pages", Some(page)).await;
    for (kind, id) in [("items", &item["id"]), ("pages", &page["id"])] {
        let url = format!("/api/admin/{kind}/{}/publish", id.as_str().unwrap());
        admin_call(&app, "POST", &url, Some(json!({"revision":1}))).await;
    }

    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (done, pool) = (
            done.clone(),
            Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap(),
        );
        move || {
            let mut conn = pool.get_conn().unwrap();
            for n in 1.. {
                if done.load(std::sync::atomic::Ordering::Relaxed) {
                    return n;
                }
                let mut tx = conn.start_transaction(mysql::TxOpts::default()).unwrap();
                for update in [
                    "UPDATE snapshots SET data=JSON_SET(data,'$.page.title',?)",
                    "UPDATE item_snapshots SET data=JSON_SET(data,'$.item.name',?)",
                    "UPDATE live_version SET version=?",
                ] {
                    tx.exec_drop(update, (format!("v{n}"),)).unwrap();
                }
                tx.commit().unwrap();
            }
            unreachable!()
        }
    });
    let mut seen = std::collections::HashSet::new();
    for n in 0..300 {
        for (uri, page) in [
            (format!("content?slug=/a&n={n}"), "/page/title"),
            (format!("query?fields=author,n{n}"), "/pages/0/title"),
        ] {
            let uri = format!("/api/headless/{uri}");
            let body: Value = read(key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await).await;
            let title = body.pointer(page).unwrap();
            assert_eq!(title, &body["items"][0]["name"], "{uri}");
            seen.insert(title.to_string());
        }
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert!(
        seen.len() > 20,
        "the content changed only {} times",
        seen.len()
    );
}

/// Everything a model reads about the tools, checked in so that a change to it
/// shows in review. UPDATE_SNAPSHOT=1 rewrites the file.
#[tokio::test]
async fn an_item_counts_as_used_while_the_field_that_names_it_is_an_item_field() {
    let app = headless_setup().await;
    let kind = create_id(
        &app,
        "/api/admin/item-types",
        json!({"name":"Teacher", "description":"", "fields":[]}),
    )
    .await;
    let field = |name: &str, extra: Value| {
        let mut field = json!({"name":name, "label":name, "kind":"text", "required":false});
        for (key, value) in extra.as_object().unwrap() {
            field[key] = value.clone();
        }
        field
    };
    let mut template = json!({"name":"Course", "description":"", "regions":[],
        "fields":[field("rows", json!({"kind":"group", "fields":[field("who", json!({}))]}))]});
    let id = create_id(&app, "/api/admin/templates", template.clone()).await;
    template["id"] = json!(id);
    let item = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":kind, "name":"Mette", "fields":{}}),
    )
    .await;
    create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Law", "slug":"/law", "template_id":id, "fields":{"rows":[{"who":item}]}}),
    )
    .await;
    let mut change = async |who: Value| {
        template["fields"][0]["fields"][0] = who;
        let uri = format!("/api/admin/templates/{id}");
        assert_eq!(
            send(&app, "PUT", &uri, Some(&template)).await,
            StatusCode::OK
        );
    };
    let uri = format!("/api/admin/items/{item}");

    change(field(
        "who",
        json!({"kind":"item", "item_types":[kind.clone()]}),
    ))
    .await;
    assert_eq!(send(&app, "DELETE", &uri, None).await, StatusCode::CONFLICT);
    change(field("who", json!({}))).await;
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn mcp_tool_definitions_match_the_snapshot() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let (_, hello) = mcp(&app, &token, "initialize", json!({})).await;
    let (_, list) = mcp(&app, &token, "tools/list", json!({})).await;
    let shown =
        json!({"instructions": hello["result"]["instructions"], "tools": list["result"]["tools"]});
    let shown = serde_json::to_string_pretty(&shown).unwrap() + "\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mcp-tools.json");
    if std::env::var("UPDATE_SNAPSHOT").is_ok() {
        std::fs::write(path, &shown).unwrap();
    }
    assert!(
        std::fs::read_to_string(path).unwrap_or_default() == shown,
        "MCP tool definitions changed; run UPDATE_SNAPSHOT=1 cargo test --test api mcp_tool and review tests/mcp-tools.json"
    );
}

#[tokio::test]
async fn publishing_a_shared_item_changes_every_live_page_that_reaches_it() {
    let (receiver, url) = Receiver::start().await;
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(Some(url.clone()), Some(WEBHOOK_SECRET.into()), None)
            .unwrap()
    };
    let app = setup_with(|state| state.with_webhooks(hooks())).await;
    let worker = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_webhooks(hooks());
    let items_url = "/api/admin/items";
    let teacher_type = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}
    ]});
    // A field cannot accept a type that does not exist.
    assert_eq!(
        send(&app, "POST", "/api/admin/item-types", Some(&teacher_type)).await,
        StatusCode::BAD_REQUEST
    );
    let location_type = json!({"name":"Location", "description":"", "fields":[]});
    for kind in [location_type, teacher_type] {
        admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    }
    let mut ids = Vec::new();
    for (kind, name) in [
        ("location", "Aarhus"),
        ("teacher", "Mette"),
        ("teacher", "Jonas"),
    ] {
        let fields = match ids.first() {
            Some(aarhus) if name == "Mette" => json!({"location": aarhus}),
            _ => json!({}),
        };
        let item = json!({"type_id":kind, "name":name, "fields":fields});
        let item = admin_call(&app, "POST", items_url, Some(item)).await;
        ids.push(item["id"].as_str().unwrap().to_owned());
    }
    let [aarhus, mette, jonas] = &ids[..] else {
        unreachable!()
    };
    let template = admin_call(
        &app,
        "POST",
        "/api/admin/templates",
        Some(json!({"name":"Team", "description":"", "regions":[], "fields":[
            {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}
        ]})),
    )
    .await;
    let new_page = |teachers: Value| json!({"title":"Team", "slug":"/team", "template_id":template["id"], "fields":{"teachers":teachers}});
    // Wrong type, unknown item, listed twice, wrong shape.
    for bad in [
        json!([aarhus]),
        json!(["nobody"]),
        json!([mette, mette]),
        json!(mette),
    ] {
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages",
                Some(&new_page(bad.clone()))
            )
            .await,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    let mut page = admin_call(
        &app,
        "POST",
        "/api/admin/pages",
        Some(new_page(json!([mette, jonas]))),
    )
    .await;
    let page_url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let revision = |n: i64| Some(json!({"revision": n}));
    admin_call(&app, "POST", &format!("{page_url}/publish"), revision(1)).await;
    // Another page is planned with the same teacher: first as a draft, then with a time.
    let mut plan = new_page(json!([mette]));
    plan["slug"] = json!("/plan");
    plan["title"] = json!("Plan");
    let mut plan = admin_call(&app, "POST", "/api/admin/pages", Some(plan)).await;
    plan["audience"] = json!("members");
    let plan_url = format!("/api/admin/pages/{}", plan["id"].as_str().unwrap());
    let plan = admin_call(&app, "PUT", &plan_url, Some(plan)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let planned = || async {
        let uses = admin_call(&app, "GET", &format!("{items_url}/{mette}/uses"), None).await;
        assert_eq!(
            (&uses["pages"][0]["slug"], &uses["pages"][1]),
            (&json!("/team"), &Value::Null)
        );
        uses["planned"].clone()
    };
    let row = |publish_at: Value| json!({"pages":[{"id":plan, "title":"Plan", "slug":"/plan", "audience":"members", "publish_at":publish_at}], "hidden":0});
    assert_eq!(planned().await, row(Value::Null));
    let tomorrow = unix_now() + 86400;
    let later = json!({"revision":2, "publish_at":tomorrow});
    admin_call(&app, "PUT", &format!("{plan_url}/schedule"), Some(later)).await;
    assert_eq!(planned().await, row(json!(tomorrow)));
    // An editor sees only the pages in their own section, and how many others there are.
    members(&app).await;
    let mut own = new_page(json!([mette]));
    own["slug"] = json!("/other/own");
    let own = create_id(&app, "/api/admin/pages", own).await;
    let uri = format!("{items_url}/{mette}/uses");
    let scoped = member_app(&app);
    let seen: Value = read(call(&scoped, "GET", &uri, Some("editor"), None::<&Value>).await).await;
    assert_eq!((&seen["pages"], &seen["hidden"]), (&json!([]), &json!(1)));
    assert_eq!(seen["planned"]["pages"].as_array().unwrap().len(), 1);
    assert_eq!(seen["planned"]["pages"][0]["id"], own.as_str());
    assert_eq!(seen["planned"]["hidden"], 1);
    assert_eq!(
        send(&app, "DELETE", &format!("/api/admin/pages/{own}"), None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, "DELETE", &plan_url, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(planned().await, json!({"pages":[], "hidden":0}));
    let live = || async {
        let content = read::<Value>(
            call(
                &app.app,
                "GET",
                "/api/content?slug=/team",
                None,
                None::<&Value>,
            )
            .await,
        )
        .await;
        content["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(live().await.is_empty());
    let item_url = |id: &str| format!("{items_url}/{id}");
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(mette)),
        revision(1),
    )
    .await;
    assert_eq!(live().await, ["Mette"]);
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(aarhus)),
        revision(1),
    )
    .await;
    assert_eq!(live().await, ["Aarhus", "Mette"]);
    while worker.deliver_due_webhooks().await.unwrap() > 0 {}
    // The location reaches the page only through the teacher.
    assert_eq!(
        receiver.take()[1..],
        [
            json!({"event":"item.published","item_id":mette,"revision":1,"slug":null,"paths":["/team"]}),
            json!({"event":"item.published","item_id":aarhus,"revision":1,"slug":null,"paths":["/team"]}),
        ]
    );

    // A draft edit stays private, and a stale one is refused.
    let edited = json!({"id":mette, "type_id":"teacher", "name":"Mette Holm", "fields":{},
        "revision":1, "published_revision":null});
    let saved = admin_call(&app, "PUT", &item_url(mette), Some(edited.clone())).await;
    assert_eq!(
        (&saved["revision"], &saved["published_revision"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(
        send(&app, "PUT", &item_url(mette), Some(&edited)).await,
        StatusCode::CONFLICT
    );
    assert_eq!(live().await, ["Aarhus", "Mette"]);
    // Only the live teacher still uses the location, which is enough to keep it.
    assert_eq!(
        send(&app, "DELETE", &item_url(aarhus), None).await,
        StatusCode::CONFLICT
    );

    // The page's draft drops everyone, but its live version still holds them.
    page["fields"]["teachers"] = json!([]);
    let page = admin_call(&app, "PUT", &page_url, Some(page)).await;
    assert_eq!(
        send(&app, "DELETE", &item_url(jonas), None).await,
        StatusCode::CONFLICT
    );

    // Unpublishing the teacher also cuts the location off from the page.
    admin_call(
        &app,
        "POST",
        &format!("{}/unpublish", item_url(mette)),
        None,
    )
    .await;
    assert!(live().await.is_empty());
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(aarhus)),
        revision(1),
    )
    .await;
    while worker.deliver_due_webhooks().await.unwrap() > 0 {}
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"item.unpublished","item_id":mette,"revision":null,"slug":null,"paths":["/team"]}),
            json!({"event":"item.published","item_id":aarhus,"revision":1,"slug":null,"paths":[]}),
        ]
    );

    // Once the live page lets go too, the items can be deleted.
    admin_call(
        &app,
        "POST",
        &format!("{page_url}/publish"),
        Some(json!({"revision":page["revision"]})),
    )
    .await;
    for id in [jonas, mette, aarhus] {
        assert_eq!(
            send(&app, "DELETE", &item_url(id), None).await,
            StatusCode::NO_CONTENT
        );
    }
}

/// Creates an item type or item and returns its ID.
/// The statements that edit a stored draft are those of older servers.
#[tokio::test]
async fn planned_pages_of_an_item_say_whom_a_draft_is_for_after_an_older_server_saved_it() {
    let app = setup().await;
    let named = json!({"revision":0, "groups":[{"id":"students", "name":"Students"}]});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(named)).await;
    let kind = json!({"name":"Teacher", "description":"", "fields":[]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let items = "/api/admin/items";
    let teacher = json!({"type_id":"teacher", "name":"Mette", "fields":{}});
    let teacher = create_id(&app, items, teacher).await;
    let template = json!({"name":"Team", "description":"",
        "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":9}],
        "fields":[{"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}]});
    let template = create_id(&app, "/api/admin/templates", template).await;

    let students = json!({"groups":["students"]});
    let forget = "JSON_REMOVE(data,'$.audience')";
    let open = "JSON_SET(data,'$.audience','public')";
    let forget_parts = "JSON_REMOVE(data,'$.components[0].shown_to')";
    // Path, audience, whether a part is for members, what an older server stores, and the answer.
    let cases = [
        ("/a-public", json!("public"), false, None, json!("public")),
        (
            "/b-public-saved",
            json!("public"),
            false,
            Some(forget),
            json!("public"),
        ),
        (
            "/c-members",
            json!("members"),
            false,
            None,
            json!("members"),
        ),
        (
            "/d-members-saved",
            json!("members"),
            false,
            Some(forget),
            json!("members"),
        ),
        (
            "/e-members-opened",
            json!("members"),
            false,
            Some(open),
            json!("members"),
        ),
        (
            "/f-students",
            students.clone(),
            false,
            None,
            students.clone(),
        ),
        (
            "/g-students-saved",
            students,
            false,
            Some(forget),
            json!("members"),
        ),
        ("/h-parts", json!("public"), true, None, json!("public")),
        (
            "/i-parts-saved",
            json!("public"),
            true,
            Some(forget_parts),
            json!("members"),
        ),
    ];
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let tomorrow = unix_now() + 86400;
    let mut expected = Vec::new();
    for (slug, audience, parts, stored, answer) in cases {
        let page = json!({"title":slug, "slug":slug, "template_id":template, "fields":{"teachers":[teacher]}});
        let mut page = admin_call(&app, "POST", "/api/admin/pages", Some(page)).await;
        let id = page["id"].as_str().unwrap().to_owned();
        let url = format!("/api/admin/pages/{id}");
        page["audience"] = audience;
        if parts {
            page["components"] = json!([{"id":"m", "type_id":"text", "region":"main",
                "shown_to":"members", "fields":{"title":"M", "body":""}}]);
        }
        let saved = admin_call(&app, "PUT", &url, Some(page)).await;
        // A schedule has a copy of the page, which the older server does not change.
        let later = json!({"revision":saved["revision"], "publish_at":tomorrow});
        admin_call(&app, "PUT", &format!("{url}/schedule"), Some(later)).await;
        if let Some(stored) = stored {
            let edit = format!("UPDATE pages SET data={stored} WHERE id=?");
            old_server.exec_drop(edit, (&id,)).unwrap();
        }
        // The page itself and the list of planned pages must agree.
        assert_eq!(
            admin_call(&app, "GET", &url, None).await["audience"],
            answer,
            "{slug}"
        );
        expected.push(
            json!({"id":id, "title":slug, "slug":slug, "audience":answer, "publish_at":tomorrow}),
        );
    }
    let uses = admin_call(&app, "GET", &format!("{items}/{teacher}/uses"), None).await;
    assert_eq!(uses["planned"], json!({"pages":expected, "hidden":0}));
}

async fn create_id(app: &TestApp, uri: &str, body: Value) -> String {
    let created = admin_call(app, "POST", uri, Some(body)).await;
    created["id"].as_str().unwrap().to_owned()
}

fn names(items: &Value) -> Vec<&str> {
    let items = items.as_array().unwrap();
    items.iter().map(|i| i["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn apps_list_shared_items_and_only_the_editing_preview_shows_their_drafts() {
    let app = headless_setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    create_id(
        &app,
        types,
        json!({"name":"Location", "description":"", "fields":[
        {"name":"page", "label":"Page", "kind":"page", "required":false}]}),
    )
    .await;
    create_id(&app, types, json!({"name":"Teacher", "description":"", "fields":[
        {"name":"rank", "label":"Rank", "kind":"number", "required":false},
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}]})).await;
    let template = create_id(&app, "/api/admin/templates", json!({"name":"Course", "description":"", "regions":[], "fields":[
        {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]},
        {"name":"backup", "label":"Backup", "kind":"item", "required":false, "item_types":["teacher"]}]})).await;
    let about = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"About", "slug":"/about", "template_id":template}),
    )
    .await;
    let aarhus = create_id(
        &app,
        items,
        json!({"type_id":"location", "name":"Aarhus", "fields":{"page":about}}),
    )
    .await;
    let mut teachers = Vec::new();
    for (name, rank) in [("Mette", 10), ("Jonas", 9), ("Zoe", 1)] {
        let mut fields = json!({"rank":rank});
        if name != "Zoe" {
            fields["location"] = json!(aarhus);
        }
        teachers.push(
            create_id(
                &app,
                items,
                json!({"type_id":"teacher", "name":name, "fields":fields}),
            )
            .await,
        );
    }
    let [mette, jonas, zoe] = &teachers[..] else {
        unreachable!()
    };
    let course = |slug: &str, fields: Value| json!({"title":slug, "slug":slug, "template_id":template, "fields":fields});
    let law = create_id(
        &app,
        "/api/admin/pages",
        course("/law", json!({"teachers":[mette, jonas], "backup":zoe})),
    )
    .await;
    let tax = create_id(
        &app,
        "/api/admin/pages",
        course("/tax", json!({"teachers":[jonas]})),
    )
    .await;
    let publish = |uri: String| {
        let app = &app;
        async move { admin_call(app, "POST", &uri, Some(json!({"revision":1}))).await }
    };
    for id in [&about, &law, &tax] {
        publish(format!("/api/admin/pages/{id}/publish")).await;
    }
    // Zoe stays a draft.
    for id in [&aarhus, mette, jonas] {
        publish(format!("{items}/{id}/publish")).await;
    }
    let get = |uri: String| {
        let app = app.app.clone();
        async move {
            let response = key_call(
                &app,
                "GET",
                &format!("/api/headless{uri}"),
                CONTENT_KEY,
                None,
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let status = |uri: String| {
        let app = app.app.clone();
        async move {
            key_call(
                &app,
                "GET",
                &format!("/api/headless{uri}"),
                CONTENT_KEY,
                None,
            )
            .await
            .status()
        }
    };
    let about_link = json!([{"id":about, "slug":"/about", "title":"About", "audience":"public"}]);

    // A page listing filters on any entry of an items field, and brings only
    // the items that the returned fields of the returned pages reach.
    let both = get(format!("/query?field.teachers={jonas}&sort=slug")).await;
    assert_eq!(
        (&both["total"], names(&both["items"])),
        (&json!(2), vec!["Aarhus", "Jonas", "Mette"])
    );
    assert_eq!(both["links"], about_link);
    let second = get(format!("/query?field.teachers={jonas}&sort=slug&offset=1")).await;
    assert_eq!(names(&second["items"]), ["Aarhus", "Jonas"]);
    let bare = get(format!("/query?field.teachers={mette}&fields=backup")).await;
    assert_eq!(
        (&bare["total"], &bare["items"], &bare["links"]),
        (&json!(1), &json!([]), &json!([]))
    );

    // Items list by type with numeric sorting; Zoe is not live.
    let listed = get("/items?type=teacher&sort=field.rank".into()).await;
    assert_eq!(
        (&listed["total"], names(&listed["items"])),
        (&json!(2), vec!["Jonas", "Mette"])
    );
    assert_eq!(
        (names(&listed["related"]), &listed["links"]),
        (vec!["Aarhus"], &about_link)
    );
    let page = get("/items?type=teacher&sort=-name&limit=1&fields=rank".into()).await;
    assert_eq!(
        (&page["total"], names(&page["items"])),
        (&json!(2), vec!["Mette"])
    );
    assert_eq!(
        (&page["items"][0]["fields"], &page["related"]),
        (&json!({"rank":10}), &json!([]))
    );
    let there = get(format!("/items?field.location={aarhus}&field.rank.gt=9")).await;
    assert_eq!(names(&there["items"]), ["Mette"]);
    let one = get(format!("/items/{mette}")).await;
    assert_eq!(
        (&one["item"]["name"], names(&one["related"])),
        (&json!("Mette"), vec!["Aarhus"])
    );
    assert_eq!(status(format!("/items/{zoe}")).await, StatusCode::NOT_FOUND);

    // Mette's draft gets a new name and Aarhus stays as published.
    let draft = json!({"id":mette, "type_id":"teacher", "name":"Mette Holm", "fields":{"location":aarhus},
        "revision":1, "published_revision":1});
    admin_call(&app, "PUT", &format!("{items}/{mette}"), Some(draft)).await;
    let mut tokens = Vec::new();
    for query in ["", "?edit=true"] {
        let link = admin_call(
            &app,
            "POST",
            &format!("/api/admin/pages/{law}/preview{query}"),
            None,
        )
        .await;
        tokens.push(link["token"].as_str().unwrap().to_owned());
    }
    let shared = get(format!("/preview?token={}", tokens[0])).await;
    assert_eq!(names(&shared["items"]), ["Aarhus", "Jonas", "Mette"]);
    let editing = get(format!("/preview?token={}", tokens[1])).await;
    let mut marks: Vec<_> = editing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap(),
                i["unpublished"].as_bool().unwrap_or(false),
            )
        })
        .collect();
    marks.sort();
    assert_eq!(
        marks,
        [
            ("Aarhus", false),
            ("Jonas", false),
            ("Mette Holm", true),
            ("Zoe", true)
        ]
    );
    // What an app loads outside the page follows the same token.
    assert_eq!(
        get(format!("/items/{mette}?token={}", tokens[0])).await["item"]["name"],
        "Mette"
    );
    assert_eq!(
        get(format!("/items/{mette}?token={}", tokens[1])).await["item"]["name"],
        "Mette Holm"
    );
    assert_eq!(
        status(format!("/items/{zoe}?token={}", tokens[0])).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(format!("/items?type=teacher&token={}", tokens[1])).await["total"],
        3
    );
    for uri in [
        format!("/items/{mette}?token=1.2.3"),
        "/items?token=".into(),
    ] {
        assert_eq!(status(uri).await, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn shared_items_go_live_through_review_and_protect_what_they_use() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let as_member = |member: &'static str, method: &'static str, uri: String, body: Value| {
        let scoped = scoped.clone();
        async move { call(&scoped, method, &uri, Some(member), Some(&body)).await }
    };
    let media: Value = read(upload(&app.app, &app.cookie, "m.png", PNG.to_vec()).await).await;
    let about = create_test_page(&app, "/about").await.id.to_string();
    let kind =
        |fields: Value| json!({"id":"promo", "name":"Promo", "description":"", "fields":fields});
    let fields = json!([
        {"name":"image", "label":"Image", "kind":"media", "required":false},
        {"name":"link", "label":"Link", "kind":"page", "required":false}]);
    // Only administrators define types.
    let response = as_member(
        "editor",
        "POST",
        "/api/admin/item-types".into(),
        kind(fields.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    admin_call(
        &app,
        "POST",
        "/api/admin/item-types",
        Some(kind(fields.clone())),
    )
    .await;

    // An editor can create and submit an item, but not put it live.
    let promo =
        json!({"type_id":"promo", "name":"Join", "fields":{"image":media["id"], "link":about}});
    let response = as_member("editor", "POST", "/api/admin/items".into(), promo).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut item: Value = read(response).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    for (method, action) in [("POST", "/publish"), ("POST", "/unpublish"), ("DELETE", "")] {
        let response = as_member(
            "editor",
            method,
            format!("{url}{action}"),
            json!({"revision":1}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
    }
    let submit = |revision: i64| {
        as_member(
            "editor",
            "POST",
            format!("{url}/submit"),
            json!({"revision":revision}),
        )
    };
    let first: Value = read(submit(1).await).await;
    let decide = |member: &'static str, review: &Value| {
        let body = json!({"revision":review["content"]["item"]["revision"], "submission_id":review["submission_id"],
            "approve":true, "feedback":""});
        as_member(member, "POST", format!("{url}/review"), body)
    };
    assert_eq!(
        decide("editor", &first).await.status(),
        StatusCode::FORBIDDEN
    );

    // Editing after submission makes the old approval stale, even once resubmitted.
    item["fields"] = json!({});
    item = admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        decide("reviewer", &first).await.status(),
        StatusCode::CONFLICT
    );

    // The draft let go of the image and page. The pending review still holds the image.
    let image = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
    let page = format!("/api/admin/pages/{about}");
    assert_eq!(
        send(&app, "DELETE", &image, None).await,
        StatusCode::CONFLICT
    );
    item["fields"] = json!({"image":media["id"], "link":about});
    item = admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        send(&app, "DELETE", &page, None).await,
        StatusCode::CONFLICT
    );
    let second: Value = read(submit(3).await).await;
    assert_eq!(
        decide("reviewer", &first).await.status(),
        StatusCode::CONFLICT
    );
    // Saving it again without a change does not.
    let same = admin_call(&app, "PUT", &url, Some(item.clone())).await;
    assert_eq!(same, item);
    assert_eq!(decide("reviewer", &second).await.status(), StatusCode::OK);
    assert_eq!(
        decide("reviewer", &second).await.status(),
        StatusCode::CONFLICT
    );

    // Now only the live version holds the image.
    item["fields"] = json!({"link":about});
    admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        send(&app, "DELETE", &image, None).await,
        StatusCode::CONFLICT
    );

    // A type change that breaks the draft is refused; one that does not leaves history as it was.
    let type_url = "/api/admin/item-types/promo";
    let without_link = kind(json!([fields[0]]));
    assert_eq!(
        send(&app, "PUT", type_url, Some(&without_link)).await,
        StatusCode::BAD_REQUEST
    );
    let without_image = kind(json!([fields[1]]));
    assert_eq!(
        send(&app, "PUT", type_url, Some(&without_image)).await,
        StatusCode::OK
    );
    assert_eq!(
        send(&app, "DELETE", type_url, None).await,
        StatusCode::CONFLICT
    );
    let history = admin_call(&app, "GET", &format!("{url}/history"), None).await;
    let events: Vec<_> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["event"].as_str().unwrap(),
                e["revision"].as_i64().unwrap(),
                e["by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        events,
        [
            ("published", 3, "reviewer"),
            ("approved", 3, "reviewer"),
            ("submitted", 3, "editor"),
            ("submitted", 1, "editor")
        ]
    );
    let version = admin_call(
        &app,
        "GET",
        &format!("{url}/history/{}", history[0]["id"]),
        None,
    )
    .await;
    assert_eq!(version["content"]["item"]["fields"]["image"], media["id"]);
    assert_eq!(version["content"]["item_type"]["fields"], fields);

    // It went offline once, at the revision that was live and not at the newer draft's.
    for _ in 0..2 {
        admin_call(&app, "POST", &format!("{url}/unpublish"), None).await;
    }
    let history = admin_call(&app, "GET", &format!("{url}/history"), None).await;
    assert_eq!(history.as_array().unwrap().len(), 5);
    assert_eq!(history[0]["event"], "unpublished");
    assert_eq!(history[0]["revision"], 3);
    assert_eq!(history[0]["by"], "admin");
}

#[tokio::test]
async fn packages_carry_the_items_pages_reach_and_git_syncs_their_types() {
    use baddiecore::serialization::{pull, push};
    let source = setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    create_id(
        &source,
        types,
        json!({"name":"Location", "description":"", "fields":[
        {"name":"page", "label":"Page", "kind":"page", "required":false}]}),
    )
    .await;
    create_id(&source, types, json!({"name":"Teacher", "description":"", "fields":[
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}]})).await;
    create_id(
        &source,
        types,
        json!({"name":"Unused", "description":"", "fields":[]}),
    )
    .await;
    let template = create_id(&source, "/api/admin/templates", json!({"name":"Course", "description":"", "regions":[], "fields":[
        {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}]})).await;
    let law = create_id(
        &source,
        "/api/admin/pages",
        json!({"title":"Law", "slug":"/law", "template_id":template}),
    )
    .await;
    // The location links to the page, and the page reaches the location.
    let aarhus = create_id(
        &source,
        items,
        json!({"type_id":"location", "name":"Aarhus", "fields":{"page":law}}),
    )
    .await;
    let mette = create_id(
        &source,
        items,
        json!({"type_id":"teacher", "name":"Mette", "fields":{"location":aarhus}}),
    )
    .await;
    let jonas = create_id(&source, items, json!({"type_id":"teacher", "name":"Jonas"})).await;
    let mut page = serde_json::to_value(find_page(&source, &law).await).unwrap();
    page["fields"]["teachers"] = json!([mette]);
    admin_call(
        &source,
        "PUT",
        &format!("/api/admin/pages/{law}"),
        Some(page),
    )
    .await;

    let package = export_package(&source, "/law").await;
    let mut wanted = vec![
        format!("items/{aarhus}.yaml"),
        format!("items/{mette}.yaml"),
        "item-types/location.yaml".into(),
        "item-types/teacher.yaml".into(),
    ];
    wanted.sort();
    let names = package_names(&package);
    let shared: Vec<_> = names
        .iter()
        .filter(|n| n.starts_with("item"))
        .cloned()
        .collect();
    assert_eq!(shared, wanted);
    // The whole site brings items that no page uses, such as a footer.
    assert!(
        package_names(&export_package(&source, "/").await).contains(&format!("items/{jonas}.yaml"))
    );

    let target = setup().await;
    let install = |bytes: Vec<u8>| {
        let target = &target;
        async move {
            raw_call(
                &target.app,
                "POST",
                "/api/admin/package",
                &target.cookie,
                bytes,
            )
            .await
        }
    };
    let result: Value = read(install(package.clone()).await).await;
    assert_eq!(
        (
            &result["item_types_added"],
            &result["items_created"],
            &result["created"]
        ),
        (&json!(2), &json!(2), &json!(["/law"]))
    );
    let result: Value = read(install(package.clone()).await).await;
    assert_eq!(
        (
            &result["item_types_added"],
            &result["items_created"],
            &result["items_updated"]
        ),
        (&json!(0), &json!(0), &json!(0))
    );
    let state = bootstrap(&target).await;
    assert!(
        state
            .items
            .iter()
            .all(|i| (i.revision, i.published_revision) == (1, None))
    );
    // The installed draft counts as a use, and a package cannot change an item's type.
    assert_eq!(
        send(&target, "DELETE", &format!("{items}/{mette}"), None).await,
        StatusCode::CONFLICT
    );
    let changed = repack(&package, |files| {
        let file = files.get_mut(&format!("items/{mette}.yaml")).unwrap();
        file["data"]["type_id"] = json!("location");
        file["data"]["fields"] = json!({});
    });
    assert_eq!(install(changed).await.status(), StatusCode::BAD_REQUEST);
    let renamed = repack(&package, |files| {
        files.get_mut(&format!("items/{mette}.yaml")).unwrap()["data"]["name"] =
            json!("Mette Holm");
    });
    let result: Value = read(install(renamed).await).await;
    assert_eq!(
        (&result["items_updated"], &result["unchanged"]),
        (&json!(1), &json!(["/law"]))
    );

    // Git holds types, never items. A type file that would break a draft is refused whole.
    let pool = mysql::Pool::new(target.db.url.as_str()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    assert!(dir.path().join("item-types/teacher.yaml").exists());
    assert!(!dir.path().join("items").exists());
    let teacher = dir.path().join("item-types/teacher.yaml");
    let before = std::fs::read(&teacher).unwrap();
    edit_yaml(&teacher, |t| t["fields"] = json!([]));
    assert!(
        push(&pool, dir.path(), false, false)
            .unwrap_err()
            .0
            .contains("location")
    );
    std::fs::write(&teacher, before).unwrap();

    // New types may accept each other in either order, and leave together.
    let link = |to: &str| json!([{"name":"next", "label":"Next", "kind":"item", "required":false, "item_types":[to]}]);
    let file = |id: &str| dir.path().join(format!("item-types/{id}.yaml"));
    for (id, to) in [("a", "z"), ("z", "a")] {
        let value = json!({"schema_version":2, "kind":"item_type",
            "data":{"id":id, "name":id, "description":"", "fields":link(to)}});
        std::fs::write(file(id), serde_yaml_ng::to_string(&value).unwrap()).unwrap();
    }
    push(&pool, dir.path(), false, false).unwrap();
    assert_eq!(bootstrap(&target).await.item_types.len(), 4);
    std::fs::remove_file(file("z")).unwrap();
    assert!(
        push(&pool, dir.path(), false, false)
            .unwrap_err()
            .0
            .contains("item type z is still used")
    );
    std::fs::remove_file(file("a")).unwrap();
    push(&pool, dir.path(), false, false).unwrap();
    assert_eq!(bootstrap(&target).await.item_types.len(), 2);
}

#[tokio::test]
async fn agents_draft_shared_items_and_never_publish_them() {
    let app = mcp_setup().await;
    members(&app).await;
    let admin = agent_token(&app, &app.cookie, true).await;
    let editor = sign_in_as(&app, "editor").await;
    let token = agent_token(&app, &editor, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);
    let kind = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"bio", "label":"Bio", "kind":"richtext", "required":false},
        {"name":"friends", "label":"Friends", "kind":"items", "required":false, "item_types":["teacher"]}]});
    assert!(
        run("save_item_type", kind.clone())
            .await
            .unwrap_err()
            .contains("Permission denied")
    );
    let saved = tool(&app, &admin, "save_item_type", kind).await.unwrap();
    assert_eq!(saved["item_type"]["id"], "teacher");
    let schema = run("get_schema", json!({})).await.unwrap();
    assert_eq!(schema["item_types"][0]["revision"], saved["revision"]);

    let bio = json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":"Teaches tax law"}]}]});
    let created = run(
        "save_item",
        json!({"type_id":"teacher", "name":"Mette", "fields":{"bio":bio}}),
    )
    .await
    .unwrap();
    let id = created["id"].as_str().unwrap();
    let friend = json!({"type_id":"teacher", "name":"Jonas", "fields":{"friends":[id]}});
    run("save_item", friend).await.unwrap();
    let change = json!({"id":id, "revision":1, "type_id":"teacher", "name":"Mette Holm", "fields":{"bio":bio}});
    assert_eq!(
        run("save_item", change.clone()).await.unwrap()["revision"],
        2
    );
    assert!(
        run("save_item", change)
            .await
            .unwrap_err()
            .contains("newer revision")
    );

    let listed = run("list_items", json!({"type_id":"teacher", "query":"holm"}))
        .await
        .unwrap();
    assert_eq!(
        (&listed["total"], &listed["items"][0]["status"]),
        (&json!(1), &json!("not_published"))
    );
    // The words are Mette's; the ID that Jonas holds is not text.
    let found = run("search", json!({"query":"TAX law"})).await.unwrap();
    assert_eq!(
        (&found["total"], &found["results"][0]["item_id"]),
        (&json!(1), &json!(id))
    );
    assert_eq!(
        run("search", json!({"query":id})).await.unwrap()["total"],
        0
    );

    let submission = json!({"id":id, "revision":2, "message":"New room"});
    let review = run("submit_item_for_review", submission).await.unwrap();
    assert_eq!(
        (&review["status"], &review["message"]),
        (&json!("submitted"), &json!("New room"))
    );
    let read = run("get_item", json!({"id":id})).await.unwrap();
    assert_eq!(
        (
            &read["item"]["published_revision"],
            &read["review"]["revision"],
            &read["live_uses"]["pages"]
        ),
        (&Value::Null, &json!(2), &json!([]))
    );
}

fn placed(id: &str, type_id: &str, region: &str, parent: Option<&str>) -> Value {
    let mut component =
        json!({"id": id, "type_id": type_id, "region": region, "fields": {"title": id}});
    if let Some(parent) = parent {
        component["parent"] = json!(parent);
    }
    component
}

fn component_ids(content: &Value) -> Vec<&str> {
    let components = content["page"]["components"].as_array().unwrap();
    components
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect()
}

/// Registers an accordion whose sections hold text, or accordions again, and allows it on
/// the homepage. A section's region has the name of the template's, to catch mix-ups.
async fn allow_accordions(app: &TestApp) {
    let title = json!([{"name": "title", "label": "Title", "kind": "text", "required": true}]);
    let kind = |id: &str, regions: Value| {
        json!({"id": id, "name": id, "description": "", "renderer": "external",
            "fields": title, "regions": regions})
    };
    let sections =
        json!([{"name": "sections", "allowed_component_types": ["section"], "max_components": 3}]);
    let main = json!([{"name": "main", "allowed_component_types": ["text", "accordion"], "max_components": 2}]);
    for (id, regions, expected) in [
        // Types that allow each other: the first is registered again once the second exists.
        ("accordion", sections.clone(), StatusCode::BAD_REQUEST),
        ("accordion", json!([]), StatusCode::CREATED),
        ("section", main, StatusCode::CREATED),
        ("accordion", sections, StatusCode::OK),
    ] {
        let uri = format!("/api/headless/component-types/{id}");
        let response = key_call(
            &app.app,
            "PUT",
            &uri,
            COMPONENT_KEY,
            Some(&kind(id, regions)),
        )
        .await;
        assert_eq!(response.status(), expected, "{id}");
    }
    let mut homepage = serde_json::to_value(template(app, "homepage").await.unwrap()).unwrap();
    homepage["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("accordion"));
    admin_call(app, "PUT", "/api/admin/templates/homepage", Some(homepage)).await;
}

#[tokio::test]
async fn components_nest_by_the_rules_of_their_parents_regions() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    let mut save = async |components: Vec<Value>| -> Result<(), String> {
        home["components"] = json!(components);
        let uri = "/api/admin/pages/home";
        let response = call(&app.app, "PUT", uri, Some(&app.cookie), Some(&home)).await;
        let status = response.status();
        let body: Value = read(response).await;
        if status == StatusCode::OK {
            assert_eq!(body["components"], home["components"]);
            home = body;
            return Ok(());
        }
        assert_eq!(status, StatusCode::BAD_REQUEST);
        Err(body["error"].as_str().unwrap().to_owned())
    };
    let (acc, one, two) = (
        placed("acc", "accordion", "main", None),
        placed("one", "section", "sections", Some("acc")),
        placed("two", "section", "sections", Some("acc")),
    );
    let text = |id: &str, parent: &str| placed(id, "text", "main", Some(parent));
    // Each section may hold two, whatever the other holds. A child may come before its parent.
    save(vec![
        text("a", "one"),
        text("b", "one"),
        text("c", "two"),
        text("d", "two"),
        two.clone(),
        one.clone(),
        acc.clone(),
    ])
    .await
    .unwrap();
    let section = |id: &str, parent: &str| placed(id, "section", "sections", Some(parent));
    let accordion = |id: &str, parent: &str| placed(id, "accordion", "main", Some(parent));
    let five = vec![
        acc.clone(),
        one.clone(),
        accordion("in", "one"),
        section("deep", "in"),
        text("last", "deep"),
    ];
    save(five.clone()).await.unwrap();
    let with = |more: Value| five.iter().cloned().chain([more]).collect::<Vec<_>>();
    let mut six = five.clone();
    six[4] = accordion("last", "deep");
    six.push(section("six", "last"));
    for (components, message) in [
        (six, "more than 5 levels deep"),
        (
            with(text("x", "gone")),
            "inside gone, which is not on the page",
        ),
        (
            with(placed("x", "text", "sections", Some("acc"))),
            "not allowed in region sections",
        ),
        (
            with(placed("x", "text", "aside", Some("one"))),
            "unknown region: aside",
        ),
        // "sections" is a region of the accordion, not of the page.
        (
            with(placed("x", "section", "sections", None)),
            "unknown region: sections",
        ),
        (
            vec![
                acc.clone(),
                one.clone(),
                text("a", "one"),
                text("b", "one"),
                text("c", "one"),
            ],
            "region main exceeds maximum",
        ),
        (
            vec![accordion("p", "q"), section("q", "p")],
            "or inside itself",
        ),
    ] {
        let error = save(components).await.unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    // A type that others allow, and a region that a draft fills, both stay.
    let deleted = send(&app, "DELETE", "/api/admin/component-types/section", None).await;
    assert_eq!(deleted, StatusCode::CONFLICT);
    let uri = "/api/headless/component-types/section";
    let bare = json!({"id": "section", "name": "section", "description": "", "renderer": "external",
        "fields": [{"name": "title", "label": "Title", "kind": "text", "required": true}]});
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&bare)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn hiding_a_component_takes_everything_inside_it_off_each_version() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let uri = "/api/admin/pages/home";
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    home["components"] = json!([
        placed("inner", "text", "main", Some("one")),
        placed("moved", "text", "main", Some("one")),
        placed("one", "section", "sections", Some("acc")),
        placed("acc", "accordion", "main", None),
        placed("after", "text", "main", None),
    ]);
    let mut home = admin_call(&app, "PUT", uri, Some(home)).await;
    let revision = json!({"revision": home["revision"]});
    let publish = "/api/admin/pages/home/publish";
    admin_call(&app, "POST", publish, Some(revision)).await;
    let live = async || -> Value {
        let uri = "/api/headless/content?slug=/";
        read(key_call(&app.app, "GET", uri, CONTENT_KEY, None).await).await
    };
    let content = live().await;
    assert_eq!(content["page"]["components"][0]["parent"], "one");
    assert!(content["page"]["components"][3].get("parent").is_none());
    let types = content["component_types"].as_array().unwrap();
    let section = types.iter().find(|t| t["id"] == "section").unwrap();
    assert_eq!(section["regions"][0]["name"], "main");

    // The draft moves a component out, but the live version still has it in the section.
    home["components"][1]
        .as_object_mut()
        .unwrap()
        .remove("parent");
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let mut home = admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/components/acc/unpublish",
        Some(json!({"revision": home["revision"]})),
    )
    .await;
    let content = live().await;
    assert_eq!(component_ids(&content), ["after"]);
    assert_eq!(content["component_types"].as_array().unwrap().len(), 1);

    // Only the accordion is marked, so showing it again brings back what is inside it.
    let hidden = |page: &Value| -> Vec<String> {
        let components = page["components"].as_array().unwrap().iter();
        let hidden = components.filter(|c| c["hidden"] == true);
        hidden.map(|c| c["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(hidden(&home), ["acc"]);
    let submit = "/api/admin/pages/home/submit";
    let revision = json!({"revision": home["revision"]});
    let review = admin_call(&app, "POST", submit, Some(revision.clone())).await;
    assert_eq!(component_ids(&review["content"]), ["moved", "after"]);
    admin_call(&app, "POST", publish, Some(revision)).await;
    assert_eq!(component_ids(&live().await), ["moved", "after"]);
    home["components"][3]["hidden"] = json!(false);
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let revision = json!({"revision": home["revision"]});
    admin_call(&app, "POST", publish, Some(revision)).await;
    assert_eq!(component_ids(&live().await).len(), 5);
}

#[tokio::test]
async fn a_file_that_only_a_nested_component_links_to_is_kept_and_must_exist() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let pdf: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "prices.pdf", PDF.to_vec()).await).await;
    let uri = "/api/admin/pages/home";
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    let with_link = |href: &str| {
        let mut text = placed("inner", "text", "main", Some("one"));
        text["fields"]["body"] = json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Prices","marks":[{"type":"link","attrs":{"href":href}}]}]}]})
        .to_string()
        .into();
        json!([
            text,
            placed("one", "section", "sections", Some("acc")),
            placed("acc", "accordion", "main", None),
        ])
    };
    home["components"] = with_link("/media/00000000-0000-4000-8000-000000000000/gone.pdf");
    assert_eq!(
        send(&app, "PUT", uri, Some(&home)).await,
        StatusCode::BAD_REQUEST
    );
    home["components"] = with_link(&pdf.path());
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let media = format!("/api/admin/media/{}", pdf.id.as_str());
    assert_eq!(
        send(&app, "DELETE", &media, None).await,
        StatusCode::CONFLICT
    );
    let revision = json!({"revision": home["revision"]});
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(revision),
    )
    .await;
    let live = "/api/headless/content?slug=/";
    let content: Content = read(key_call(&app.app, "GET", live, CONTENT_KEY, None).await).await;
    assert_eq!(content.media, vec![pdf]);
}

#[tokio::test]
async fn nested_types_travel_in_packages_git_and_the_agents_schema() {
    use baddiecore::serialization::{pull, push};
    let source = headless_setup().await;
    allow_accordions(&source).await;
    let mut home = serde_json::to_value(find_page(&source, "home").await).unwrap();
    home["components"] = json!([
        placed("acc", "accordion", "main", None),
        placed("one", "section", "sections", Some("acc")),
        placed("inner", "text", "main", Some("one")),
    ]);
    let home = admin_call(&source, "PUT", "/api/admin/pages/home", Some(home)).await;
    let package = export_package(&source, "/").await;
    // No template allows a section; the accordion does.
    assert!(package_names(&package).contains(&"component-types/section.yaml".to_owned()));
    let target = setup().await;
    let mut homepage = package_entries(&package)["templates/homepage.yaml"].clone();
    homepage["data"]["id"] = json!("accordions");
    let package = repack(&package, |entries| {
        entries.remove("templates/homepage.yaml");
        entries.insert("templates/accordions.yaml".into(), homepage);
        entries.get_mut("pages/home.yaml").unwrap()["data"]["template_id"] = json!("accordions");
    });
    let uri = "/api/admin/package";
    let response = raw_call(&target.app, "POST", uri, &target.cookie, package).await;
    assert_eq!(response.status(), StatusCode::OK);
    let installed = serde_json::to_value(find_page(&target, "home").await).unwrap();
    assert_eq!(installed["components"], home["components"]);

    // Types that allow each other are created and deleted together.
    let (a, b) = (setup().await, setup().await);
    allow_types(&a).await;
    let pool = |app: &TestApp| Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    pull(&pool(&a), directory.path(), false).unwrap();
    push(&pool(&b), directory.path(), false, false).unwrap();
    let types = bootstrap(&b).await.component_types;
    let left = types.iter().find(|t| t.id == "left").unwrap();
    assert_eq!(left.regions[0].allowed_component_types[0], "right");
    for name in ["left", "right"] {
        let path = directory
            .path()
            .join(format!("component-types/{name}.yaml"));
        std::fs::remove_file(path).unwrap();
    }
    push(&pool(&b), directory.path(), false, false).unwrap();
    let types = bootstrap(&b).await.component_types;
    assert!(types.iter().all(|t| t.id != "left" && t.id != "right"));

    let app = mcp_setup().await;
    allow_types(&app).await;
    let token = agent_token(&app, &app.cookie, true).await;
    let mut homepage = serde_json::to_value(template(&app, "homepage").await.unwrap()).unwrap();
    homepage["regions"][0]["allowed_component_types"] = json!(["left"]);
    homepage["id"] = json!("small");
    let small = admin_call(&app, "POST", "/api/admin/templates", Some(homepage)).await;
    let query = json!({"template_id": small["id"]});
    let schema = tool(&app, &token, "get_schema", query).await.unwrap();
    let types = schema["component_types"].as_array().unwrap();
    assert_eq!(types.len(), 2, "{types:?}");
}

/// Two component types, each allowed inside the other.
async fn allow_types(app: &TestApp) {
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    for (id, other) in [("left", "right"), ("right", "left")] {
        let data = json!({"id": id, "name": id, "description": "", "renderer": "external", "fields": [],
            "regions": [{"name": "in", "allowed_component_types": [other], "max_components": 1}]});
        conn.exec_drop(
            "INSERT INTO component_types(id,data) VALUES(?,?)",
            (id, data.to_string()),
        )
        .unwrap();
    }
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

/// A package of two linked pages and an image that the first one shows.
fn media_package(file: &std::path::Path, title: &str, image: &[u8]) {
    let page = |id: &str, slug: &str, title: &str, fields: Value| {
        json!({"schema_version":2,"kind":"page","data":{"id":id,"title":title,"slug":slug,
            "template_id":"homepage","components":[
                {"id":"hero","type_id":"hero","region":"main","fields":fields}]}})
    };
    let first = page(
        "first",
        "/first",
        title,
        json!({"title":"First","image":IMPORTED_IMAGE}),
    );
    let second = page("second", "/second", "Second", json!({"title":"Second"}));
    let media = json!({"schema_version":2,"kind":"media","data":{
        "id":IMPORTED_IMAGE,"filename":"cover.png","alt":"A cover","folder":" Covers "}});
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
    let mut add = |name: &str, bytes: &[u8]| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, bytes).unwrap();
    };
    for (name, value) in [
        ("pages/first.yaml".to_owned(), first),
        ("pages/second.yaml".to_owned(), second),
        (format!("media/{IMPORTED_IMAGE}.yaml"), media),
    ] {
        add(&name, serde_yaml_ng::to_string(&value).unwrap().as_bytes());
    }
    add(&format!("media/{IMPORTED_IMAGE}"), image);
    zip.finish().unwrap();
}

#[tokio::test]
async fn file_imports_bring_media_and_keep_later_edits() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    let stored_image = store.join(IMPORTED_IMAGE);
    let title = async |id: &str| find_page(&app, id).await.title;
    media_package(&file, "First", PNG);

    // Without --apply the import only reports.
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    let (ok, text) = package_cli(&app, &store, &["import", name]);
    assert!(ok, "{text}");
    assert!(text.contains("added     page /first") && text.contains("3 added"));
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    assert!(!stored_image.exists());

    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    assert_eq!(std::fs::read(&stored_image).unwrap(), PNG);
    let page = find_page(&app, "first").await;
    assert_eq!((page.revision, page.published_revision), (1, None));
    let library = bootstrap(&app).await.media;
    assert_eq!(library[0].folder, "Covers");
    assert_eq!(library[0].media.alt, "A cover");
    assert_eq!(library[0].media.size, PNG.len() as i64);
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(text.contains("0 added, 0 modified, 3 unchanged"), "{text}");

    // An editor changes one page; the source then changes the other, then both.
    let mut edited = find_page(&app, "second").await;
    edited.title = "Edited here".into();
    admin_call(
        &app,
        "PUT",
        "/api/admin/pages/second",
        Some(serde_json::to_value(&edited).unwrap()),
    )
    .await;
    // Pulling definitions into a new folder forgets Git's record, not the import's.
    baddiecore::serialization::pull(
        &Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap(),
        &dir.path().join("git"),
        false,
    )
    .unwrap();
    media_package(&file, "First again", PNG);
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(
        text.contains("0 added, 1 modified, 1 unchanged, 1 kept"),
        "{text}"
    );
    assert_eq!(title("first").await, "First again");
    assert_eq!(title("second").await, "Edited here");
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply", "--force"]);
    assert!(text.contains("1 modified"), "{text}");
    assert_eq!(title("second").await, "Second");

    // Browsers keep media for good, so an ID never gets other bytes.
    media_package(&file, "Third", &[PNG, b"longer"].concat());
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains("cover.png"), "{text}");
    assert_eq!(title("first").await, "First again");
    assert_eq!(std::fs::read(&stored_image).unwrap(), PNG);

    // An export carries the media to an installation that lacks it.
    let copy = dir.path().join("copy.zip");
    let copy = copy.to_str().unwrap();
    let (ok, text) = package_cli(&app, &store, &["export", "/first", copy]);
    assert!(ok, "{text}");
    let other = setup().await;
    let other_store = dir.path().join("other");
    let (ok, text) = package_cli(&other, &other_store, &["import", copy, "--apply"]);
    assert!(ok, "{text}");
    assert_eq!(find_page(&other, "first").await.title, "First again");
    assert_eq!(
        std::fs::read(other_store.join(IMPORTED_IMAGE)).unwrap(),
        PNG
    );

    // The browser import cannot store media, so it says where to go.
    let body = std::fs::read(copy).unwrap();
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error: Value = read(response).await;
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("baddiecore import")
    );
}

#[tokio::test]
async fn a_failed_file_import_names_every_problem_and_leaves_no_media() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    media_package(&file, "First", PNG);
    let package = std::fs::read(&file).unwrap();
    // `package_entries` reads YAML only, so change the pages and add the image again.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        if entry_name.starts_with("pages/") {
            let text = String::from_utf8(bytes).unwrap();
            bytes = text
                .replace("fields:", "fields:\n      typo: x")
                .into_bytes();
        }
        zip.start_file(entry_name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, &bytes).unwrap();
    }
    zip.finish().unwrap();
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok);
    assert!(
        text.contains("page /first: unknown field: typo")
            && text.contains("page /second: unknown field: typo"),
        "{text}"
    );
    assert!(!store.join(IMPORTED_IMAGE).exists());
    assert_eq!(bootstrap(&app).await.pages.len(), 1);

    // A page that is in the way is named too.
    let blocker = create_test_page(&app, "/first").await;
    media_package(&file, "First", PNG);
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains(blocker.id.as_str()), "{text}");
}

/// Copies `tests/sitecore`, the made-up magazine, so that a test can change it.
fn copy_export(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_export(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn a_sitecore_export_becomes_pages_items_and_media_and_can_come_again() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let run = |args: &[&str]| package_cli(&app, &dir.path().join("store"), args);
    let (export, mapping) = (path("export"), path("mapping.yaml"));
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sitecore");
    copy_export(&sample, export.as_ref());
    let (ok, text) = run(&["sitecore", "map", &export, &mapping, "--language", "da"]);
    assert!(ok, "{text}");

    let first = path("first.zip");
    let (ok, text) = run(&["sitecore", "convert", &export, &mapping, &first]);
    assert!(ok, "{text}");
    assert!(
        text.contains("6 pages, 5 shared items and 2 media files"),
        "{text}"
    );
    // What has no place in the package is named, with where it was.
    let report = std::fs::read_to_string(format!("{first}.report.md")).unwrap();
    for lost in [
        "Brødtekst: https://video.example/42",
        "/sitecore/content/Magasin/Data/Bruges ikke",
        "/nyheder/artikel-2-ny-på-jobbet → /nyheder/artikel-2-ny-paa-jobbet",
        "### page only for visitors who signed in (1)\n\n- /loen-og-karriere/artikel-3-hoejere-loen\n",
    ] {
        assert!(report.contains(lost), "{lost}: {report}");
    }
    assert!(text.contains("WARNING: not every visitor"), "{text}");
    assert!(!run(&["sitecore", "convert", &export, &mapping, &first]).0);

    let (ok, text) = run(&["import", &first, "--apply"]);
    assert!(ok, "{text}");
    let data = bootstrap(&app).await;
    let at = |slug: &str| {
        let found = data.pages.iter().find(|page| page.slug == slug);
        serde_json::to_value(found.unwrap()).unwrap()
    };
    // The start page takes the place of the starter page, which nobody had edited.
    let home = at("/");
    assert_eq!(
        (&home["id"], &home["title"]),
        (&json!("home"), &json!("Magasinet"))
    );
    assert_eq!(home["seo"]["description"], "Nyt om løn & ledelse");
    assert_eq!(at("/loen-og-karriere")["aliases"], json!(["/loen"]));
    // Its rules kept out visitors who had not signed in.
    let kept_out = at("/loen-og-karriere/artikel-3-hoejere-loen");
    assert_eq!(
        (&home["audience"], &kept_out["audience"]),
        (&json!("public"), &json!("members"))
    );
    let article = at("/loen-og-karriere/artikel-1-bedre-ledelse");
    assert_eq!(home["fields"]["tophistorie"], article["id"]);
    assert_eq!(article["title"], "Artikel 1: Højere løn & bedre ledelse");
    let fields = &article["fields"];
    assert_eq!(fields["manchet"], "Først en linje.\nSå en til.");
    assert_eq!(fields["udgivet"], "2026-01-03");
    assert_eq!(
        (&fields["laesetid"], &fields["laast"]),
        (&json!(2), &json!(true))
    );
    let next = at("/nyheder/artikel-2-ny-paa-jobbet");
    assert_eq!(fields["relaterede"], json!([next["id"]]));
    let text = fields["broedtekst"].as_str().unwrap();
    assert!(
        text.contains(r#""href":"/nyheder/artikel-2-ny-paa-jobbet""#),
        "{text}"
    );
    // The link names the page, so it follows when that page moves.
    assert!(
        text.contains(&format!(r#""page":{}"#, next["id"])),
        "{text}"
    );
    let item = |id: &Value| {
        let found = data.items.iter().find(|item| *id == item.id.as_str());
        found.unwrap().name.clone()
    };
    assert_eq!(item(&fields["skribent"]), "Åse Lund");
    assert_eq!(item(&fields["emner"][1]), "Arbejdsmiljø");
    // Both boxes sit in columns, which come from the template's standard values.
    let components = article["components"].as_array().unwrap();
    let shown: Vec<_> = components
        .iter()
        .map(|c| {
            (
                c["type_id"].as_str().unwrap(),
                c["region"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("faktaboks", "venstre"),
            ("citat", "hoejre"),
            ("kolonner", "main")
        ]
    );
    assert_eq!(components[0]["parent"], components[2]["id"]);
    assert_eq!(
        components[0]["fields"]["laes_mere"],
        "https://statistik.example/tal?aar=2026"
    );
    assert_eq!(components[1]["fields"]["farve"], "blå");
    assert_eq!(data.media.len(), 2);

    // Later, Sitecore has a new title for one article and an editor here has another.
    let mut edited = find_page(&app, next["id"].as_str().unwrap()).await;
    edited.title = "Rettet her".into();
    let uri = format!("/api/admin/pages/{}", edited.id);
    admin_call(&app, "PUT", &uri, Some(json!(edited))).await;
    let file = dir
        .path()
        .join("export/content/Magasin/Forside/Løn og karriere/Artikel 1 Bedre ledelse.yml");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, old.replace("Højere løn & bedre", "Endnu bedre")).unwrap();
    let second = path("second.zip");
    assert!(run(&["sitecore", "convert", &export, &mapping, &second]).0);
    let (ok, text) = run(&["import", &second, "--apply"]);
    assert!(ok, "{text}");
    assert!(text.contains("0 added, 1 modified"), "{text}");
    assert!(text.contains("1 kept"), "{text}");
    let title = async |page: &Value| find_page(&app, page["id"].as_str().unwrap()).await.title;
    assert_eq!(title(&article).await, "Artikel 1: Endnu bedre ledelse");
    assert_eq!(title(&next).await, "Rettet her");
}

#[tokio::test]
async fn reviewers_preview_the_exact_submission_and_the_live_version_it_replaces() {
    let app = headless_setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    let fact = create_id(
        &app,
        types,
        json!({"name":"Fact", "description":"", "fields":[]}),
    )
    .await;
    let template = create_id(&app, "/api/admin/templates", json!({"name":"Story", "description":"", "regions":[],
        "fields":[{"name":"fact", "label":"Fact", "kind":"item", "required":false, "item_types":[fact]}]})).await;
    let item = create_id(&app, items, json!({"type_id":fact, "name":"Live fact"})).await;
    let page = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Live", "slug":"/story", "template_id":template, "fields":{"fact":item}}),
    )
    .await;
    let (page_url, item_url) = (
        format!("/api/admin/pages/{page}"),
        format!("{items}/{item}"),
    );
    let post = |uri: String, body: Value| {
        let app = &app;
        async move { admin_call(app, "POST", &uri, Some(body)).await }
    };
    // Nothing is live yet, so there is no live version to show.
    for uri in [
        format!("{page_url}/preview?live=true"),
        format!("/api/admin/reviews/{page}/preview"),
    ] {
        let body = json!({"submission_id":"s"});
        assert_eq!(
            send(&app, "POST", &uri, Some(&body)).await,
            StatusCode::NOT_FOUND
        );
    }
    for url in [&page_url, &item_url] {
        assert_eq!(
            send(&app, "GET", &format!("{url}/live"), None).await,
            StatusCode::NOT_FOUND
        );
        post(format!("{url}/publish"), json!({"revision":1})).await;
    }
    let edit = |url: String, key: &'static str, value: &'static str| {
        let app = &app;
        async move {
            let mut draft = if key == "title" {
                admin_call(app, "GET", &url, None).await
            } else {
                admin_call(app, "GET", &format!("{url}/live"), None).await["item"].clone()
            };
            draft[key] = json!(value);
            admin_call(app, "PUT", &url, Some(draft)).await
        }
    };
    edit(page_url.clone(), "title", "Submitted").await;
    let review = post(format!("{page_url}/submit"), json!({"revision":2})).await;
    edit(page_url.clone(), "title", "Later edit").await;
    edit(item_url.clone(), "name", "Submitted fact").await;
    let item_review = post(format!("{item_url}/submit"), json!({"revision":2})).await;

    let token = |link: Value| link["token"].as_str().unwrap().to_owned();
    let submitted = |id: &Value| json!({"submission_id":id});
    let review_url = format!("/api/admin/reviews/{page}/preview");
    let review_token = token(post(review_url.clone(), submitted(&review["submission_id"])).await);
    let live_token = token(post(format!("{page_url}/preview?live=true"), json!({})).await);
    let item_token = token(
        post(
            format!("{item_url}/review/preview"),
            json!({"submission_id":item_review["submission_id"], "page_id":page}),
        )
        .await,
    );
    let shown = |token: String| {
        let app = app.app.clone();
        async move {
            let uri = format!("/api/headless/preview?token={token}");
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK);
            let content: Value = read(response).await;
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            (
                text(&content["page"]["title"]),
                text(&content["items"][0]["name"]),
            )
        }
    };
    let pair = |title: &str, fact: &str| (title.to_owned(), fact.to_owned());
    // Approving the page puts it live with the items that are live, not their drafts.
    assert_eq!(
        shown(review_token.clone()).await,
        pair("Submitted", "Live fact")
    );
    assert_eq!(shown(live_token).await, pair("Live", "Live fact"));
    assert_eq!(
        shown(item_token.clone()).await,
        pair("Live", "Submitted fact")
    );
    // An app that loads the item itself, such as a footer, gets the same version.
    for uri in [format!("items/{item}?"), format!("items?type={fact}&")] {
        let uri = format!("/api/headless/{uri}token={item_token}");
        let found: Value = read(key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await).await;
        let found = found.get("item").unwrap_or(&found["items"][0]);
        assert_eq!(found["name"], "Submitted fact");
    }

    // A submission that another replaced never shows as if it were the pending one.
    post(format!("{page_url}/submit"), json!({"revision":3})).await;
    post(format!("{item_url}/submit"), json!({"revision":2})).await;
    for old in [review_token, item_token] {
        let uri = format!("/api/headless/preview?token={old}");
        let response = key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let old = submitted(&review["submission_id"]);
    assert_eq!(
        send(&app, "POST", &review_url, Some(&old)).await,
        StatusCode::CONFLICT
    );

    // A publication from the history still shows as it was, after another replaced it.
    post(format!("{page_url}/publish"), json!({"revision":3})).await;
    let history = admin_call(&app, "GET", &format!("{page_url}/history"), None).await;
    let entry = |event: &str| {
        let entries = history.as_array().unwrap();
        let entry = entries.iter().rfind(|e| e["event"] == event).unwrap();
        format!("{page_url}/history/{}/preview", entry["id"])
    };
    let first = token(post(entry("published"), json!({})).await);
    assert_eq!(shown(first).await, pair("Live", "Live fact"));
    assert_eq!(
        send(&app, "POST", &entry("submitted"), None).await,
        StatusCode::NOT_FOUND
    );
}

/// `scripts/check examples` runs this. It installs four frameworks, so other runs skip it.
#[test]
#[ignore = "installs packages; run scripts/check examples"]
fn examples_show_a_site_from_this_server() {
    use std::process::{Child, Command};
    struct Server(Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = format!("http://127.0.0.1:{port}");
    // Neither process may take settings from the shell, such as a real site's address.
    let command = |program: &str| {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("BADDIE_")) {
            command.env_remove(name);
        }
        command
            .env("BADDIE_ADMIN_PASSWORD", PASSWORD)
            .env("BADDIE_CONTENT_API_KEY", CONTENT_KEY)
            .env("BADDIE_COMPONENT_API_KEY", COMPONENT_KEY);
        command
    };
    let _server = Server(
        command(env!("CARGO_BIN_EXE_baddiecore"))
            .env("DATABASE_URL", &db.url)
            .env("BADDIE_BIND", format!("127.0.0.1:{port}"))
            .env("BADDIE_STATIC", dir.path())
            .env(
                "BADDIE_MEDIA_STORE",
                format!("file://{}", dir.path().display()),
            )
            .env("BADDIE_PREVIEW_URL", "https://site.example/cms-preview")
            .spawn()
            .unwrap(),
    );
    let status = command("node")
        .arg("tests/examples.mjs")
        .args(
            std::env::var("EXAMPLES")
                .iter()
                .flat_map(|only| only.split(' ')),
        )
        .env("CMS_URL", url)
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test]
async fn links_in_rich_text_follow_their_page_everywhere_readers_see_them() {
    let app = headless_setup().await;
    let link = |href: &str, page: &str| {
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[{"type":"link", "attrs":{"href":href, "page":page}}]}
        ]}]})
        .to_string()
    };
    let about = create_test_page(&app, "/about").await;
    let team = link("/about?from=home#team", about.id.as_str());
    let text = json!([{"name":"text", "label":"Text", "kind":"richtext", "required":false}]);
    admin_call(
        &app,
        "POST",
        "/api/admin/item-types",
        Some(json!({"id":"note", "name":"Note", "description":"", "fields":text})),
    )
    .await;
    let note = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":"note", "name":"Note", "fields":{"text":team}}),
    )
    .await;
    let publish = |uri: String, revision: i64| {
        let app = &app;
        async move {
            let body = json!({"revision": revision});
            admin_call(app, "POST", &format!("{uri}/publish"), Some(body)).await
        }
    };
    publish(format!("/api/admin/items/{note}"), 1).await;
    let mut home = find_page(&app, "home").await;
    home.components[0]
        .fields
        .insert("body".into(), team.clone().into());
    let home: Page = serde_json::from_value(
        admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await,
    )
    .unwrap();
    publish("/api/admin/pages/home".into(), home.revision).await;

    // The address of the one link in a value, or None when it is plain text.
    let href = |value: &Value| -> Option<String> {
        let document: Value = serde_json::from_str(value.as_str().unwrap()).unwrap();
        let mark = &document["content"][0]["content"][0]["marks"][0]["attrs"]["href"];
        mark.as_str().map(String::from)
    };
    let get = |uri: String| {
        let app = app.app.clone();
        async move {
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let on_home = |content: Value| href(&content["page"]["components"][0]["fields"]["body"]);
    let seen = || async {
        let public = call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await;
        let item = get(format!("/api/headless/items/{note}")).await;
        let items = get("/api/headless/items?type=note".into()).await;
        [
            on_home(read(public).await),
            on_home(get("/api/headless/content?slug=/".into()).await),
            href(&item["item"]["fields"]["text"]),
            href(&items["items"][0]["fields"]["text"]),
        ]
    };
    let all = |href: &Option<String>| std::array::from_fn::<_, 4, _>(|_| href.clone());
    let previews = || async {
        let mut found = Vec::new();
        for query in ["", "?edit=true"] {
            let uri = format!("/api/admin/pages/home/preview{query}");
            let token = admin_call(&app, "POST", &uri, None).await["token"].clone();
            let uri = format!("/api/headless/preview?token={}", token.as_str().unwrap());
            found.push(on_home(get(uri).await));
        }
        found
    };

    // Readers get plain text while the page is not live. Editors keep seeing the link they made.
    assert_eq!(seen().await, all(&None));
    let written = Some("/about?from=home#team".to_owned());
    assert_eq!(previews().await, [None, written.clone()]);

    publish(format!("/api/admin/pages/{}", about.id), about.revision).await;
    assert_eq!(seen().await, all(&written));

    // The plan for a move knows that these links follow the page, so nobody has to mend them.
    let plan = format!("/api/admin/pages/{}/move?to=/om-os", about.id);
    let plan = admin_call(&app, "GET", &plan, None).await;
    let dependents = plan["dependents"].as_array().unwrap();
    assert_eq!(dependents.len(), 2, "{plan}");
    for dependent in dependents {
        assert_eq!(dependent["picks_page"], true, "{dependent}");
        assert_eq!(dependent["names_path"], false, "{dependent}");
    }

    // Only the page that moves is published again.
    let mut moved = about.clone();
    moved.slug = path("/om-os");
    let uri = format!("/api/admin/pages/{}", about.id);
    let moved: Page =
        serde_json::from_value(admin_call(&app, "PUT", &uri, Some(json!(moved))).await).unwrap();
    assert_eq!(seen().await, all(&written));
    publish(uri, moved.revision).await;
    let now = Some("/om-os?from=home#team".to_owned());
    assert_eq!(seen().await, all(&now));
    assert_eq!(previews().await, [now.clone(), now]);

    // What editors saved, and what a restore brings back, is untouched.
    assert_eq!(
        find_page(&app, "home").await.components[0].fields["body"],
        team
    );
    let history = admin_call(&app, "GET", "/api/admin/pages/home/history", None).await;
    let entry = &history[0]["id"];
    let version = admin_call(
        &app,
        "GET",
        &format!("/api/admin/pages/home/history/{entry}"),
        None,
    )
    .await;
    assert_eq!(on_home(version["content"].clone()), written);
}
