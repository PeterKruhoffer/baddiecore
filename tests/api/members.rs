//! What members may see and change by role and path.
use super::*;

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
