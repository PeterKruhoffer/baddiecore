//! What an open admin hears every 15 seconds: news of reviews, who has what open, newer drafts.
use super::*;

const TABS: [&str; 3] = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
    "00000000-0000-4000-8000-000000000003",
];

async fn hear(app: &Router, who: &str, tab: &str, open: Value) -> Value {
    let question = json!({"tab": tab, "open": open});
    let answer = call(
        app,
        "POST",
        "/api/admin/activity",
        Some(who),
        Some(&question),
    )
    .await;
    assert_eq!(answer.status(), StatusCode::OK);
    read(answer).await
}

fn page(id: impl std::fmt::Display) -> Value {
    json!({"kind": "page", "id": id.to_string()})
}

/// Who has what open, as `<member> <id>`.
fn others(answer: &Value) -> Vec<String> {
    let open = answer["open"].as_array().unwrap();
    open.iter()
        .map(|o| {
            format!(
                "{} {}",
                o["by"]["id"].as_str().unwrap(),
                o["id"].as_str().unwrap()
            )
        })
        .collect()
}

#[tokio::test]
async fn activity_changes_with_reviews_and_publications_but_not_with_drafts() {
    let app = setup().await;
    let histories = || async {
        let answer = hear(&app.app, &app.cookie, TABS[0], Value::Null).await;
        (
            answer["page_history"].clone(),
            answer["item_history"].clone(),
        )
    };
    let start = histories().await;
    let mut home = bootstrap(&app).await.pages.remove(0);
    home.title = "Welcome".into();
    let home = save(&app, json!(home)).await;
    assert_eq!(histories().await, start);
    let submission = json!({"revision": home.revision});
    let (status, _) = ask(&app, "POST", "/api/admin/pages/home/submit", submission).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(histories().await, start);
}

#[tokio::test]
async fn members_on_two_servers_see_who_has_the_same_page_open_until_they_leave() {
    let app = setup().await;
    members(&app).await;
    let (one, two) = (member_app(&app), member_app(&app));
    let news = create_test_page(&app, "/news").await.id;
    let on_news = |who: &str| format!("{who} {news}");

    let alone = hear(&one, "reviewer", TABS[0], page(&news)).await;
    assert_eq!(others(&alone), [""; 0]);
    let answer = hear(&two, "editor", TABS[1], page(&news)).await;
    assert_eq!(others(&answer), [on_news("reviewer")]);
    assert_eq!(answer["open"][0]["by"]["name"], "Reviewer");
    // A second tab of the same member hears of the first, and others hear of that member once.
    let own = hear(&two, "editor", TABS[2], page(&news)).await;
    assert_eq!(others(&own), [on_news("editor"), on_news("reviewer")]);
    let answer = hear(&one, "reviewer", TABS[0], page(&news)).await;
    assert_eq!(others(&answer), [on_news("editor")]);

    // Closing one of the two tabs leaves the other; the member goes with the last.
    hear(&two, "editor", TABS[1], Value::Null).await;
    let answer = hear(&one, "reviewer", TABS[0], page(&news)).await;
    assert_eq!(others(&answer), [on_news("editor")]);
    hear(&two, "editor", TABS[2], page("home")).await; // not theirs to open, so they left /news
    let answer = hear(&one, "reviewer", TABS[0], page(&news)).await;
    assert_eq!(others(&answer), [""; 0]);
}

#[tokio::test]
async fn a_tab_that_stops_asking_is_gone_after_two_minutes() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut db = Pool::new(app.db.url.as_str()).unwrap().get_conn().unwrap();
    let mut silent_for = |seconds: i64| {
        db.exec_drop(
            "UPDATE open_tabs SET seen_at=UNIX_TIMESTAMP()-? WHERE member_id='reviewer'",
            (seconds,),
        )
        .unwrap();
    };
    hear(&scoped, "reviewer", TABS[0], page("home")).await;
    silent_for(110);
    let answer = hear(&scoped, "admin", TABS[1], page("home")).await;
    assert_eq!(others(&answer), ["reviewer home"]);
    silent_for(120);
    let answer = hear(&scoped, "admin", TABS[1], page("home")).await;
    assert_eq!(others(&answer), [""; 0]);
    // The laptop woke up.
    hear(&scoped, "reviewer", TABS[0], page("home")).await;
    let answer = hear(&scoped, "admin", TABS[1], page("home")).await;
    assert_eq!(others(&answer), ["reviewer home"]);
}

#[tokio::test]
async fn an_editor_hears_nothing_about_pages_outside_their_grants() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let private = create_test_page(&app, "/private").await.id;
    let news = create_test_page(&app, "/news").await.id;
    hear(&scoped, "reviewer", TABS[0], page(&private)).await;

    let answer = hear(&scoped, "editor", TABS[1], page(&news)).await;
    assert_eq!(others(&answer), [""; 0]);
    let answer = hear(&scoped, "editor", TABS[1], page(&private)).await;
    assert_eq!(answer["draft"], Value::Null);
    assert_eq!(others(&answer), [""; 0]);
    // Asking about it did not put them on it either.
    let answer = hear(&scoped, "reviewer", TABS[0], page(&private)).await;
    assert_eq!(others(&answer), [""; 0]);
}

#[tokio::test]
async fn an_open_page_or_item_hears_of_a_newer_draft_and_who_saved_it() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut news = create_test_page(&app, "/news").await;
    let before = hear(&scoped, "reviewer", TABS[0], page(&news.id)).await;
    assert_eq!(before["draft"]["revision"], news.revision);
    news.title = "Fresh news".into();
    let url = format!("/api/admin/pages/{}", news.id);
    let saved: Page = read(call(&scoped, "PUT", &url, Some("editor"), Some(&news)).await).await;
    let after = hear(&scoped, "reviewer", TABS[0], page(&news.id)).await;
    assert_eq!(after["draft"]["revision"], saved.revision);
    assert!(saved.revision > news.revision);
    assert_eq!(
        after["draft"]["edited_by"],
        json!({"id": "editor", "name": "Editor"})
    );

    let kind = json!({"id": "teacher", "name": "Teacher", "description": "", "fields": []});
    let (status, body) = ask(&app, "POST", "/api/admin/item-types", kind).await;
    assert!(status.is_success(), "{body}");
    let new = json!({"type_id": "teacher", "name": "Anna"});
    let (_, mut item) = ask(&app, "POST", "/api/admin/items", new).await;
    let open = json!({"kind": "item", "id": item["id"]});
    let before = hear(&scoped, "reviewer", TABS[0], open.clone()).await;
    assert_eq!(before["draft"]["revision"], item["revision"]);
    item["name"] = json!("Anna Holm");
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    let (_, saved) = ask(&app, "PUT", &url, item.clone()).await;
    let after = hear(&scoped, "editor", TABS[1], open).await;
    assert_eq!(after["draft"]["revision"], saved["revision"]);
    assert_ne!(saved["revision"], item["revision"]);
    assert_eq!(
        others(&after),
        [format!("reviewer {}", item["id"].as_str().unwrap())]
    );
}
