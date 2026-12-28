//! The API that other apps read with a key: content, listings and registered component types.
use super::*;

#[tokio::test]
async fn headless_keys_are_disabled_by_default_and_cannot_cross_capabilities() {
    let disabled = setup().await;
    assert_eq!(
        key_call(
            &disabled.app,
            "GET",
            "/api/headless/pages",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    let app = headless_setup().await;
    for uri in ["/api/headless/pages", "/api/headless/content?slug=/"] {
        for cookie in [None, Some(app.cookie.as_str())] {
            let response = call(&app.app, "GET", uri, cookie, None::<&Value>).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
        }
        for key in [COMPONENT_KEY, "wrong", "test-content-key-0123456789abcdee"] {
            assert_eq!(
                key_call(&app.app, "GET", uri, key, None).await.status(),
                StatusCode::UNAUTHORIZED
            );
        }
    }
    assert_eq!(
        key_call(&app.app, "HEAD", "/api/headless/pages", CONTENT_KEY, None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/app-promo",
            CONTENT_KEY,
            Some(&json!({}))
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    for key in [CONTENT_KEY, COMPONENT_KEY] {
        assert_eq!(
            key_call(&app.app, "GET", "/api/admin/bootstrap", key, None)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            key_call(
                &app.app,
                "POST",
                "/api/admin/pages/home/publish",
                key,
                Some(&json!({"revision":1}))
            )
            .await
            .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/headless/pages")
                .header(header::AUTHORIZATION, format!("Bearer {CONTENT_KEY}"))
                .header(header::AUTHORIZATION, format!("Bearer {CONTENT_KEY}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    for (authorization, status) in [
        (format!("bearer {CONTENT_KEY}"), StatusCode::OK),
        (format!("BEARER {CONTENT_KEY}"), StatusCode::OK),
        (format!("Basic {CONTENT_KEY}"), StatusCode::UNAUTHORIZED),
        (format!("Bearer{CONTENT_KEY}"), StatusCode::UNAUTHORIZED),
    ] {
        let response = app
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/headless/pages")
                    .header(header::AUTHORIZATION, authorization)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    assert_eq!(
        call(
            &app.app,
            "GET",
            &format!("/api/headless/pages?api_key={CONTENT_KEY}"),
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn headless_external_component_types_are_editor_definitions_and_delivery_is_snapshot_only() {
    let app = headless_setup().await;
    let uri = "/api/headless/component-types/app-promo";
    let mut component_type = json!({"id":"app-promo", "name":"Product promotion", "description":"Rendered by the shop",
    "renderer":"external", "fields":[
        {"name":"headline", "label":"Headline", "kind":"text", "required":true},
        {"name":"destination", "label":"Destination", "kind":"url", "required":false}
    ]});
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(read::<Value>(response).await, component_type);
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type))
            .await
            .status(),
        StatusCode::OK
    );
    let data = bootstrap(&app).await;
    assert!(
        data.component_types
            .iter()
            .any(|c| c.id == "app-promo" && c.renderer == baddiecore::Renderer::External)
    );
    let mut template = serde_json::to_value(&data.templates[0]).unwrap();
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("app-promo"));
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&app.cookie),
            Some(&template)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut page =
        serde_json::to_value(data.pages.iter().find(|p| p.id == "home").unwrap()).unwrap();
    page["components"].as_array_mut().unwrap().push(
        json!({"id":"promo-instance", "type_id":"app-promo", "region":"main",
        "fields":{"headline":"Summer offer", "destination":"/shop/summer"}}),
    );
    let page: Value = read(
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
    let empty: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    assert_eq!(empty, json!([]));
    assert_eq!(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision":page["revision"]}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let response = key_call(
        &app.app,
        "GET",
        "/api/headless/content?slug=/",
        CONTENT_KEY,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let snapshot: Value = read(response).await;
    assert_eq!(
        snapshot["page"]["components"][2]["fields"]["headline"],
        "Summer offer"
    );
    assert_eq!(
        snapshot["component_types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "app-promo")
            .unwrap(),
        &component_type
    );
    assert_eq!(snapshot["template"]["regions"][0]["name"], "main");

    // Draft and schema updates must not leak private titles or field values.
    let mut draft = page;
    draft["title"] = json!("Private title");
    draft["components"][2]["fields"]["headline"] = json!("Private offer");
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&draft)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&json!({"title":"Hidden page", "slug":"/hidden", "template_id":"homepage"}))
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    component_type["name"] = json!("Draft schema name");
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&component_type))
            .await
            .status(),
        StatusCode::OK
    );
    let unchanged: Value = read(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/",
            CONTENT_KEY,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(unchanged, snapshot);
    let listing: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    assert_eq!(
        listing,
        json!([{"id":"home", "title":"Home", "slug":"/", "template_id":"homepage", "revision":2, "fields":{}, "audience":"public"}])
    );
    assert_eq!(
        key_call(
            &app.app,
            "GET",
            "/api/headless/content?slug=/hidden",
            CONTENT_KEY,
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    let mut invalid = component_type.clone();
    invalid["fields"] = json!([]);
    assert_eq!(
        key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&invalid))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let current = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "app-promo")
        .unwrap();
    assert_eq!(serde_json::to_value(current).unwrap(), component_type);
}

#[tokio::test]
async fn headless_registration_validates_ids_schemas_and_protects_builtin_component_types() {
    let app = headless_setup().await;
    let valid = json!({"id":"app-card", "name":"Card", "description":"", "renderer":"external",
        "fields":[{"name":"title", "label":"Title", "kind":"text", "required":true}]});
    for (uri, input) in [
        ("/api/headless/component-types/different", valid.clone()),
        ("/api/headless/component-types/bad.id", {
            let mut v = valid.clone();
            v["id"] = json!("bad.id");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["name"] = json!("");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["renderer"] = json!("hero");
            v
        }),
        ("/api/headless/component-types/app-card", {
            let mut v = valid.clone();
            v["fields"]
                .as_array_mut()
                .unwrap()
                .push(valid["fields"][0].clone());
            v
        }),
    ] {
        assert_eq!(
            key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&input))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let mut collision = valid.clone();
    collision["id"] = json!("hero");
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/hero",
            COMPONENT_KEY,
            Some(&collision)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(bootstrap(&app).await.component_types.len(), 4);
    assert_eq!(
        key_call(
            &app.app,
            "PUT",
            "/api/headless/component-types/app-card",
            COMPONENT_KEY,
            Some(&valid)
        )
        .await
        .status(),
        StatusCode::CREATED
    );
}

/// More pages than a listing reads when it can find the first ones in `live_fields`. MySQL
/// inserts them as a server from before that table does, so until the next start listings
/// read every page, and both ways must answer the same.
#[tokio::test]
async fn listings_of_a_large_site_answer_the_same_from_the_field_table() {
    let app = headless_setup().await;
    let first = create_test_page(&app, "/news").await.id.to_string();
    publish_changed(&app, &first, |_| {}).await;
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    sql.query_drop("SET SESSION cte_max_recursion_depth=5000")
        .unwrap();
    // `word` has many pages per value and is unset on every fifth page; `long` differs only after
    // the part that fits in an index; `mixed` is a number on some pages.
    for (table, column, wrap) in [("pages", "id", "'$'"), ("snapshots", "page_id", "'$.page'")] {
        sql.query_drop(
            format!(
                "INSERT INTO {table}({column},slug,data)
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2600)
             SELECT CONCAT('n',i),CONCAT(IF(i%4=0,'/other/p','/news/p'),i),JSON_SET(data,
               CONCAT({wrap},'.id'),CONCAT('n',i),
               CONCAT({wrap},'.slug'),CONCAT(IF(i%4=0,'/other/p','/news/p'),i),
               CONCAT({wrap},'.fields'),JSON_OBJECT(
                 'date',CONCAT('2026-',LPAD(1+i%12,2,'0'),'-',LPAD(1+i%28,2,'0')),
                 'word',ELT(1+i%5,'','a','B','å','😀'),
                 'long',CONCAT(REPEAT('x',255),i%7),
                 'mixed',CAST(IF(i%2=0,'\"text\"',i%9) AS JSON),
                 'tags',CAST(IF(i%3=0,'[\"t1\",\"t2\"]','[\"t2\"]') AS JSON)))
             FROM n JOIN {table} t WHERE t.{column}=?"
            )
            .replace('?', &format!("'{first}'")),
        )
        .unwrap();
    }
    let queries = [
        "sort=-field.date&limit=7",
        "sort=field.date,-slug&limit=7&offset=300",
        "sort=field.word&limit=5&offset=1000",
        // Reaches the pages that do not set the field.
        "sort=-field.word&limit=5&offset=2078",
        "sort=field.long,-slug&limit=9",
        "sort=-field.mixed&limit=9",
        "sort=field.mixed&limit=9",
        "sort=field.tags&limit=9",
        "limit=3&offset=1500",
        "sort=-slug&limit=3",
        "sort=-title&limit=3",
        "under=/news&sort=-field.date&limit=4",
        "parent=/news&field.word=a&field.word=B&sort=field.date&limit=4",
        "field.tags=t1&field.tags=t2&sort=field.date&limit=4",
        "field.tags=t1&sort=-field.date",
        "template=homepage&field.date.gte=2026-05-10&sort=field.date&limit=4",
        "field.date.lt=2026-11-01&field.word.gt=a&sort=-field.date&limit=4",
        "field.mixed=text&field.mixed.gte=a&sort=field.date&limit=4",
        "field.word=&sort=field.date&limit=4",
        "field.word=none",
    ];
    // Another parameter each time, so that no answer comes from memory.
    let ask_all = async |round: &str| {
        let mut answers = Vec::new();
        for query in queries {
            let uri = format!("/api/headless/query?{query}&fields=date,word,{round}");
            let (status, listing) = app_reads(&app, &uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            answers.push((query, listing));
        }
        answers
    };
    let total = |answers: &[(&str, Value)], query: &str| {
        let (_, listing) = answers.iter().find(|(q, _)| *q == query).unwrap();
        listing["total"].as_u64().unwrap()
    };
    let reopen = || drop(AppState::open(&app.db.url, None, false, memory()).unwrap());

    let read_all = ask_all("a").await;
    assert_eq!(total(&read_all, "limit=3&offset=1500"), 2600 + 1);
    assert_eq!(total(&read_all, "field.tags=t1&sort=-field.date"), 2600 / 3);
    reopen();
    let missing: i64 = sql
        .query_first("SELECT COUNT(*) FROM snapshots WHERE NOT indexed")
        .unwrap()
        .unwrap();
    assert_eq!(missing, 0);
    for (before, after) in read_all.iter().zip(ask_all("b").await) {
        assert_eq!(*before, after);
    }

    // A publication is in the next listing, and what it replaced or took offline is not.
    let newest = async |round: &str| {
        let uri = format!("/api/headless/query?sort=-field.date&limit=2&fields=date,{round}");
        let listing = app_reads(&app, &uri).await.1;
        let slugs = listing["pages"].as_array().unwrap().iter();
        let slugs: Vec<String> = slugs
            .map(|page| page["slug"].as_str().unwrap().into())
            .collect();
        (slugs, listing["total"].as_u64().unwrap())
    };
    let before = newest("c").await;
    let old_server = "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by) SELECT page_id,slug,JSON_SET(data,'$.page.fields.date',?),NULL,NULL FROM kept";
    sql.query_drop(
        "CREATE TEMPORARY TABLE kept AS SELECT page_id,slug,data FROM snapshots WHERE page_id='n1'",
    )
    .unwrap();
    sql.query_drop("DELETE FROM snapshots WHERE page_id='n1'")
        .unwrap();
    assert_eq!(newest("d").await, (before.0.clone(), before.1 - 1));
    sql.exec_drop(old_server, ("2027-01-01",)).unwrap();
    let after = (vec!["/news/p1".to_owned(), before.0[0].clone()], before.1);
    assert_eq!(newest("e").await, after);
    reopen();
    assert_eq!(newest("f").await, after);
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/n1/unpublish",
        Some(json!({"revision": 1})),
    )
    .await;
    assert_eq!(newest("g").await, (before.0, before.1 - 1));
}

#[tokio::test]
async fn page_fields_drive_headless_listings() {
    let app = headless_setup().await;
    let fields = json!([
        {"name":"date", "label":"Date", "kind":"date", "required":true},
        {"name":"category", "label":"Category", "kind":"select", "required":false,
         "options":[{"value":"jobs", "label":"Jobs"}, {"value":"law", "label":"Law"}]},
        {"name":"teaser", "label":"Teaser", "kind":"textarea", "required":false},
        {"name":"hide_in_nav", "label":"Hide in navigation", "kind":"boolean", "required":false},
        {"name":"related", "label":"Related", "kind":"page", "required":false},
    ]);
    let mut article = json!({"name":"Article", "description":"", "fields":fields,
        "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":5}]});
    article["fields"][1]["name"] = json!("nav-title");
    assert_eq!(
        send(&app, "POST", "/api/admin/templates", Some(&article)).await,
        StatusCode::BAD_REQUEST
    );
    article["fields"] = fields;
    let article: Value = read(
        call(
            &app.app,
            "POST",
            "/api/admin/templates",
            Some(&app.cookie),
            Some(&article),
        )
        .await,
    )
    .await;
    let template = article["id"].as_str().unwrap();

    let create = |slug: &str, fields: Value| json!({"title":format!("Title {slug}"), "slug":slug, "template_id":template, "fields":fields});
    // Required page fields are checked on create, and unknown ones are rejected.
    for fields in [json!({}), json!({"date":"2026-01-01", "author":"x"})] {
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages",
                Some(&create("/news", fields))
            )
            .await,
            StatusCode::BAD_REQUEST
        );
    }
    let mut ids = std::collections::HashMap::new();
    for (slug, fields) in [
        ("/news", json!({"date":"2026-01-01"})),
        (
            "/news/a",
            json!({"date":"2026-03-01", "category":"jobs", "teaser":"A teaser"}),
        ),
        (
            "/news/c",
            json!({"date":"2025-12-01", "category":"jobs", "hide_in_nav":true}),
        ),
        ("/news/d", json!({"date":"2026-04-01", "category":"jobs"})),
    ] {
        let page: Page = read(
            call(
                &app.app,
                "POST",
                "/api/admin/pages",
                Some(&app.cookie),
                Some(&create(slug, fields)),
            )
            .await,
        )
        .await;
        ids.insert(slug, page.id.to_string());
    }
    let b: Page = read(
        call(
            &app.app,
            "POST",
            "/api/admin/pages",
            Some(&app.cookie),
            Some(&create(
                "/news/b",
                json!({"date":"2026-01-15", "category":"law", "related":ids["/news/a"]}),
            )),
        )
        .await,
    )
    .await;
    ids.insert("/news/b", b.id.to_string());
    // /news/d stays a draft, so listings never show it.
    for slug in ["/news", "/news/a", "/news/b", "/news/c"] {
        assert_eq!(
            send(
                &app,
                "POST",
                &format!("/api/admin/pages/{}/publish", ids[slug]),
                Some(&json!({"revision":1}))
            )
            .await,
            StatusCode::OK
        );
    }

    let query = |q: &str| {
        let uri = format!("/api/headless/query?{q}");
        let app = app.app.clone();
        async move {
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let slugs = |listing: &Value| -> Vec<String> {
        listing["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["slug"].as_str().unwrap().to_owned())
            .collect()
    };
    let jobs = query(&format!(
        "parent=/news&template={template}&field.category=jobs&sort=-field.date"
    ))
    .await;
    assert_eq!(slugs(&jobs), ["/news/a", "/news/c"]);
    assert_eq!(jobs["total"], 2);
    assert_eq!(jobs["pages"][0]["fields"]["teaser"], "A teaser");

    let second = query("under=/news&sort=field.date&limit=1&offset=1&fields=date,related").await;
    assert_eq!(slugs(&second), ["/news/b"]);
    assert_eq!(
        (&second["total"], &second["limit"], &second["offset"]),
        (&json!(3), &json!(1), &json!(1))
    );
    assert_eq!(
        second["pages"][0]["fields"],
        json!({"date":"2026-01-15", "related":ids["/news/a"]})
    );
    assert_eq!(
        second["links"],
        json!([{"id":ids["/news/a"], "slug":"/news/a", "title":"Title /news/a", "audience":"public"}])
    );
    let visible = query("under=/news&field.hide_in_nav=false&field.date.gte=2026-01-01").await;
    assert_eq!(slugs(&visible), ["/news/a", "/news/b"]);
    // An empty value also accepts pages that do not set the field.
    let unset = query(&format!(
        "template={template}&field.category=law&field.category="
    ))
    .await;
    assert_eq!(slugs(&unset), ["/news", "/news/b"]);
    let related = query(&format!("field.related={}", ids["/news/a"])).await;
    assert_eq!(slugs(&related), ["/news/b"]);
    let response = key_call(
        &app.app,
        "GET",
        "/api/headless/query?sort=date",
        CONTENT_KEY,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // The route list carries page fields for navigation.
    let pages: Value =
        read(key_call(&app.app, "GET", "/api/headless/pages", CONTENT_KEY, None).await).await;
    let c = pages
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["slug"] == "/news/c")
        .unwrap();
    assert_eq!(c["fields"]["hide_in_nav"], true);

    // Page fields count as references and travel in packages.
    assert_eq!(
        send(
            &app,
            "DELETE",
            &format!("/api/admin/pages/{}", ids["/news/a"]),
            None
        )
        .await,
        StatusCode::CONFLICT
    );
    let entries = package_entries(&export_package(&app, "/news").await);
    let page = entries
        .values()
        .find(|entry| entry["data"]["slug"] == "/news/b")
        .unwrap();
    assert_eq!(page["data"]["fields"]["category"], "law");

    // A new required page field would invalidate existing drafts.
    let mut changed = article.clone();
    changed["fields"][2]["required"] = json!(true);
    assert_eq!(
        send(
            &app,
            "PUT",
            &format!("/api/admin/templates/{template}"),
            Some(&changed)
        )
        .await,
        StatusCode::BAD_REQUEST
    );
}
