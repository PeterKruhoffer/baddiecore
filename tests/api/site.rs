//! The built-in site and the files it serves: the admin's shell, assets, 404s, SEO and language.
use super::*;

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
        let body = body_bytes(response).await;
        if path == "/admin" {
            assert_eq!(body, b"<html>CMS</html>");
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
    let body = body_bytes(response).await;
    assert_eq!(body, b"<html>CMS</html>");
}

#[tokio::test]
async fn addresses_longer_than_a_file_name_are_pages_or_missing_like_any_other() {
    let app = setup().await;
    std::fs::write(app._dir.path().join("index.html"), "<html>CMS</html>").unwrap();
    let long = format!("/{}", "x".repeat(256));
    for missing in [
        long.clone(),
        format!("/{}", "x/".repeat(4000)),
        format!("/assets{long}"),
        format!("/assets/a{long}"),
    ] {
        let status = send(&app, "GET", &missing, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{} bytes", missing.len());
    }
    let page = create_test_page(&app, &long).await;
    go_live(&app, &page).await;
    assert_eq!(send(&app, "GET", &long, None).await, StatusCode::OK);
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
        let bytes = body_bytes(response).await;
        assert_eq!(bytes, body.as_bytes());
    }
    // A missing asset is an error, not the HTML shell cached for a year.
    let response = get("/assets/app-old.js", "br").await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(response.headers().get(header::CACHE_CONTROL).is_none());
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
    assert_eq!(
        send(
            &app,
            "PUT",
            &format!("/api/admin/pages/{}", page.id),
            Some(&json!(bad))
        )
        .await,
        StatusCode::BAD_REQUEST
    );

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
    assert_eq!(
        send(
            &app,
            "DELETE",
            &format!("/api/admin/media/{}", image.id.as_str()),
            None
        )
        .await,
        StatusCode::CONFLICT
    );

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
    go_live(&app, &home).await;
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
    page = save(&app, json!(page)).await;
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
