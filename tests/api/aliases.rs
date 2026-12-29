//! Aliases: other addresses that redirect to a page once it is published.
use super::*;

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
        assert!(body_bytes(response).await.is_empty());
    }
    // The content API names the page's address, and answers every other miss without one.
    for (slug, moved_to) in [
        ("/summer-sale", json!("/shop/campaign-2026")),
        ("/summer-sale/child", Value::Null),
    ] {
        let uri = format!("/api/content?slug={slug}");
        let response = call(&app.app, "GET", &uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = read(response).await;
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

#[tokio::test]
async fn addresses_that_a_save_leaves_alone_stay_closed_to_other_pages() {
    let app = setup().await;
    let mut page = create_test_page(&app, "/first").await;
    page.aliases = vec![path("/old"), path("/older")];
    let mut page = save(&app, json!(page)).await;
    page.title = "Only the title".into();
    let mut page = save(&app, json!(page)).await;

    let other = create_test_page(&app, "/second").await;
    let url = format!("/api/admin/pages/{}", other.id);
    let refuses = async |taken: &str| {
        for (key, value) in [("slug", json!(taken)), ("aliases", json!([taken]))] {
            let mut body = json!(other);
            body[key] = value;
            let (status, answer) = ask(&app, "PUT", &url, body).await;
            assert_eq!(status, StatusCode::CONFLICT, "{key} {taken}: {answer}");
        }
    };
    for taken in ["/first", "/old", "/older"] {
        refuses(taken).await;
    }

    // Giving up one address frees that one only.
    page.aliases = vec![path("/older")];
    save(&app, json!(page)).await;
    for taken in ["/first", "/older"] {
        refuses(taken).await;
    }
    let mut body = json!(other);
    body["aliases"] = json!(["/old"]);
    save(&app, body).await;
}
