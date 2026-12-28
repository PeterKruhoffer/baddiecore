//! Publishing and unpublishing at a set time.
use super::*;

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
