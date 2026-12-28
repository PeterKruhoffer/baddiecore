//! What visitors read while content changes, the CMS is locked or the database stalls.
use super::*;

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
