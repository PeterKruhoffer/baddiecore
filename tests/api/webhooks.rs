//! Webhooks, and the news that people get about reviews.
use super::*;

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
