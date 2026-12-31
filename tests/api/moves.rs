//! Moving pages with everything below them.
use super::*;

#[tokio::test]
async fn moving_a_branch_updates_only_descendant_drafts_and_invalidates_stale_saves() {
    let app = setup().await;
    let mut parent = create_test_page(&app, "/about").await;
    let child = create_test_page(&app, "/about/team").await;
    let grandchild = create_test_page(&app, "/about/team/history").await;
    let sibling = create_test_page(&app, "/about-us").await;
    go_live(&app, &child).await;
    parent.slug = path("/company");
    save(&app, json!(parent)).await;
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
        send(
            &app,
            "PUT",
            &format!("/api/admin/pages/{}", child.id),
            Some(&json!(child))
        )
        .await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            &app,
            "DELETE",
            &format!("/api/admin/pages/{}", parent.id),
            None
        )
        .await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            &app,
            "DELETE",
            &format!("/api/admin/pages/{}", sibling.id),
            None
        )
        .await,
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

/// The title and path that visitors get at `slug`, or the address they are sent to.
async fn visit(app: &TestApp, slug: &str) -> String {
    let url = format!("/api/content?slug={slug}");
    let (_, body) = ask(app, "GET", &url, Value::Null).await;
    match body["page"]["title"].as_str() {
        Some(title) => format!("{title} at {}", body["page"]["slug"].as_str().unwrap()),
        None => body["moved_to"].as_str().unwrap_or("404").into(),
    }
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
async fn a_page_live_elsewhere_stays_there_when_the_section_it_joined_moves() {
    let app = setup().await;
    let section = create_test_page(&app, "/magazine").await;
    go_live(&app, &section).await;
    // One address is shorter than the section's, the other longer.
    for elsewhere in ["/tea", "/tea-and-coffee"] {
        let page = create_test_page(&app, elsewhere).await;
        go_live(&app, &page).await;
        let mut joined = json!(draft(&app, &page).await);
        joined["slug"] = json!(format!("/magazine{elsewhere}"));
        save(&app, joined).await;
    }
    let (status, body) = move_section(&app, &section, "/weekly", true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(visit(&app, "/magazine").await, "/weekly");
    for elsewhere in ["/tea", "/tea-and-coffee"] {
        assert_eq!(
            visit(&app, elsewhere).await,
            format!("{elsewhere} at {elsewhere}")
        );
        let moved = format!("/weekly{elsewhere}");
        assert!(bootstrap(&app).await.pages.iter().any(|p| p.slug == *moved));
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
    assert_eq!(
        send(
            &app,
            "PUT",
            &format!("/api/admin/pages/{}", parent.id),
            Some(&json!(parent))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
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
            send(
                &app,
                "PUT",
                &format!("/api/admin/pages/{}", parent.id),
                Some(&moved)
            )
            .await,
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
        send(
            &app,
            "PUT",
            &format!("/api/admin/pages/{}", home.id),
            Some(&json!(home))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    // Moving to a missing ancestor can overlap old subtree paths without a real collision.
    let mut nested = create_test_page(&app, "/folder/branch").await;
    let nested_child = create_test_page(&app, "/folder/branch/branch").await;
    nested.slug = path("/folder");
    save(&app, json!(nested)).await;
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
