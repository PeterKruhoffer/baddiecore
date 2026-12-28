//! Saving, publishing, unpublishing and deleting a page, and the paths it may have.
use super::*;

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
