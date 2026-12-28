//! Shared items: publishing, listing and tracking what uses them.
use super::*;

/// Everything a model reads about the tools, checked in so that a change to it
/// shows in review. UPDATE_SNAPSHOT=1 rewrites the file.
#[tokio::test]
async fn an_item_counts_as_used_while_the_field_that_names_it_is_an_item_field() {
    let app = headless_setup().await;
    let kind = create_id(
        &app,
        "/api/admin/item-types",
        json!({"name":"Teacher", "description":"", "fields":[]}),
    )
    .await;
    let field = |name: &str, extra: Value| {
        let mut field = json!({"name":name, "label":name, "kind":"text", "required":false});
        for (key, value) in extra.as_object().unwrap() {
            field[key] = value.clone();
        }
        field
    };
    let mut template = json!({"name":"Course", "description":"", "regions":[],
        "fields":[field("rows", json!({"kind":"group", "fields":[field("who", json!({}))]}))]});
    let id = create_id(&app, "/api/admin/templates", template.clone()).await;
    template["id"] = json!(id);
    let item = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":kind, "name":"Mette", "fields":{}}),
    )
    .await;
    create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Law", "slug":"/law", "template_id":id, "fields":{"rows":[{"who":item}]}}),
    )
    .await;
    let mut change = async |who: Value| {
        template["fields"][0]["fields"][0] = who;
        let uri = format!("/api/admin/templates/{id}");
        assert_eq!(
            send(&app, "PUT", &uri, Some(&template)).await,
            StatusCode::OK
        );
    };
    let uri = format!("/api/admin/items/{item}");

    change(field(
        "who",
        json!({"kind":"item", "item_types":[kind.clone()]}),
    ))
    .await;
    assert_eq!(send(&app, "DELETE", &uri, None).await, StatusCode::CONFLICT);
    change(field("who", json!({}))).await;
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn publishing_a_shared_item_changes_every_live_page_that_reaches_it() {
    let (receiver, url) = Receiver::start().await;
    let hooks = || {
        baddiecore::webhooks::Webhooks::new(Some(url.clone()), Some(WEBHOOK_SECRET.into()), None)
            .unwrap()
    };
    let app = setup_with(|state| state.with_webhooks(hooks())).await;
    let worker = AppState::open(&app.db.url, None, false, memory())
        .unwrap()
        .with_webhooks(hooks());
    let items_url = "/api/admin/items";
    let teacher_type = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}
    ]});
    // A field cannot accept a type that does not exist.
    assert_eq!(
        send(&app, "POST", "/api/admin/item-types", Some(&teacher_type)).await,
        StatusCode::BAD_REQUEST
    );
    let location_type = json!({"name":"Location", "description":"", "fields":[]});
    for kind in [location_type, teacher_type] {
        admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    }
    let mut ids = Vec::new();
    for (kind, name) in [
        ("location", "Aarhus"),
        ("teacher", "Mette"),
        ("teacher", "Jonas"),
    ] {
        let fields = match ids.first() {
            Some(aarhus) if name == "Mette" => json!({"location": aarhus}),
            _ => json!({}),
        };
        let item = json!({"type_id":kind, "name":name, "fields":fields});
        let item = admin_call(&app, "POST", items_url, Some(item)).await;
        ids.push(item["id"].as_str().unwrap().to_owned());
    }
    let [aarhus, mette, jonas] = &ids[..] else {
        unreachable!()
    };
    let template = admin_call(
        &app,
        "POST",
        "/api/admin/templates",
        Some(json!({"name":"Team", "description":"", "regions":[], "fields":[
            {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}
        ]})),
    )
    .await;
    let new_page = |teachers: Value| json!({"title":"Team", "slug":"/team", "template_id":template["id"], "fields":{"teachers":teachers}});
    // Wrong type, unknown item, listed twice, wrong shape.
    for bad in [
        json!([aarhus]),
        json!(["nobody"]),
        json!([mette, mette]),
        json!(mette),
    ] {
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages",
                Some(&new_page(bad.clone()))
            )
            .await,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    let mut page = admin_call(
        &app,
        "POST",
        "/api/admin/pages",
        Some(new_page(json!([mette, jonas]))),
    )
    .await;
    let page_url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let revision = |n: i64| Some(json!({"revision": n}));
    admin_call(&app, "POST", &format!("{page_url}/publish"), revision(1)).await;
    // Another page is planned with the same teacher: first as a draft, then with a time.
    let mut plan = new_page(json!([mette]));
    plan["slug"] = json!("/plan");
    plan["title"] = json!("Plan");
    let mut plan = admin_call(&app, "POST", "/api/admin/pages", Some(plan)).await;
    plan["audience"] = json!("members");
    let plan_url = format!("/api/admin/pages/{}", plan["id"].as_str().unwrap());
    let plan = admin_call(&app, "PUT", &plan_url, Some(plan)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let planned = || async {
        let uses = admin_call(&app, "GET", &format!("{items_url}/{mette}/uses"), None).await;
        assert_eq!(
            (&uses["pages"][0]["slug"], &uses["pages"][1]),
            (&json!("/team"), &Value::Null)
        );
        uses["planned"].clone()
    };
    let row = |publish_at: Value| json!({"pages":[{"id":plan, "title":"Plan", "slug":"/plan", "audience":"members", "publish_at":publish_at}], "hidden":0});
    assert_eq!(planned().await, row(Value::Null));
    let tomorrow = unix_now() + 86400;
    let later = json!({"revision":2, "publish_at":tomorrow});
    admin_call(&app, "PUT", &format!("{plan_url}/schedule"), Some(later)).await;
    assert_eq!(planned().await, row(json!(tomorrow)));
    // An editor sees only the pages in their own section, and how many others there are.
    members(&app).await;
    let mut own = new_page(json!([mette]));
    own["slug"] = json!("/other/own");
    let own = create_id(&app, "/api/admin/pages", own).await;
    let uri = format!("{items_url}/{mette}/uses");
    let scoped = member_app(&app);
    let seen: Value = read(call(&scoped, "GET", &uri, Some("editor"), None::<&Value>).await).await;
    assert_eq!((&seen["pages"], &seen["hidden"]), (&json!([]), &json!(1)));
    assert_eq!(seen["planned"]["pages"].as_array().unwrap().len(), 1);
    assert_eq!(seen["planned"]["pages"][0]["id"], own.as_str());
    assert_eq!(seen["planned"]["hidden"], 1);
    assert_eq!(
        send(&app, "DELETE", &format!("/api/admin/pages/{own}"), None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, "DELETE", &plan_url, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(planned().await, json!({"pages":[], "hidden":0}));
    let live = || async {
        let content = read::<Value>(
            call(
                &app.app,
                "GET",
                "/api/content?slug=/team",
                None,
                None::<&Value>,
            )
            .await,
        )
        .await;
        content["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(live().await.is_empty());
    let item_url = |id: &str| format!("{items_url}/{id}");
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(mette)),
        revision(1),
    )
    .await;
    assert_eq!(live().await, ["Mette"]);
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(aarhus)),
        revision(1),
    )
    .await;
    assert_eq!(live().await, ["Aarhus", "Mette"]);
    while worker.deliver_due_webhooks().await.unwrap() > 0 {}
    // The location reaches the page only through the teacher.
    assert_eq!(
        receiver.take()[1..],
        [
            json!({"event":"item.published","item_id":mette,"revision":1,"slug":null,"paths":["/team"]}),
            json!({"event":"item.published","item_id":aarhus,"revision":1,"slug":null,"paths":["/team"]}),
        ]
    );

    // A draft edit stays private, and a stale one is refused.
    let edited = json!({"id":mette, "type_id":"teacher", "name":"Mette Holm", "fields":{},
        "revision":1, "published_revision":null});
    let saved = admin_call(&app, "PUT", &item_url(mette), Some(edited.clone())).await;
    assert_eq!(
        (&saved["revision"], &saved["published_revision"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(
        send(&app, "PUT", &item_url(mette), Some(&edited)).await,
        StatusCode::CONFLICT
    );
    assert_eq!(live().await, ["Aarhus", "Mette"]);
    // Only the live teacher still uses the location, which is enough to keep it.
    assert_eq!(
        send(&app, "DELETE", &item_url(aarhus), None).await,
        StatusCode::CONFLICT
    );

    // The page's draft drops everyone, but its live version still holds them.
    page["fields"]["teachers"] = json!([]);
    let page = admin_call(&app, "PUT", &page_url, Some(page)).await;
    assert_eq!(
        send(&app, "DELETE", &item_url(jonas), None).await,
        StatusCode::CONFLICT
    );

    // Unpublishing the teacher also cuts the location off from the page.
    admin_call(
        &app,
        "POST",
        &format!("{}/unpublish", item_url(mette)),
        None,
    )
    .await;
    assert!(live().await.is_empty());
    admin_call(
        &app,
        "POST",
        &format!("{}/publish", item_url(aarhus)),
        revision(1),
    )
    .await;
    while worker.deliver_due_webhooks().await.unwrap() > 0 {}
    assert_eq!(
        receiver.take(),
        [
            json!({"event":"item.unpublished","item_id":mette,"revision":null,"slug":null,"paths":["/team"]}),
            json!({"event":"item.published","item_id":aarhus,"revision":1,"slug":null,"paths":[]}),
        ]
    );

    // Once the live page lets go too, the items can be deleted.
    admin_call(
        &app,
        "POST",
        &format!("{page_url}/publish"),
        Some(json!({"revision":page["revision"]})),
    )
    .await;
    for id in [jonas, mette, aarhus] {
        assert_eq!(
            send(&app, "DELETE", &item_url(id), None).await,
            StatusCode::NO_CONTENT
        );
    }
}

/// Creates an item type or item and returns its ID.
/// The statements that edit a stored draft are those of older servers.
#[tokio::test]
async fn planned_pages_of_an_item_say_whom_a_draft_is_for_after_an_older_server_saved_it() {
    let app = setup().await;
    let named = json!({"revision":0, "groups":[{"id":"students", "name":"Students"}]});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(named)).await;
    let kind = json!({"name":"Teacher", "description":"", "fields":[]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let items = "/api/admin/items";
    let teacher = json!({"type_id":"teacher", "name":"Mette", "fields":{}});
    let teacher = create_id(&app, items, teacher).await;
    let template = json!({"name":"Team", "description":"",
        "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":9}],
        "fields":[{"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}]});
    let template = create_id(&app, "/api/admin/templates", template).await;

    let students = json!({"groups":["students"]});
    let forget = "JSON_REMOVE(data,'$.audience')";
    let open = "JSON_SET(data,'$.audience','public')";
    let forget_parts = "JSON_REMOVE(data,'$.components[0].shown_to')";
    // Path, audience, whether a part is for members, what an older server stores, and the answer.
    let cases = [
        ("/a-public", json!("public"), false, None, json!("public")),
        (
            "/b-public-saved",
            json!("public"),
            false,
            Some(forget),
            json!("public"),
        ),
        (
            "/c-members",
            json!("members"),
            false,
            None,
            json!("members"),
        ),
        (
            "/d-members-saved",
            json!("members"),
            false,
            Some(forget),
            json!("members"),
        ),
        (
            "/e-members-opened",
            json!("members"),
            false,
            Some(open),
            json!("members"),
        ),
        (
            "/f-students",
            students.clone(),
            false,
            None,
            students.clone(),
        ),
        (
            "/g-students-saved",
            students,
            false,
            Some(forget),
            json!("members"),
        ),
        ("/h-parts", json!("public"), true, None, json!("public")),
        (
            "/i-parts-saved",
            json!("public"),
            true,
            Some(forget_parts),
            json!("members"),
        ),
    ];
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let tomorrow = unix_now() + 86400;
    let mut expected = Vec::new();
    for (slug, audience, parts, stored, answer) in cases {
        let page = json!({"title":slug, "slug":slug, "template_id":template, "fields":{"teachers":[teacher]}});
        let mut page = admin_call(&app, "POST", "/api/admin/pages", Some(page)).await;
        let id = page["id"].as_str().unwrap().to_owned();
        let url = format!("/api/admin/pages/{id}");
        page["audience"] = audience;
        if parts {
            page["components"] = json!([{"id":"m", "type_id":"text", "region":"main",
                "shown_to":"members", "fields":{"title":"M", "body":""}}]);
        }
        let saved = admin_call(&app, "PUT", &url, Some(page)).await;
        // A schedule has a copy of the page, which the older server does not change.
        let later = json!({"revision":saved["revision"], "publish_at":tomorrow});
        admin_call(&app, "PUT", &format!("{url}/schedule"), Some(later)).await;
        if let Some(stored) = stored {
            let edit = format!("UPDATE pages SET data={stored} WHERE id=?");
            old_server.exec_drop(edit, (&id,)).unwrap();
        }
        // The page itself and the list of planned pages must agree.
        assert_eq!(
            admin_call(&app, "GET", &url, None).await["audience"],
            answer,
            "{slug}"
        );
        expected.push(
            json!({"id":id, "title":slug, "slug":slug, "audience":answer, "publish_at":tomorrow}),
        );
    }
    let uses = admin_call(&app, "GET", &format!("{items}/{teacher}/uses"), None).await;
    assert_eq!(uses["planned"], json!({"pages":expected, "hidden":0}));
}

fn names(items: &Value) -> Vec<&str> {
    let items = items.as_array().unwrap();
    items.iter().map(|i| i["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn apps_list_shared_items_and_only_the_editing_preview_shows_their_drafts() {
    let app = headless_setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    create_id(
        &app,
        types,
        json!({"name":"Location", "description":"", "fields":[
        {"name":"page", "label":"Page", "kind":"page", "required":false}]}),
    )
    .await;
    create_id(&app, types, json!({"name":"Teacher", "description":"", "fields":[
        {"name":"rank", "label":"Rank", "kind":"number", "required":false},
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}]})).await;
    let template = create_id(&app, "/api/admin/templates", json!({"name":"Course", "description":"", "regions":[], "fields":[
        {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]},
        {"name":"backup", "label":"Backup", "kind":"item", "required":false, "item_types":["teacher"]}]})).await;
    let about = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"About", "slug":"/about", "template_id":template}),
    )
    .await;
    let aarhus = create_id(
        &app,
        items,
        json!({"type_id":"location", "name":"Aarhus", "fields":{"page":about}}),
    )
    .await;
    let mut teachers = Vec::new();
    for (name, rank) in [("Mette", 10), ("Jonas", 9), ("Zoe", 1)] {
        let mut fields = json!({"rank":rank});
        if name != "Zoe" {
            fields["location"] = json!(aarhus);
        }
        teachers.push(
            create_id(
                &app,
                items,
                json!({"type_id":"teacher", "name":name, "fields":fields}),
            )
            .await,
        );
    }
    let [mette, jonas, zoe] = &teachers[..] else {
        unreachable!()
    };
    let course = |slug: &str, fields: Value| json!({"title":slug, "slug":slug, "template_id":template, "fields":fields});
    let law = create_id(
        &app,
        "/api/admin/pages",
        course("/law", json!({"teachers":[mette, jonas], "backup":zoe})),
    )
    .await;
    let tax = create_id(
        &app,
        "/api/admin/pages",
        course("/tax", json!({"teachers":[jonas]})),
    )
    .await;
    let publish = |uri: String| {
        let app = &app;
        async move { admin_call(app, "POST", &uri, Some(json!({"revision":1}))).await }
    };
    for id in [&about, &law, &tax] {
        publish(format!("/api/admin/pages/{id}/publish")).await;
    }
    // Zoe stays a draft.
    for id in [&aarhus, mette, jonas] {
        publish(format!("{items}/{id}/publish")).await;
    }
    let get = |uri: String| {
        let app = app.app.clone();
        async move {
            let response = key_call(
                &app,
                "GET",
                &format!("/api/headless{uri}"),
                CONTENT_KEY,
                None,
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let status = |uri: String| {
        let app = app.app.clone();
        async move {
            key_call(
                &app,
                "GET",
                &format!("/api/headless{uri}"),
                CONTENT_KEY,
                None,
            )
            .await
            .status()
        }
    };
    let about_link = json!([{"id":about, "slug":"/about", "title":"About", "audience":"public"}]);

    // A page listing filters on any entry of an items field, and brings only
    // the items that the returned fields of the returned pages reach.
    let both = get(format!("/query?field.teachers={jonas}&sort=slug")).await;
    assert_eq!(
        (&both["total"], names(&both["items"])),
        (&json!(2), vec!["Aarhus", "Jonas", "Mette"])
    );
    assert_eq!(both["links"], about_link);
    let second = get(format!("/query?field.teachers={jonas}&sort=slug&offset=1")).await;
    assert_eq!(names(&second["items"]), ["Aarhus", "Jonas"]);
    let bare = get(format!("/query?field.teachers={mette}&fields=backup")).await;
    assert_eq!(
        (&bare["total"], &bare["items"], &bare["links"]),
        (&json!(1), &json!([]), &json!([]))
    );

    // Items list by type with numeric sorting; Zoe is not live.
    let listed = get("/items?type=teacher&sort=field.rank".into()).await;
    assert_eq!(
        (&listed["total"], names(&listed["items"])),
        (&json!(2), vec!["Jonas", "Mette"])
    );
    assert_eq!(
        (names(&listed["related"]), &listed["links"]),
        (vec!["Aarhus"], &about_link)
    );
    let page = get("/items?type=teacher&sort=-name&limit=1&fields=rank".into()).await;
    assert_eq!(
        (&page["total"], names(&page["items"])),
        (&json!(2), vec!["Mette"])
    );
    assert_eq!(
        (&page["items"][0]["fields"], &page["related"]),
        (&json!({"rank":10}), &json!([]))
    );
    let there = get(format!("/items?field.location={aarhus}&field.rank.gt=9")).await;
    assert_eq!(names(&there["items"]), ["Mette"]);
    let one = get(format!("/items/{mette}")).await;
    assert_eq!(
        (&one["item"]["name"], names(&one["related"])),
        (&json!("Mette"), vec!["Aarhus"])
    );
    assert_eq!(status(format!("/items/{zoe}")).await, StatusCode::NOT_FOUND);

    // Mette's draft gets a new name and Aarhus stays as published.
    let draft = json!({"id":mette, "type_id":"teacher", "name":"Mette Holm", "fields":{"location":aarhus},
        "revision":1, "published_revision":1});
    admin_call(&app, "PUT", &format!("{items}/{mette}"), Some(draft)).await;
    let mut tokens = Vec::new();
    for query in ["", "?edit=true"] {
        let link = admin_call(
            &app,
            "POST",
            &format!("/api/admin/pages/{law}/preview{query}"),
            None,
        )
        .await;
        tokens.push(link["token"].as_str().unwrap().to_owned());
    }
    let shared = get(format!("/preview?token={}", tokens[0])).await;
    assert_eq!(names(&shared["items"]), ["Aarhus", "Jonas", "Mette"]);
    let editing = get(format!("/preview?token={}", tokens[1])).await;
    let mut marks: Vec<_> = editing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap(),
                i["unpublished"].as_bool().unwrap_or(false),
            )
        })
        .collect();
    marks.sort();
    assert_eq!(
        marks,
        [
            ("Aarhus", false),
            ("Jonas", false),
            ("Mette Holm", true),
            ("Zoe", true)
        ]
    );
    // What an app loads outside the page follows the same token.
    assert_eq!(
        get(format!("/items/{mette}?token={}", tokens[0])).await["item"]["name"],
        "Mette"
    );
    assert_eq!(
        get(format!("/items/{mette}?token={}", tokens[1])).await["item"]["name"],
        "Mette Holm"
    );
    assert_eq!(
        status(format!("/items/{zoe}?token={}", tokens[0])).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(format!("/items?type=teacher&token={}", tokens[1])).await["total"],
        3
    );
    for uri in [
        format!("/items/{mette}?token=1.2.3"),
        "/items?token=".into(),
    ] {
        assert_eq!(status(uri).await, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn shared_items_go_live_through_review_and_protect_what_they_use() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let as_member = |member: &'static str, method: &'static str, uri: String, body: Value| {
        let scoped = scoped.clone();
        async move { call(&scoped, method, &uri, Some(member), Some(&body)).await }
    };
    let media: Value = read(upload(&app.app, &app.cookie, "m.png", PNG.to_vec()).await).await;
    let about = create_test_page(&app, "/about").await.id.to_string();
    let kind =
        |fields: Value| json!({"id":"promo", "name":"Promo", "description":"", "fields":fields});
    let fields = json!([
        {"name":"image", "label":"Image", "kind":"media", "required":false},
        {"name":"link", "label":"Link", "kind":"page", "required":false}]);
    // Only administrators define types.
    let response = as_member(
        "editor",
        "POST",
        "/api/admin/item-types".into(),
        kind(fields.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    admin_call(
        &app,
        "POST",
        "/api/admin/item-types",
        Some(kind(fields.clone())),
    )
    .await;

    // An editor can create and submit an item, but not put it live.
    let promo =
        json!({"type_id":"promo", "name":"Join", "fields":{"image":media["id"], "link":about}});
    let response = as_member("editor", "POST", "/api/admin/items".into(), promo).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut item: Value = read(response).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    for (method, action) in [("POST", "/publish"), ("POST", "/unpublish"), ("DELETE", "")] {
        let response = as_member(
            "editor",
            method,
            format!("{url}{action}"),
            json!({"revision":1}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
    }
    let submit = |revision: i64| {
        as_member(
            "editor",
            "POST",
            format!("{url}/submit"),
            json!({"revision":revision}),
        )
    };
    let first: Value = read(submit(1).await).await;
    let decide = |member: &'static str, review: &Value| {
        let body = json!({"revision":review["content"]["item"]["revision"], "submission_id":review["submission_id"],
            "approve":true, "feedback":""});
        as_member(member, "POST", format!("{url}/review"), body)
    };
    assert_eq!(
        decide("editor", &first).await.status(),
        StatusCode::FORBIDDEN
    );

    // Editing after submission makes the old approval stale, even once resubmitted.
    item["fields"] = json!({});
    item = admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        decide("reviewer", &first).await.status(),
        StatusCode::CONFLICT
    );

    // The draft let go of the image and page. The pending review still holds the image.
    let image = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
    let page = format!("/api/admin/pages/{about}");
    assert_eq!(
        send(&app, "DELETE", &image, None).await,
        StatusCode::CONFLICT
    );
    item["fields"] = json!({"image":media["id"], "link":about});
    item = admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        send(&app, "DELETE", &page, None).await,
        StatusCode::CONFLICT
    );
    let second: Value = read(submit(3).await).await;
    assert_eq!(
        decide("reviewer", &first).await.status(),
        StatusCode::CONFLICT
    );
    // Saving it again without a change does not.
    let same = admin_call(&app, "PUT", &url, Some(item.clone())).await;
    assert_eq!(same, item);
    assert_eq!(decide("reviewer", &second).await.status(), StatusCode::OK);
    assert_eq!(
        decide("reviewer", &second).await.status(),
        StatusCode::CONFLICT
    );

    // Now only the live version holds the image.
    item["fields"] = json!({"link":about});
    admin_call(&app, "PUT", &url, Some(item)).await;
    assert_eq!(
        send(&app, "DELETE", &image, None).await,
        StatusCode::CONFLICT
    );

    // A type change that breaks the draft is refused; one that does not leaves history as it was.
    let type_url = "/api/admin/item-types/promo";
    let without_link = kind(json!([fields[0]]));
    assert_eq!(
        send(&app, "PUT", type_url, Some(&without_link)).await,
        StatusCode::BAD_REQUEST
    );
    let without_image = kind(json!([fields[1]]));
    assert_eq!(
        send(&app, "PUT", type_url, Some(&without_image)).await,
        StatusCode::OK
    );
    assert_eq!(
        send(&app, "DELETE", type_url, None).await,
        StatusCode::CONFLICT
    );
    let history = admin_call(&app, "GET", &format!("{url}/history"), None).await;
    let events: Vec<_> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["event"].as_str().unwrap(),
                e["revision"].as_i64().unwrap(),
                e["by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        events,
        [
            ("published", 3, "reviewer"),
            ("approved", 3, "reviewer"),
            ("submitted", 3, "editor"),
            ("submitted", 1, "editor")
        ]
    );
    let version = admin_call(
        &app,
        "GET",
        &format!("{url}/history/{}", history[0]["id"]),
        None,
    )
    .await;
    assert_eq!(version["content"]["item"]["fields"]["image"], media["id"]);
    assert_eq!(version["content"]["item_type"]["fields"], fields);

    // It went offline once, at the revision that was live and not at the newer draft's.
    for _ in 0..2 {
        admin_call(&app, "POST", &format!("{url}/unpublish"), None).await;
    }
    let history = admin_call(&app, "GET", &format!("{url}/history"), None).await;
    assert_eq!(history.as_array().unwrap().len(), 5);
    assert_eq!(history[0]["event"], "unpublished");
    assert_eq!(history[0]["revision"], 3);
    assert_eq!(history[0]["by"], "admin");
}

#[tokio::test]
async fn packages_carry_the_items_pages_reach_and_git_syncs_their_types() {
    use baddiecore::serialization::{pull, push};
    let source = setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    create_id(
        &source,
        types,
        json!({"name":"Location", "description":"", "fields":[
        {"name":"page", "label":"Page", "kind":"page", "required":false}]}),
    )
    .await;
    create_id(&source, types, json!({"name":"Teacher", "description":"", "fields":[
        {"name":"location", "label":"Location", "kind":"item", "required":false, "item_types":["location"]}]})).await;
    create_id(
        &source,
        types,
        json!({"name":"Unused", "description":"", "fields":[]}),
    )
    .await;
    let template = create_id(&source, "/api/admin/templates", json!({"name":"Course", "description":"", "regions":[], "fields":[
        {"name":"teachers", "label":"Teachers", "kind":"items", "required":false, "item_types":["teacher"]}]})).await;
    let law = create_id(
        &source,
        "/api/admin/pages",
        json!({"title":"Law", "slug":"/law", "template_id":template}),
    )
    .await;
    // The location links to the page, and the page reaches the location.
    let aarhus = create_id(
        &source,
        items,
        json!({"type_id":"location", "name":"Aarhus", "fields":{"page":law}}),
    )
    .await;
    let mette = create_id(
        &source,
        items,
        json!({"type_id":"teacher", "name":"Mette", "fields":{"location":aarhus}}),
    )
    .await;
    let jonas = create_id(&source, items, json!({"type_id":"teacher", "name":"Jonas"})).await;
    let mut page = serde_json::to_value(find_page(&source, &law).await).unwrap();
    page["fields"]["teachers"] = json!([mette]);
    admin_call(
        &source,
        "PUT",
        &format!("/api/admin/pages/{law}"),
        Some(page),
    )
    .await;

    let package = export_package(&source, "/law").await;
    let mut wanted = vec![
        format!("items/{aarhus}.yaml"),
        format!("items/{mette}.yaml"),
        "item-types/location.yaml".into(),
        "item-types/teacher.yaml".into(),
    ];
    wanted.sort();
    let names = package_names(&package);
    let shared: Vec<_> = names
        .iter()
        .filter(|n| n.starts_with("item"))
        .cloned()
        .collect();
    assert_eq!(shared, wanted);
    // The whole site brings items that no page uses, such as a footer.
    assert!(
        package_names(&export_package(&source, "/").await).contains(&format!("items/{jonas}.yaml"))
    );

    let target = setup().await;
    let install = |bytes: Vec<u8>| {
        let target = &target;
        async move {
            raw_call(
                &target.app,
                "POST",
                "/api/admin/package",
                &target.cookie,
                bytes,
            )
            .await
        }
    };
    let result: Value = read(install(package.clone()).await).await;
    assert_eq!(
        (
            &result["item_types_added"],
            &result["items_created"],
            &result["created"]
        ),
        (&json!(2), &json!(2), &json!(["/law"]))
    );
    let result: Value = read(install(package.clone()).await).await;
    assert_eq!(
        (
            &result["item_types_added"],
            &result["items_created"],
            &result["items_updated"]
        ),
        (&json!(0), &json!(0), &json!(0))
    );
    let state = bootstrap(&target).await;
    assert!(
        state
            .items
            .iter()
            .all(|i| (i.revision, i.published_revision) == (1, None))
    );
    // The installed draft counts as a use, and a package cannot change an item's type.
    assert_eq!(
        send(&target, "DELETE", &format!("{items}/{mette}"), None).await,
        StatusCode::CONFLICT
    );
    let changed = repack(&package, |files| {
        let file = files.get_mut(&format!("items/{mette}.yaml")).unwrap();
        file["data"]["type_id"] = json!("location");
        file["data"]["fields"] = json!({});
    });
    assert_eq!(install(changed).await.status(), StatusCode::BAD_REQUEST);
    let renamed = repack(&package, |files| {
        files.get_mut(&format!("items/{mette}.yaml")).unwrap()["data"]["name"] =
            json!("Mette Holm");
    });
    let result: Value = read(install(renamed).await).await;
    assert_eq!(
        (&result["items_updated"], &result["unchanged"]),
        (&json!(1), &json!(["/law"]))
    );

    // Git holds types, never items. A type file that would break a draft is refused whole.
    let pool = mysql::Pool::new(target.db.url.as_str()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    assert!(dir.path().join("item-types/teacher.yaml").exists());
    assert!(!dir.path().join("items").exists());
    let teacher = dir.path().join("item-types/teacher.yaml");
    let before = std::fs::read(&teacher).unwrap();
    edit_yaml(&teacher, |t| t["fields"] = json!([]));
    assert!(
        push(&pool, dir.path(), false, false)
            .unwrap_err()
            .0
            .contains("location")
    );
    std::fs::write(&teacher, before).unwrap();

    // New types may accept each other in either order, and leave together.
    let link = |to: &str| json!([{"name":"next", "label":"Next", "kind":"item", "required":false, "item_types":[to]}]);
    let file = |id: &str| dir.path().join(format!("item-types/{id}.yaml"));
    for (id, to) in [("a", "z"), ("z", "a")] {
        let value = json!({"schema_version":2, "kind":"item_type",
            "data":{"id":id, "name":id, "description":"", "fields":link(to)}});
        std::fs::write(file(id), serde_yaml_ng::to_string(&value).unwrap()).unwrap();
    }
    push(&pool, dir.path(), false, false).unwrap();
    assert_eq!(bootstrap(&target).await.item_types.len(), 4);
    std::fs::remove_file(file("z")).unwrap();
    assert!(
        push(&pool, dir.path(), false, false)
            .unwrap_err()
            .0
            .contains("item type z is still used")
    );
    std::fs::remove_file(file("a")).unwrap();
    push(&pool, dir.path(), false, false).unwrap();
    assert_eq!(bootstrap(&target).await.item_types.len(), 2);
}
