//! Previews of a draft on the connected site.
use super::*;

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
