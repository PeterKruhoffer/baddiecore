//! Pages, components and PDFs that only some visitors may see, and what everyone else is told.
use super::*;

/// The status, address and body that a visitor gets for `uri`.
async fn visitor_gets(app: &TestApp, uri: &str) -> (StatusCode, String) {
    let response = call(&app.app, "GET", uri, None, None::<&Value>).await;
    let status = response.status();
    let location = response.headers().get(header::LOCATION);
    let location = location.map_or("", |l| l.to_str().unwrap()).to_owned();
    let body = String::from_utf8(body_bytes(response).await).unwrap();
    (status, location + &body)
}

#[tokio::test]
async fn a_page_for_members_is_missing_from_everything_that_does_not_ask_for_it() {
    let app = headless_setup().await;
    std::fs::write(
        app._dir.path().join("index.html"),
        "<html lang=\"en\"><head><title>Baddiecore</title></head></html>",
    )
    .unwrap();
    let image: Value = read(upload(&app.app, &app.cookie, "secret.png", PNG.to_vec()).await).await;
    let links = json!([
        {"name":"related", "label":"Related", "kind":"page", "required":false},
        {"name":"link", "label":"Link", "kind":"url", "required":false},
        {"name":"body", "label":"Body", "kind":"richtext", "required":false},
        {"name":"rows", "label":"Rows", "kind":"group", "required":false, "fields":[
            {"name":"link", "label":"Link", "kind":"url", "required":false}]},
    ]);
    create_id(
        &app,
        "/api/admin/item-types",
        json!({"name":"Promo", "description":"", "fields":links}),
    )
    .await;
    let mut fields = links.clone();
    fields.as_array_mut().unwrap().push(json!(
        {"name":"promo", "label":"Promo", "kind":"item", "required":false, "item_types":["promo"]}));
    let template = create_id(
        &app,
        "/api/admin/templates",
        json!({"name":"Article", "description":"", "fields":fields,
            "regions":[{"name":"main", "allowed_component_types":["text"], "max_components":5}]}),
    )
    .await;
    let new = |title: &str, slug: &str| json!({"title":title, "slug":slug, "template_id":template});
    let secret = create_id(&app, "/api/admin/pages", new("Secret", "/inside/secret")).await;
    let news = create_id(&app, "/api/admin/pages", new("News", "/news")).await;
    let rich = |href: &str| {
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[{"type":"bold"}, {"type":"link", "attrs":{"href":href}}]},
            {"type":"text", "text":"Contact", "marks":[{"type":"link", "attrs":{"href":"/contact"}}]}]}]})
        .to_string()
    };
    // Every way that a page or a shared item can point at another page, the old address included.
    let pointing = json!({"related":secret, "link":"/inside/secret?from=news#top",
        "body":rich("/old-secret"), "rows":[{"link":"/inside/secret"}, {"link":"/contact"}]});
    let promo = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":"promo", "name":"Promo", "fields":pointing}),
    )
    .await;
    let publish_item = format!("/api/admin/items/{promo}/publish");
    admin_call(&app, "POST", &publish_item, Some(json!({"revision":1}))).await;
    publish_changed(&app, &secret, |page| {
        page["aliases"] = json!(["/old-secret"]);
        page["seo"] = json!({"title":"Secret offer", "description":"", "image":image["id"]});
        page["components"] = json!([{"id":"t", "type_id":"text", "region":"main",
            "fields":{"title":"Secret text", "body":""}}]);
    })
    .await;
    publish_changed(&app, &news, |page| {
        page["fields"] = pointing.clone();
        page["fields"]["promo"] = json!(promo);
        page["components"] = json!([{"id":"t", "type_id":"text", "region":"main",
            "fields":{"title":"Text", "body":rich("/inside/secret")}}]);
    })
    .await;

    let hidden = [
        "/inside/secret",
        "/old-secret",
        "/api/content?slug=/inside/secret",
        "/api/content?slug=/inside/secret&audience=members",
    ];
    let public = ["/sitemap.xml", "/news", "/api/content?slug=/news"];
    let item = format!("/api/headless/items/{promo}");
    let headless = [
        "/api/headless/pages",
        "/api/headless/query",
        "/api/headless/query?sort=title&under=/",
        "/api/headless/content?slug=/news",
        "/api/headless/items",
        &item,
    ];
    let names_it = |body: &str| body.to_lowercase().contains("secret");
    // While the page is public, everything but the head of /news names it. These answers are
    // now in the server's memory too.
    for uri in hidden.iter().chain(&public).filter(|uri| **uri != "/news") {
        assert!(names_it(&visitor_gets(&app, uri).await.1), "{uri}");
    }
    for uri in headless {
        assert!(names_it(&app_reads(&app, uri).await.1.to_string()), "{uri}");
    }

    // A saved draft changes nothing yet, and the admin can tell.
    let url = format!("/api/admin/pages/{secret}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    assert_eq!(page["audience"], "public");
    page["audience"] = json!("members");
    admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(visitor_gets(&app, "/inside/secret").await.0, StatusCode::OK);
    assert!(bootstrap(&app).await.live_for_members.is_empty());
    publish_changed(&app, &secret, |_| {}).await;
    assert_eq!(
        bootstrap(&app).await.live_for_members,
        std::slice::from_ref(&secret)
    );

    // An app that asks for members first must not leave the page in what others get.
    let with = |uri: &str| {
        let mark = if uri.contains('?') { '&' } else { '?' };
        format!("{uri}{mark}audience=members")
    };
    for uri in headless {
        let (status, body) = app_reads(&app, &with(uri)).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert!(names_it(&body.to_string()), "{uri}: {body}");
        // The app can see whom each page and link is for.
        assert!(
            body.to_string().contains(r#""audience":"members""#),
            "{uri}: {body}"
        );
    }
    let (status, body) = app_reads(
        &app,
        "/api/headless/content?slug=/inside/secret&audience=members",
    )
    .await;
    assert_eq!(
        (status, &body["page"]["audience"]),
        (StatusCode::OK, &json!("members"))
    );

    for _ in 0..2 {
        for uri in hidden {
            // The same answer as for a page that never existed.
            let unknown = uri.replace("secret", "unknown");
            let answer = visitor_gets(&app, uri).await;
            assert_eq!(answer, visitor_gets(&app, &unknown).await, "{uri}");
            assert_eq!(answer.0, StatusCode::NOT_FOUND, "{uri}");
        }
        for uri in public {
            let (status, body) = visitor_gets(&app, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(!names_it(&body), "{uri}: {body}");
        }
        for uri in headless {
            for uri in [uri.to_owned(), with(uri).replace("=members", "=public")] {
                let (status, body) = app_reads(&app, &uri).await;
                assert_eq!(status, StatusCode::OK, "{uri}");
                assert!(!names_it(&body.to_string()), "{uri}: {body}");
            }
        }
        let (status, body) = app_reads(&app, "/api/headless/content?slug=/inside/secret").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["error"].as_str().unwrap().contains("audience=members"));
    }
    // Only the links are gone: their words, other formatting and other links stay.
    let (_, body) = visitor_gets(&app, "/api/content?slug=/news").await;
    let content: Value = serde_json::from_str(&body).unwrap();
    for text in [
        &content["page"]["fields"]["body"],
        &content["page"]["components"][0]["fields"]["body"],
        &content["items"][0]["fields"]["body"],
    ] {
        let text: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
        let words = &text["content"][0]["content"];
        assert_eq!(words[0]["text"], "Read more");
        assert_eq!(words[0]["marks"], json!([{"type":"bold"}]));
        assert_eq!(words[1]["marks"][0]["attrs"]["href"], "/contact");
    }
    assert_eq!(content["page"]["fields"]["link"], "");
    assert_eq!(
        content["page"]["fields"]["rows"],
        json!([{"link":""}, {"link":"/contact"}])
    );
    // The file itself has no audience. Anyone who knows its address can open it.
    let file = format!("/media/{}", image["id"].as_str().unwrap());
    let response = call(&app.app, "GET", &file, None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);

    // An editing preview keeps typed links, because the app sends the text back to be saved.
    let preview = format!("/api/admin/pages/{news}/preview?edit=true");
    let link = admin_call(&app, "POST", &preview, None).await;
    let uri = format!(
        "/api/headless/preview?token={}",
        link["token"].as_str().unwrap()
    );
    let (_, draft) = app_reads(&app, &uri).await;
    assert_eq!(draft["page"]["fields"]["link"], pointing["link"]);
    assert_eq!(draft["links"], json!([]));

    // Public again: the page is back everywhere.
    publish_changed(&app, &secret, |page| page["audience"] = json!("public")).await;
    for uri in hidden.iter().chain(&public).filter(|uri| **uri != "/news") {
        assert!(names_it(&visitor_gets(&app, uri).await.1), "{uri}");
    }
}

/// Each visitor gets their own version of a component, and no answer holds another one.
#[tokio::test]
async fn a_visitor_gets_only_their_version_of_a_component() {
    let app = headless_setup().await;
    let component = |id: &str, more: Value| {
        let mut component = json!({"id":id, "type_id":"text", "region":"main",
            "fields":{"title":format!("Word-{id}"), "body":""}});
        let more = more.as_object().unwrap().clone();
        component.as_object_mut().unwrap().extend(more);
        component
    };
    let components = json!([
        component(
            "student",
            json!({"shown_to":{"groups":["students"]}, "version_of":"base"})
        ),
        component("member", json!({"shown_to":"members", "version_of":"base"})),
        component("base", json!({})),
        component("guest", json!({"shown_to":"guests"})),
        component("retired", json!({"shown_to":{"groups":["retired"]}})),
    ]);
    let all = ["student", "member", "base", "guest", "retired"];
    let groups = "/api/admin/member-groups";
    let names = |ids: &[&str]| -> Value {
        ids.iter()
            .map(|id| json!({"id":id, "name":format!("{id}!")}))
            .collect()
    };
    admin_call(
        &app,
        "PUT",
        groups,
        Some(json!({"revision":0, "groups":names(&["students", "retired"])})),
    )
    .await;
    let pay = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Pay", "slug":"/pay", "template_id":"homepage"}),
    )
    .await;
    publish_changed(&app, &pay, |page| page["components"] = components.clone()).await;

    let content = "/api/headless/content?slug=/pay";
    let visitors: [(&str, &[&str]); 6] = [
        ("", &["base", "guest"]),
        ("&audience=public", &["base", "guest"]),
        ("&audience=members", &["member"]),
        ("&audience=members&groups=private", &["member"]),
        ("&audience=members&groups=students", &["student"]),
        (
            "&audience=members&groups=retired,students",
            &["student", "retired"],
        ),
    ];
    let sees = |body: &str, expected: &[&str], who: &str| {
        for id in all {
            let word = format!("Word-{id}");
            assert_eq!(
                body.contains(&word),
                expected.contains(&id),
                "{who} {id}: {body}"
            );
        }
        assert!(
            !body.contains("shown_to") && !body.contains("version_of"),
            "{who}: {body}"
        );
    };
    // Twice, because the second answers come from the server's memory.
    for _ in 0..2 {
        for (who, expected) in visitors {
            let (status, body) = app_reads(&app, &format!("{content}{who}")).await;
            assert_eq!(status, StatusCode::OK, "{who}");
            sees(&body.to_string(), expected, who);
        }
        sees(
            &visitor_gets(&app, "/api/content?slug=/pay").await.1,
            &["base", "guest"],
            "site",
        );
        for uri in ["/api/headless/pages", "/api/headless/query"] {
            for who in ["", "?audience=members&groups=students"] {
                let (_, body) = app_reads(&app, &format!("{uri}{who}")).await;
                assert_eq!(
                    body.to_string().matches("\"/pay\"").count(),
                    1,
                    "{uri}{who}"
                );
                sees(&body.to_string(), &[], uri);
            }
        }
    }

    // Taking one version offline leaves the others where they were.
    let page = admin_call(&app, "GET", &format!("/api/admin/pages/{pay}"), None).await;
    assert_eq!(page["components"], components);
    let hide = format!("/api/admin/pages/{pay}/components/student/unpublish");
    admin_call(
        &app,
        "POST",
        &hide,
        Some(json!({"revision":page["revision"]})),
    )
    .await;
    let (_, body) = app_reads(&app, &format!("{content}&audience=members&groups=students")).await;
    sees(&body.to_string(), &["member"], "student");
    let (_, body) = app_reads(&app, content).await;
    sees(&body.to_string(), &["base", "guest"], "public");

    // A client that does not say who sees a component changes nothing about it, and null opens it.
    publish_changed(&app, &pay, |page| {
        for component in page["components"].as_array_mut().unwrap() {
            component.as_object_mut().unwrap().remove("shown_to");
            component.as_object_mut().unwrap().remove("version_of");
        }
    })
    .await;
    let (_, body) = app_reads(&app, content).await;
    sees(&body.to_string(), &["base", "guest"], "silent client");
    // Nobody can name a group that does not exist, or remove one that a page is for.
    let url = format!("/api/admin/pages/{pay}");
    for wrong in [json!({"groups":["nobody"]}), json!({"groups":[]})] {
        let mut page = admin_call(&app, "GET", &url, None).await;
        page["components"][4]["shown_to"] = wrong;
        let answer = call(&app.app, "PUT", &url, Some(&app.cookie), Some(&page)).await;
        assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
    }
    let fewer = json!({"revision":1, "groups":names(&["students"])});
    let answer = call(&app.app, "PUT", groups, Some(&app.cookie), Some(&fewer)).await;
    assert_eq!(answer.status(), StatusCode::CONFLICT);
    let refusal: Value = read(answer).await;
    assert!(refusal["error"].as_str().unwrap().contains("/pay"));

    // For a group, the page does not exist for other members, and its versions still differ.
    publish_changed(&app, &pay, |page| {
        page["audience"] = json!({"groups":["retired"]})
    })
    .await;
    for who in ["", "&audience=members", "&audience=members&groups=students"] {
        let (status, body) = app_reads(&app, &format!("{content}{who}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{who}");
        assert_eq!(body["audience"], json!({"groups":["retired"]}));
        let who = who.replacen('&', "?", 1);
        for uri in ["/api/headless/pages", "/api/headless/query"] {
            let (_, body) = app_reads(&app, &format!("{uri}{who}")).await;
            assert!(!body.to_string().contains("/pay"), "{uri}{who}: {body}");
        }
    }
    let (status, body) =
        app_reads(&app, &format!("{content}&audience=members&groups=retired")).await;
    assert_eq!(status, StatusCode::OK);
    sees(&body.to_string(), &["member", "retired"], "retired");

    // A page in the trash still needs its group, or nobody could restore it.
    let status = send(&app, "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let status = send(&app, "PUT", groups, Some(&fewer)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let restore = format!("/api/admin/trash/pages/{pay}/restore");
    let status = send(&app, "POST", &restore, Some(&json!({}))).await;
    assert_eq!(status, StatusCode::OK);
}

/// An editor's choice of visitor is signed into the preview, so whoever has the link gets that
/// visitor's version and cannot ask for another one.
#[tokio::test]
async fn a_preview_shows_the_page_as_the_chosen_visitor_and_nobody_else() {
    let app = headless_setup().await;
    let named = json!([{"id":"students", "name":"Students"}, {"id":"retired", "name":"Retired"}]);
    let groups = json!({"revision":0, "groups":named});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(groups)).await;
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] = json!([{"name":"link", "label":"Link", "kind":"url", "required":false},
        {"name":"report", "label":"Report", "kind":"file", "required":false}]);
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    let page = |slug: &str| json!({"title":"Pay", "slug":slug, "template_id":"homepage"});
    let offers = create_id(&app, "/api/admin/pages", page("/offers")).await;
    let only_students = json!({"groups":["students"]});
    publish_changed(&app, &offers, |page| {
        page["audience"] = only_students.clone()
    })
    .await;
    let file: Value = read(upload(&app.app, &app.cookie, "pay.pdf", PDF.to_vec()).await).await;
    let closed = format!("/api/admin/media/{}", file["id"].as_str().unwrap());
    let audience = json!({ "audience": only_students });
    admin_call(&app, "PUT", &closed, Some(audience)).await;
    let pay = create_id(&app, "/api/admin/pages", page("/pay")).await;
    publish_changed(&app, &pay, |page| {
        let component = |id: &str| {
            json!({"id":id, "type_id":"text", "region":"main", "version_of":"base",
                "fields":{"title":format!("Word-{id}"), "body":""}})
        };
        let mut components = [component("student"), component("member"), component("base")];
        components[0]["shown_to"] = only_students.clone();
        components[1]["shown_to"] = json!("members");
        components[2]["version_of"] = Value::Null;
        page["components"] = json!(components);
        page["fields"]["link"] = json!("/offers");
        page["fields"]["report"] = file["id"].clone();
    })
    .await;
    let data = bootstrap(&app).await;
    assert_eq!(data.personalized, std::slice::from_ref(&pay));
    let live_groups = serde_json::to_value(&data.live_groups).unwrap();
    assert_eq!(live_groups, json!({ offers.as_str(): ["students"] }));

    let url = format!("/api/admin/pages/{pay}");
    let submission = json!({"revision":2});
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(submission)).await;
    let submission = json!({"submission_id":review["submission_id"]});
    let previews = [
        (format!("{url}/preview?"), None),
        (format!("{url}/preview?live=true&"), None),
        (
            format!("/api/admin/reviews/{pay}/preview?"),
            Some(submission),
        ),
    ];
    let content = "/api/headless/content?slug=/pay";
    let (_, before) = app_reads(&app, content).await;
    // What the visitor gets, and whether the link typed to a page for students stays.
    let visitors = [
        ("audience=public", "Word-base", ""),
        ("audience=members", "Word-member", ""),
        ("audience=members&groups=retired", "Word-member", ""),
        (
            "audience=members&groups=students",
            "Word-student",
            "/offers",
        ),
    ];
    let mut links = Vec::new();
    for (uri, body) in &previews {
        for (visitor, word, link) in visitors {
            let made = admin_call(&app, "POST", &format!("{uri}{visitor}"), body.clone()).await;
            let read = format!(
                "/api/headless/preview?token={}",
                made["token"].as_str().unwrap()
            );
            // The site's own words for the visitor, or a changed link, open nothing more.
            for asked in [
                "",
                "&audience=public",
                "&audience=members&groups=students,retired",
            ] {
                let (status, shown) = app_reads(&app, &format!("{read}{asked}")).await;
                assert_eq!(status, StatusCode::OK, "{uri}{visitor}{asked}");
                let words: Vec<&Value> = shown["page"]["components"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|component| &component["fields"]["title"])
                    .collect();
                assert_eq!(words, [word], "{uri}{visitor}{asked}");
                assert_eq!(shown["page"]["fields"]["link"], link, "{uri}{visitor}");
                assert!(!shown.to_string().contains("shown_to"));
            }
            links.push((visitor, read));
        }
    }
    // A preview of the live page is exactly what the visitor gets, closed PDF included. So it is
    // when all versions are for everyone, and the first one is for every visitor.
    let live = |visitor: &'static str| {
        let (app, url) = (&app, &url);
        async move {
            let made = format!("{url}/preview?live=true&{visitor}");
            let made = admin_call(app, "POST", &made, None).await;
            let token = made["token"].as_str().unwrap();
            let shown = app_reads(app, &format!("/api/headless/preview?token={token}")).await;
            let real = app_reads(app, &format!("{content}&{visitor}")).await;
            assert_eq!(shown, real, "{visitor}");
            real.1
        }
    };
    for (visitor, word, _) in visitors {
        let real = live(visitor).await;
        assert_eq!(real["page"]["components"][0]["fields"]["title"], word);
        assert_eq!(real["media"][0]["audience"], only_students);
    }
    // Without a choice the site still names the visitor, as before.
    let made = admin_call(&app, "POST", &format!("{url}/preview"), None).await;
    let read = format!(
        "/api/headless/preview?token={}&audience=members&groups=students",
        made["token"].as_str().unwrap()
    );
    let (_, shown) = app_reads(&app, &read).await;
    assert_eq!(
        shown["page"]["components"][0]["fields"]["title"],
        "Word-student"
    );
    assert_eq!(app_reads(&app, content).await.1, before);

    // Shared items that a site loads itself hide the same links, also beside a submitted item,
    // and cannot be found by them. What the request says does not count, not even when wrong.
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    let link = json!([{"name":"link", "label":"Link", "kind":"url", "required":false}]);
    let kind = json!({"name":"Fact", "description":"", "fields":link});
    let fact = create_id(&app, types, kind).await;
    let mut ids = Vec::new();
    for name in ["Submitted", "Other"] {
        let item = json!({"type_id":fact, "name":name, "fields":{"link":"/offers"}});
        let id = create_id(&app, items, item).await;
        let publish = format!("{items}/{id}/publish");
        admin_call(&app, "POST", &publish, Some(json!({"revision":1}))).await;
        ids.push(id);
    }
    let item_url = format!("{items}/{}", ids[0]);
    let submission = Some(json!({"revision":1}));
    let review = admin_call(&app, "POST", &format!("{item_url}/submit"), submission).await;
    let submission = json!({"submission_id":review["submission_id"], "page_id":pay});
    for (visitor, _, link) in visitors.into_iter().chain([("", "", "/offers")]) {
        let made = format!("{item_url}/review/preview?{visitor}");
        let made = admin_call(&app, "POST", &made, Some(submission.clone())).await;
        let token = format!("token={}", made["token"].as_str().unwrap());
        let asked = if visitor.is_empty() {
            ""
        } else {
            "&groups=stud"
        };
        for id in &ids {
            let uri = format!("/api/headless/items/{id}?{token}{asked}");
            let (status, shown) = app_reads(&app, &uri).await;
            assert_eq!(status, StatusCode::OK, "{visitor}");
            assert_eq!(shown["item"]["fields"]["link"], link, "{visitor}");
        }
        let uri = format!("/api/headless/items?type={fact}&{token}{asked}");
        let (_, listed) = app_reads(&app, &uri).await;
        assert_eq!(listed["total"], 2);
        for item in listed["items"].as_array().unwrap() {
            assert_eq!(item["fields"]["link"], link, "{visitor}");
        }
        let (_, found) = app_reads(&app, &format!("{uri}&field.link=/offers")).await;
        assert_eq!(found["total"], if link.is_empty() { 0 } else { 2 });
        let uri = format!("/api/headless/preview?{token}{asked}");
        assert_eq!(app_reads(&app, &uri).await.0, StatusCode::OK, "{visitor}");
    }
    let (status, _) = app_reads(&app, "/api/headless/items?groups=stud").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    for wrong in [
        "?edit=true&audience=members",
        "?groups=students",
        "?audience=students",
        "?audience=members&groups=Not%20one",
    ] {
        let status = send(&app, "POST", &format!("{url}/preview{wrong}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    }

    publish_changed(&app, &pay, |page| {
        for component in page["components"].as_array_mut().unwrap() {
            component["shown_to"] = Value::Null;
        }
    })
    .await;
    assert_eq!(
        bootstrap(&app).await.personalized,
        std::slice::from_ref(&pay)
    );
    for (visitor, ..) in visitors {
        let components = live(visitor).await["page"]["components"].clone();
        assert_eq!(components.as_array().unwrap().len(), 1, "{visitor}");
        assert_eq!(
            components[0]["fields"]["title"], "Word-student",
            "{visitor}"
        );
    }

    // Once the page is for students only, links made for others stop showing its draft.
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = only_students;
    admin_call(&app, "PUT", &url, Some(page)).await;
    for (visitor, read) in &links[..visitors.len()] {
        let expected = if visitor.contains("students") {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(app_reads(&app, read).await.0, expected, "{visitor}");
    }
}

/// A PDF for members has no public address, whatever the page that names it says.
#[tokio::test]
async fn a_pdf_for_members_leaves_its_public_address_and_opens_for_whom_it_is() {
    let app = headless_setup().await;
    let file: Value =
        read(upload(&app.app, &app.cookie, "L%C3%B8n%202026.pdf", PDF.to_vec()).await).await;
    let id = file["id"].as_str().unwrap();
    let edit = format!("/api/admin/media/{id}");
    let public = [format!("/media/{id}"), format!("/media/{id}/pay.pdf")];
    let groups = "/api/admin/member-groups";
    let named = json!([{"id":"students", "name":"Students"}, {"id":"retired", "name":"Retired"}]);
    admin_call(
        &app,
        "PUT",
        groups,
        Some(json!({"revision":0, "groups":named})),
    )
    .await;
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] =
        json!([{"name":"report", "label":"Report", "kind":"file", "required":false}]);
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    publish_changed(&app, "home", |page| page["fields"]["report"] = id.into()).await;
    let answers = ["/api/headless/content?slug=/", "/api/headless/query"];
    let shown = async || {
        let mut found = Vec::new();
        for uri in answers {
            found.push(app_reads(&app, uri).await.1["media"][0]["audience"].clone());
        }
        found.push(Value::Null);
        found.dedup();
        found.remove(0)
    };
    // What each visitor gets, through the app that signs them in.
    let visitors = [
        "",
        "?audience=members",
        "?audience=members&groups=retired",
        "?audience=members&groups=students",
    ];
    let opens_for = async || {
        let mut opened = Vec::new();
        for who in visitors {
            let uri = format!("/api/headless/media/{id}{who}");
            let answer = key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store", "{who}");
            let status = answer.status();
            let (headers, body) = (answer.headers().clone(), body_bytes(answer).await);
            if status == StatusCode::OK {
                assert_eq!(body, PDF);
                assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
                let saved_as = "attachment; filename*=UTF-8''L%C3%B8n%202026.pdf";
                assert_eq!(headers[header::CONTENT_DISPOSITION], saved_as);
            } else {
                assert_eq!(status, StatusCode::NOT_FOUND);
                assert!(!body.starts_with(b"%PDF"));
            }
            opened.push(status == StatusCode::OK);
        }
        opened
    };
    let status_of = async |uri: &str| {
        call(&app.app, "GET", uri, None, None::<&Value>)
            .await
            .status()
    };
    assert_eq!(shown().await, Value::Null);
    assert_eq!(opens_for().await, [true; 4]);
    // Asking for a smaller copy, which only images have, must not leave one of the PDF.
    let smaller = format!("/media/{id}?w=640");
    assert_eq!(status_of(&smaller).await, StatusCode::OK);

    // The answers were in memory; they follow without a publication.
    for (audience, expected) in [
        (json!("members"), [false, true, true, true]),
        (json!({"groups":["students"]}), [false, false, false, true]),
        // Twice, as after a failure halfway.
        (json!({"groups":["students"]}), [false, false, false, true]),
    ] {
        admin_call(&app, "PUT", &edit, Some(json!({"audience":audience}))).await;
        assert_eq!(shown().await, audience);
        assert_eq!(opens_for().await, expected, "{audience}");
        for uri in &public {
            assert_eq!(status_of(uri).await, StatusCode::NOT_FOUND, "{uri}");
        }
    }
    for uri in [
        smaller,
        format!("/media/members/{id}"),
        format!("/media/members%2F{id}"),
    ] {
        assert_eq!(status_of(&uri).await, StatusCode::NOT_FOUND, "{uri}");
    }
    // Neither the key nor a session is optional.
    assert_eq!(
        status_of(&format!(
            "/api/headless/media/{id}?audience=members&groups=students"
        ))
        .await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(&format!("{edit}/file")).await,
        StatusCode::UNAUTHORIZED
    );
    let own = call(
        &app.app,
        "GET",
        &format!("{edit}/file"),
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(own.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(body_bytes(own).await, PDF);

    // Other edits leave it closed, and its group stays while it needs it.
    admin_call(&app, "PUT", &edit, Some(json!({"folder":"Pay"}))).await;
    assert_eq!(opens_for().await, [false, false, false, true]);
    let fewer = json!({"revision":1, "groups":[{"id":"retired", "name":"Retired"}]});
    let answer = call(&app.app, "PUT", groups, Some(&app.cookie), Some(&fewer)).await;
    assert_eq!(answer.status(), StatusCode::CONFLICT);
    let refusal: Value = read(answer).await;
    assert!(
        refusal["error"].as_str().unwrap().contains("2026.pdf"),
        "{refusal}"
    );
    let image: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let image = format!("/api/admin/media/{}", image["id"].as_str().unwrap());
    for (uri, audience) in [
        (&image, json!("members")),
        (&edit, json!({"groups":[]})),
        (&edit, json!({"groups":["nobody"]})),
    ] {
        let status = send(&app, "PUT", uri, Some(&json!({"audience":audience}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{audience}");
    }

    // A change that MySQL refuses leaves no public copy.
    let mut db = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    db.query_drop(
        "CREATE TRIGGER refuse BEFORE UPDATE ON media FOR EACH ROW SIGNAL SQLSTATE '45000'",
    )
    .unwrap();
    let status = send(&app, "PUT", &edit, Some(&json!({"audience":"public"}))).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    db.query_drop("DROP TRIGGER refuse").unwrap();
    assert_eq!(status_of(&public[0]).await, StatusCode::NOT_FOUND);
    assert_eq!(opens_for().await, [false, false, false, true]);

    // It can open again, and deleting it leaves no copy behind.
    admin_call(&app, "PUT", &edit, Some(json!({"audience":"public"}))).await;
    assert_eq!(status_of(&public[0]).await, StatusCode::OK);
    assert_eq!(shown().await, Value::Null);
    publish_changed(&app, "home", |page| page["fields"]["report"] = "".into()).await;
    assert_eq!(
        send(&app, "DELETE", &edit, None).await,
        StatusCode::NO_CONTENT
    );
    for key in [id.to_owned(), format!("members/{id}")] {
        assert!(app.media.head(&key.into()).await.is_err());
    }
}

/// An import must not put a protected file at its public address, not even one it already has.
#[tokio::test]
async fn imports_and_exports_keep_a_pdf_for_members_closed() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let id = IMPORTED_IMAGE;
    let (open, closed) = (store.join(id), store.join("members").join(id));
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    let package = |audience: Option<Value>| {
        let mut data = json!({"id":id, "filename":"pay.pdf"});
        if let Some(audience) = audience {
            data["audience"] = audience;
        }
        let page = json!({"schema_version":2,"kind":"page","data":{"id":"first","title":"First","slug":"/first",
            "template_id":"homepage","components":[{"id":"t","type_id":"text","region":"main","fields":{"title":"T","body":
            json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Pay","marks":[
                {"type":"link","attrs":{"href":format!("/media/{id}/pay.pdf")}}]}]}]}).to_string()}}]}});
        let media = json!({"schema_version":2,"kind":"media","data":data});
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        for (name, bytes) in [
            (
                "pages/first.yaml".to_owned(),
                serde_yaml_ng::to_string(&page).unwrap().into_bytes(),
            ),
            (
                format!("media/{id}.yaml"),
                serde_yaml_ng::to_string(&media).unwrap().into_bytes(),
            ),
            (format!("media/{id}"), PDF.to_vec()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, &bytes).unwrap();
        }
        zip.finish().unwrap();
    };
    // Said, or left out later: closed. Only a package that says so opens it.
    for (audience, is_open) in [
        (None, true),
        (Some(json!("members")), false),
        (None, false),
        (Some(json!("public")), true),
        (Some(json!("members")), false),
    ] {
        package(audience.clone());
        let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
        assert!(ok, "{text}");
        assert_eq!(open.exists(), is_open, "{audience:?}: {text}");
        assert_eq!(
            bootstrap(&app).await.media[0].media.audience.is_public(),
            is_open
        );
    }
    // An import that was stopped left a public copy of a file that has no row yet.
    let late = setup().await;
    let late_store = dir.path().join("late");
    std::fs::create_dir(&late_store).unwrap();
    std::fs::write(late_store.join(id), PDF).unwrap();
    package(Some(json!("members")));
    let (ok, text) = package_cli(&late, &late_store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    assert!(!late_store.join(id).exists() && late_store.join("members").join(id).exists());

    // Groups are written as in JSON, for pages, components and files alike.
    let students = json!({"groups":["students"]});
    let named = json!({"revision":0, "groups":[{"id":"students", "name":"Students"}]});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(named.clone())).await;
    package(Some(students.clone()));
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    let mut first = admin_call(&app, "GET", "/api/admin/pages/first", None).await;
    first["audience"] = students.clone();
    first["components"][0]["shown_to"] = students.clone();
    admin_call(&app, "PUT", "/api/admin/pages/first", Some(first)).await;
    package(Some(json!({"groups":["nobody"]})));
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains("no member group nobody"), "{text}");

    let copy = dir.path().join("copy.zip");
    let (ok, text) = package_cli(&app, &store, &["export", "/first", copy.to_str().unwrap()]);
    assert!(ok, "{text}");
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&copy).unwrap()).unwrap();
    let entry = archive.by_name("pages/first.yaml").unwrap();
    let page: Value = serde_yaml_ng::from_reader(entry).unwrap();
    let page = &page["data"];
    assert_eq!(page["audience"], students);
    assert_eq!(page["components"][0]["shown_to"], students);
    let other = setup().await;
    let other_store = dir.path().join("other");
    let import = ["import", copy.to_str().unwrap(), "--apply"];
    // Another installation needs the group first, and says so.
    let (ok, text) = package_cli(&other, &other_store, &import);
    assert!(!ok && text.contains("no member group students"), "{text}");
    assert!(!other_store.join("members").join(id).exists());
    admin_call(&other, "PUT", "/api/admin/member-groups", Some(named)).await;
    let (ok, text) = package_cli(&other, &other_store, &import);
    assert!(ok, "{text}");
    assert!(closed.exists() && !other_store.join(id).exists());
    assert_eq!(
        std::fs::read(other_store.join("members").join(id)).unwrap(),
        PDF
    );
}

#[tokio::test]
async fn versions_that_are_all_for_everyone_show_only_the_first() {
    let app = headless_setup().await;
    let id = create_test_page(&app, "/pay").await.id.to_string();
    publish_changed(&app, &id, |page| {
        page["components"] = json!([
            {"id":"new", "type_id":"text", "region":"main", "version_of":"old", "fields":{"title":"Word-new", "body":""}},
            {"id":"old", "type_id":"text", "region":"main", "fields":{"title":"Word-old", "body":""}},
        ]);
    })
    .await;
    // The draft is still whole and for everyone.
    let page = find_page(&app, &id).await;
    assert_eq!(
        (page.components.len(), json!(page.audience)),
        (2, json!("public"))
    );
    let headless = "/api/headless/content?slug=/pay";
    for body in [
        app_reads(&app, headless).await.1.to_string(),
        app_reads(&app, &format!("{headless}&audience=members"))
            .await
            .1
            .to_string(),
        visitor_gets(&app, "/api/content?slug=/pay").await.1,
    ] {
        assert!(body.contains("Word-new"), "{body}");
        assert!(
            !body.contains("Word-old") && !body.contains("version_of"),
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_package_that_does_not_say_who_sees_a_component_opens_nothing() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let id = create_test_page(&app, "/pay").await.id.to_string();
    let url = format!("/api/admin/pages/{id}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["components"] = json!([
        {"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "version_of":"g", "fields":{"title":"M", "body":""}},
        {"id":"g", "type_id":"text", "region":"main", "fields":{"title":"G", "body":""}},
    ]);
    admin_call(&app, "PUT", &url, Some(page)).await;
    let exported = export_package(&app, "/pay").await;
    let entry = |name: &str| {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&exported)).unwrap();
        let value: Value = serde_yaml_ng::from_reader(archive.by_name(name).unwrap()).unwrap();
        value
    };
    let name = format!("pages/{id}.yaml");
    let said = entry(&name);
    // Null says "everyone", which a missing key does not.
    let components = &said["data"]["components"];
    assert_eq!(components[0]["shown_to"], "members");
    assert_eq!(components[1].get("shown_to"), Some(&Value::Null));
    let package = |title: &str, shown_to: Option<Value>| {
        let mut value = said.clone();
        value["data"]["title"] = title.into();
        for component in value["data"]["components"].as_array_mut().unwrap() {
            let component = component.as_object_mut().unwrap();
            component.remove("shown_to");
            component.remove("version_of");
            component.extend(shown_to.clone().map(|to| ("shown_to".to_owned(), to)));
        }
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(&name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut zip,
            serde_yaml_ng::to_string(&value).unwrap().as_bytes(),
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    };
    let install = async |body: Vec<u8>| {
        let answer = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, body).await;
        assert_eq!(answer.status(), StatusCode::OK);
    };
    let kept = async |title: &str| {
        let page = admin_call(&app, "GET", &url, None).await;
        assert_eq!(page["title"], title);
        assert_eq!(page["components"][0]["shown_to"], "members", "{title}");
        assert_eq!(page["components"][0]["version_of"], "g", "{title}");
    };
    install(package("Browser", None)).await;
    kept("Browser").await;
    let file = dir.path().join("site.zip");
    for (title, more) in [("Forced", &["--force"][..]), ("Later", &[])] {
        std::fs::write(&file, package(title, None)).unwrap();
        let args = [&["import", file.to_str().unwrap(), "--apply"], more].concat();
        let (ok, text) = package_cli(&app, &store, &args);
        assert!(ok, "{text}");
        kept(title).await;
    }
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    install(package("Trashed", None)).await;
    kept("Trashed").await;
    install(package("Opened", Some(Value::Null))).await;
    let page = admin_call(&app, "GET", &url, None).await;
    assert_eq!(page["components"][0].get("shown_to"), None);
}

/// Closing counts at once and nobody reviews it, so editors can do only that.
#[tokio::test]
async fn editors_close_pdfs_but_do_not_open_them_to_more_people() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let named = json!([{"id":"a", "name":"A"}, {"id":"b", "name":"B"}]);
    let groups = json!({"revision":0, "groups":named});
    admin_call(&app, "PUT", "/api/admin/member-groups", Some(groups)).await;
    let file: Value = read(upload(&app.app, &app.cookie, "a.pdf", PDF.to_vec()).await).await;
    let uri = format!("/api/admin/media/{}", file["id"].as_str().unwrap());
    let set = async |who: &str, audience: Value| {
        let body = json!({"audience": audience});
        call(&scoped, "PUT", &uri, Some(who), Some(&body))
            .await
            .status()
    };
    let (both, one) = (json!({"groups":["a", "b"]}), json!({"groups":["a"]}));
    for (audience, status) in [
        (json!("members"), StatusCode::OK),
        (json!("public"), StatusCode::FORBIDDEN),
        (both.clone(), StatusCode::OK),
        (json!("members"), StatusCode::FORBIDDEN),
        (one.clone(), StatusCode::OK),
        (one, StatusCode::OK),
        (both, StatusCode::FORBIDDEN),
    ] {
        assert_eq!(set("editor", audience.clone()).await, status, "{audience}");
    }
    assert_eq!(set("reviewer", json!("members")).await, StatusCode::OK);
    assert_eq!(set("admin", json!("public")).await, StatusCode::OK);

    // One request makes one change, so nobody takes a file for closed that is not.
    let both = json!({"alt":"A", "audience":"members"});
    assert_eq!(
        send(&app, "PUT", &uri, Some(&both)).await,
        StatusCode::BAD_REQUEST
    );
}

/// What a stopped server or a slow store leaves behind.
#[tokio::test]
async fn pdfs_return_to_where_their_audience_needs_them() {
    let app = setup().await;
    let state = AppState::open(&app.db.url, None, false, app.media.clone()).unwrap();
    let mut ids = Vec::new();
    for name in ["closed.pdf", "open.pdf", "never.pdf", "edited.pdf"] {
        let file: Value = read(upload(&app.app, &app.cookie, name, PDF.to_vec()).await).await;
        ids.push(file["id"].as_str().unwrap().to_owned());
    }
    for (id, audience) in [
        (&ids[0], "members"),
        (&ids[1], "members"),
        (&ids[1], "public"),
        (&ids[3], "members"),
    ] {
        let uri = format!("/api/admin/media/{id}");
        admin_call(&app, "PUT", &uri, Some(json!({"audience":audience}))).await;
    }
    app.media
        .put(&ids[0].clone().into(), PDF.to_vec().into())
        .await
        .unwrap();
    app.media.delete(&ids[1].clone().into()).await.unwrap();
    // A server from before audiences edits the last one, and a later edit does not open it either.
    let mut db = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    db.exec_drop(
        "UPDATE media SET data=JSON_REMOVE(data,'$.audience','$.opened') WHERE id=?",
        (&ids[3],),
    )
    .unwrap();
    let uri = format!("/api/admin/media/{}", ids[3]);
    admin_call(&app, "PUT", &uri, Some(json!({"folder":"New"}))).await;
    state.place_files().await.unwrap();
    for (id, status) in ids.iter().zip([
        StatusCode::NOT_FOUND,
        StatusCode::OK,
        StatusCode::OK,
        StatusCode::NOT_FOUND,
    ]) {
        assert_eq!(
            call(
                &app.app,
                "GET",
                &format!("/media/{id}"),
                None,
                None::<&Value>
            )
            .await
            .status(),
            status
        );
    }
    // Someone who may open files decides again.
    admin_call(&app, "PUT", &uri, Some(json!({"audience":"public"}))).await;
    let again = format!("/media/{}", ids[3]);
    let again = call(&app.app, "GET", &again, None, None::<&Value>).await;
    assert_eq!(again.status(), StatusCode::OK);
    let own = format!("/api/admin/media/{}/file", ids[0]);
    let own = call(&app.app, "GET", &own, Some(&app.cookie), None::<&Value>).await;
    assert_eq!(body_bytes(own).await, PDF);
}

/// The address of a page for members must not be confirmed by asking for it.
#[tokio::test]
async fn filters_and_sorting_do_not_tell_what_an_answer_hides() {
    let app = headless_setup().await;
    let fields = json!([
        {"name":"u", "label":"U", "kind":"url", "required":false},
        {"name":"r", "label":"R", "kind":"richtext", "required":false},
    ]);
    let mut template = serde_json::to_value(&bootstrap(&app).await.templates[0]).unwrap();
    template["fields"] = fields.clone();
    admin_call(&app, "PUT", "/api/admin/templates/homepage", Some(template)).await;
    let kind = json!({"id":"tip", "name":"Tip", "description":"", "fields":fields});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let secret = create_test_page(&app, "/closed").await.id.to_string();
    publish_changed(&app, &secret, |page| page["audience"] = json!("members")).await;
    let link = |href: &str, page: Option<&str>| {
        let mut attrs = json!({"href":href});
        if let Some(page) = page {
            attrs["page"] = page.into();
        }
        let text = json!({"type":"paragraph","content":[{"type":"text","text":"w","marks":[{"type":"link","attrs":attrs}]}]});
        let cell = json!({"type":"tableCell","content":[text]});
        json!({"type":"doc","content":[text, {"type":"table","content":[{"type":"tableRow","content":[cell]}]}]}).to_string()
    };
    for (slug, u, r) in [
        ("/a", " /closed", link("/closed", Some(&secret))),
        ("/b", "/c", link("/c", None)),
        ("/c", "/b", String::new()),
    ] {
        let id = create_test_page(&app, slug).await.id.to_string();
        let values = json!({"u":u, "r":r});
        publish_changed(&app, &id, |page| page["fields"] = values.clone()).await;
        let item = json!({"type_id":"tip", "name":slug, "fields":values});
        let id = create_id(&app, "/api/admin/items", item).await;
        let publish = format!("/api/admin/items/{id}/publish");
        admin_call(&app, "POST", &publish, Some(json!({"revision":1}))).await;
    }
    let ask = async |list: &str, query: &str| {
        let uri = format!("/api/headless/{list}?{query}");
        let (status, body) = app_reads(&app, &uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert!(!body.to_string().contains("/closed\""), "{uri}: {body}");
        let rows = if list == "query" { "pages" } else { "items" };
        let name = if list == "query" { "slug" } else { "name" };
        let rows = body[rows].as_array().unwrap().iter();
        let names: Vec<String> = rows.map(|row| row[name].as_str().unwrap().into()).collect();
        assert_eq!(body["total"], names.len());
        names
            .into_iter()
            .filter(|name| ["/a", "/b", "/c"].contains(&name.as_str()))
            .collect::<Vec<_>>()
    };
    // `{"content"` is in every rich text, so only what follows could tell two addresses apart.
    let guess = |href: &str| {
        let encoded: String =
            url::form_urlencoded::byte_serialize(link(href, Some(&secret)).as_bytes()).collect();
        format!("field.r.gte={encoded}")
    };
    for list in ["query", "items"] {
        assert_eq!(ask(list, "field.u=/b").await, ["/c"], "{list}");
        for query in [
            "field.u=/closed",
            "field.u=%20/closed",
            "field.u.gte=/closea&field.u.lt=/closez",
        ] {
            assert!(ask(list, query).await.is_empty(), "{list} {query}");
        }
        // Unset values go last, whichever way.
        assert_eq!(
            ask(list, "sort=field.u").await,
            ["/c", "/b", "/a"],
            "{list}"
        );
        assert_eq!(
            ask(list, "sort=-field.u").await,
            ["/b", "/c", "/a"],
            "{list}"
        );
        assert_eq!(
            ask(list, &guess("/closec")).await,
            ask(list, &guess("/closez")).await,
            "{list}"
        );
        // Whoever may read the page may ask for it.
        let member = format!("/api/headless/{list}?audience=members&field.u=%20/closed");
        assert_eq!(app_reads(&app, &member).await.1["total"], 1, "{list}");
    }
}

/// Moves, copies, the trash and actions on many pages write live versions and addresses too.
#[tokio::test]
async fn a_page_for_members_stays_hidden_through_moves_copies_and_the_trash() {
    let app = headless_setup().await;
    let template = create_id(
        &app,
        "/api/admin/templates",
        json!({"name":"Note", "description":"", "regions":[],
            "fields":[{"name":"body", "label":"Body", "kind":"richtext", "required":false}]}),
    )
    .await;
    let new = |title: &str, slug: &str| json!({"title":title, "slug":slug, "template_id":template});
    let club = create_id(&app, "/api/admin/pages", new("Secret club", "/club")).await;
    let url = format!("/api/admin/pages/{club}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = json!("members");
    admin_call(&app, "PUT", &url, Some(page)).await;
    let deal = create_id(&app, "/api/admin/pages", new("Secret deal", "/club/deal")).await;
    let about = create_id(&app, "/api/admin/pages", new("About", "/about")).await;
    // The link names the page, so it keeps an address of long ago in the stored text.
    publish_changed(&app, &about, |page| {
        page["fields"]["body"] = json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[
                {"type":"link", "attrs":{"href":"/long-ago/club", "page":deal}}]}]}]})
        .to_string()
        .into();
    })
    .await;

    let ids = format!("/api/headless/query?id={club}&id={deal}");
    let hidden = async |after: &str, addresses: &[&str]| {
        for address in addresses {
            for uri in ["/api/content", "/api/headless/content"] {
                let uri = format!("{uri}?slug={address}");
                let (status, body) = app_reads(&app, &uri).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{after}: {uri}");
                assert_eq!(body["moved_to"], Value::Null, "{after}: {uri}");
            }
            let (status, body) = visitor_gets(&app, address).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{after}: {address}: {body}");
        }
        for uri in [
            "/sitemap.xml",
            "/api/content?slug=/about",
            "/api/headless/content?slug=/about",
            "/api/headless/pages",
            "/api/headless/query",
            &ids,
        ] {
            let response = key_call(&app.app, "GET", uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{after}: {uri}");
            let body = String::from_utf8(body_bytes(response).await).unwrap();
            let body = body.to_lowercase();
            assert!(
                !body.contains("secret") && !body.contains("club"),
                "{after}: {uri}: {body}"
            );
        }
    };
    let member_page = async |address: &str| {
        let uri = format!("/api/headless/content?slug={address}&audience=members");
        app_reads(&app, &uri).await.1
    };
    let publish_both = async |ids: [&str; 2]| {
        let pages = [find_page(&app, ids[0]).await, find_page(&app, ids[1]).await];
        for page in &pages {
            assert_eq!(json!(page.audience), "members", "{}", page.slug);
        }
        let (status, body) =
            batch(&app, json!({"action":"publish"}), &[&pages[0], &pages[1]]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };

    publish_both([&club, &deal]).await;
    hidden("published together", &["/club", "/club/deal"]).await;
    assert_eq!(
        member_page("/club/deal").await["page"]["title"],
        "Secret deal"
    );
    let (_, found) = app_reads(&app, &format!("{ids}&audience=members")).await;
    assert_eq!(found["total"], 2);

    // A move that goes live at once. Only an app that asks for members hears the new address.
    let section = find_page(&app, &club).await;
    let (status, body) = move_section(&app, &section, "/inner/club", true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut addresses = vec!["/club", "/club/deal", "/inner/club", "/inner/club/deal"];
    hidden("moved live", &addresses).await;
    assert_eq!(
        member_page("/club/deal").await["moved_to"],
        "/inner/club/deal"
    );

    // A move of the drafts keeps the live address as an alias for when they are published.
    let section = find_page(&app, &club).await;
    let (status, body) = batch(
        &app,
        json!({"action":"move", "parent":"/vault"}),
        &[&section],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    addresses.extend(["/vault/club", "/vault/club/deal"]);
    hidden("moved drafts", &addresses).await;
    publish_both([&club, &deal]).await;
    hidden("published the move", &addresses).await;
    assert_eq!(
        member_page("/inner/club/deal").await["moved_to"],
        "/vault/club/deal"
    );

    // Another page that names it still counts as one that points at it.
    let club_link = create_id(&app, "/api/admin/pages", new("Secret list", "/vault/list")).await;
    publish_changed(&app, &club_link, |page| {
        assert_eq!(page["audience"], "public", "nothing is above /vault/list");
        page["audience"] = json!("members");
        page["fields"]["body"] = json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Deal", "marks":[
                {"type":"link", "attrs":{"href":"/vault/club/deal"}}]}]}]})
        .to_string()
        .into();
    })
    .await;
    let list_url = format!("/api/admin/pages/{club_link}");
    let mut draft = admin_call(&app, "GET", &list_url, None).await;
    draft["fields"] = json!({});
    admin_call(&app, "PUT", &list_url, Some(draft)).await;
    let plan = format!("/api/admin/pages/{club}/move?to=/elsewhere");
    let plan = admin_call(&app, "GET", &plan, None).await;
    let pointing: Vec<_> = plan["dependents"].as_array().unwrap().iter().collect();
    assert!(
        pointing.iter().any(|page| page["id"] == club_link),
        "{plan}"
    );

    // Copies are for members too.
    let input = json!({"title":"Secret copy", "slug":"/copy", "descendants":true});
    let copy = create_id(&app, &format!("/api/admin/pages/{club}/duplicate"), input).await;
    let pages = bootstrap(&app).await.pages;
    let below = pages.iter().find(|page| page.slug == "/copy/deal").unwrap();
    publish_both([&copy, below.id.as_str()]).await;
    addresses.extend(["/copy", "/copy/deal"]);
    hidden("copied", &addresses).await;

    // Deleted, listed in the trash with its audience, and back as a draft for members.
    let section = find_page(&app, &club).await;
    let (status, body) = batch(&app, json!({"action":"delete"}), &[&section]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    hidden("deleted", &addresses).await;
    assert_eq!(member_page("/vault/club").await["page"], Value::Null);
    let trash = admin_call(&app, "GET", "/api/admin/trash", None).await;
    let trashed = trash["pages"].as_array().unwrap();
    assert_eq!(trashed.len(), 2);
    assert!(trashed.iter().all(|page| page["audience"] == "members"));
    let restore = format!("/api/admin/trash/pages/{club}/restore");
    let (status, body) = ask(&app, "POST", &restore, json!({"descendants":true})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    publish_both([&club, &deal]).await;
    hidden("restored", &addresses).await;
    assert_eq!(
        member_page("/vault/club").await["page"]["title"],
        "Secret club"
    );
}

#[tokio::test]
async fn no_client_makes_a_page_for_members_public_without_saying_so() {
    let app = mcp_setup().await;
    let club = create_test_page(&app, "/club").await;
    let url = format!("/api/admin/pages/{}", club.id);
    let mut page = json!(club);
    page["audience"] = json!("members");
    page = admin_call(&app, "PUT", &url, Some(page)).await;
    // A client from before audiences sends the page back without one.
    page.as_object_mut().unwrap().remove("audience");
    page = admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(page["audience"], "members");
    let token = agent_token(&app, &app.cookie, true).await;
    page.as_object_mut().unwrap().remove("audience");
    let saved = tool(&app, &token, "save_page", page.clone()).await.unwrap();
    assert_eq!(saved["audience"], "members");
    page["audience"] = json!("everyone");
    assert_eq!(
        send(&app, "PUT", &url, Some(&page)).await,
        StatusCode::BAD_REQUEST
    );

    // A new page starts with the audience of the nearest page above it.
    for (slug, audience) in [
        ("/club/offers", "members"),
        ("/club/2027/january", "members"),
        ("/clubs", "public"),
    ] {
        assert_eq!(
            json!(create_test_page(&app, slug).await.audience),
            audience,
            "{slug}"
        );
    }

    // The audience travels in a package.
    let package = export_package(&app, "/club").await;
    let other = setup().await;
    let response = raw_call(
        &other.app,
        "POST",
        "/api/admin/package",
        &other.cookie,
        package,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json!(find_page(&other, club.id.as_str()).await.audience),
        "members"
    );

    // Without one, as in a package from before audiences, a page keeps what it has, and a new
    // page starts as one made in the editor does.
    let new_id = "0b9e6a6e-6f0c-4c58-9d0e-3f7a7f0b6d11";
    let stripped = repack(&export_package(&app, "/").await, |files| {
        let mut new_page = None;
        for (name, file) in files
            .iter_mut()
            .filter(|(name, _)| name.starts_with("pages/"))
        {
            let audience = file["data"].as_object_mut().unwrap().remove("audience");
            assert!(audience.is_some(), "{name} does not say whom it is for");
            if file["data"]["slug"] == "/club" {
                let mut copy = file.clone();
                copy["data"]["id"] = json!(new_id);
                copy["data"]["slug"] = json!("/club/new");
                new_page = Some(copy);
                file["data"]["title"] = json!("Club, renamed");
            }
        }
        files.insert(format!("pages/{new_id}.yaml"), new_page.unwrap());
    });
    for target in [&app, &other, &setup().await] {
        let uri = "/api/admin/package";
        let response = raw_call(&target.app, "POST", uri, &target.cookie, stripped.clone()).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    for (target, id, audience) in [
        (&app, club.id.as_str(), "members"),
        (&app, new_id, "members"),
        (&app, "home", "public"),
        (&other, club.id.as_str(), "members"),
        (&other, new_id, "members"),
    ] {
        let page = find_page(target, id).await;
        assert_eq!(json!(page.audience), audience, "{}", page.slug);
    }
    assert_eq!(
        find_page(&app, club.id.as_str()).await.title,
        "Club, renamed"
    );

    // Nor does a page that comes back from such a package while it is in the trash.
    let page = find_page(&app, new_id).await;
    let (status, body) = batch(&app, json!({"action":"move", "parent":"/"}), &[&page]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let moved = export_package(&app, "/new").await;
    let moved = repack(&moved, |files| {
        for file in files.values_mut() {
            file["data"].as_object_mut().unwrap().remove("audience");
        }
    });
    let url = format!("/api/admin/pages/{new_id}");
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, moved).await;
    assert_eq!(response.status(), StatusCode::OK);
    let back = find_page(&app, new_id).await;
    assert_eq!(
        (back.slug.as_str(), json!(back.audience)),
        ("/new", json!("members"))
    );
}

/// The statements are those of a server from before audiences.
#[tokio::test]
async fn an_older_server_can_neither_show_nor_open_a_page_for_members() {
    let app = headless_setup().await;
    let secret = create_test_page(&app, "/secret").await.id.to_string();
    let publish = format!("/api/admin/pages/{secret}/publish");
    publish_changed(&app, &secret, |_| {}).await;
    publish_changed(&app, &secret, |page| page["audience"] = json!("members")).await;
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();

    // It finds no live page, whether by path, in the sitemap or by an old address.
    let live: Option<i64> = old_server
        .exec_first("SELECT 1 FROM snapshots WHERE page_id=?", (&secret,))
        .unwrap();
    assert_eq!(live, None);

    // It writes back a page without its audience. The setting stays.
    let without = "UPDATE pages SET slug=slug,data=JSON_REMOVE(data,'$.audience') WHERE id=?";
    old_server.exec_drop(without, (&secret,)).unwrap();
    let stored = find_page(&app, &secret).await;
    assert_eq!(json!(stored.audience), "members");

    // It cannot publish the page, by hand or on schedule.
    let mut content: Value = {
        let uri = "/api/headless/content?slug=/secret&audience=members";
        app_reads(&app, uri).await.1
    };
    content["page"].as_object_mut().unwrap().remove("audience");
    let insert = "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by) VALUES(?,'/secret',?,NULL,NULL)";
    let refused = old_server.exec_drop(insert, (&secret, content.to_string()));
    assert!(refused.unwrap_err().to_string().contains("not_for_members"));

    // Its trash would forget the audience, so it cannot delete the page. It does not see one
    // that this version deleted.
    let refused = old_server.exec_drop("DELETE FROM pages WHERE id=?", (&secret,));
    assert!(refused.unwrap_err().to_string().contains("member_pages"));
    let gone = create_test_page(&app, "/secret/gone").await;
    let gone_url = format!("/api/admin/pages/{}", gone.id);
    assert_eq!(
        send(&app, "DELETE", &gone_url, None).await,
        StatusCode::NO_CONTENT
    );
    let listed: Option<i64> = old_server
        .query_first("SELECT 1 FROM trash WHERE kind='page'")
        .unwrap();
    assert_eq!(listed, None);

    // What it scheduled goes live for members once this version runs again.
    old_server
        .exec_drop(
            "REPLACE INTO scheduled_publications(page_id,publish_at,unpublish_at,revision,scheduled_by,error,data) VALUES(?,1,NULL,?,'admin',NULL,?)",
            (&secret, stored.revision, content.to_string()),
        )
        .unwrap();
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    assert_eq!(state.publish_due().await, Ok(1));
    assert_eq!(
        bootstrap(&app).await.live_for_members,
        std::slice::from_ref(&secret)
    );
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::NOT_FOUND
    );

    // A draft that is for everyone again is open to it. Its publication replaces the one for
    // members when this version starts.
    let url = format!("/api/admin/pages/{secret}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["audience"] = json!("public");
    let page = admin_call(&app, "PUT", &url, Some(page)).await;
    let mut undone = old_server.start_transaction(Default::default()).unwrap();
    undone
        .exec_drop("DELETE FROM pages WHERE id=?", (&secret,))
        .unwrap();
    undone.rollback().unwrap();
    old_server
        .exec_drop(insert, (&secret, content.to_string()))
        .unwrap();
    drop(AppState::open(&app.db.url, None, false, memory()).unwrap());
    let (_, listed) = app_reads(&app, "/api/headless/pages?audience=members").await;
    let listed: Vec<&Value> = listed.as_array().unwrap().iter().collect();
    let found: Vec<_> = listed
        .iter()
        .filter(|page| page["slug"] == "/secret")
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["audience"], "public");

    // This version can close a page that the older one published, and publish it later.
    let mut page = page;
    page["audience"] = json!("members");
    let page = admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::OK
    );
    admin_call(
        &app,
        "POST",
        &publish,
        Some(json!({"revision": page["revision"]})),
    )
    .await;
    assert_eq!(
        visitor_gets(&app, "/api/content?slug=/secret").await.0,
        StatusCode::NOT_FOUND
    );
}

/// The older server's site shows what guests see, and it cannot put the rest there.
#[tokio::test]
async fn an_older_server_shows_only_what_guests_see_of_a_page_with_versions() {
    let app = headless_setup().await;
    let id = create_test_page(&app, "/pay").await.id.to_string();
    publish_changed(&app, &id, |page| {
        page["components"] = json!([
            {"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "version_of":"g",
                "fields":{"title":"For-members", "body":""}},
            {"id":"g", "type_id":"text", "region":"main", "fields":{"title":"For-guests", "body":""}},
        ]);
    })
    .await;
    let mut old_server = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let live: String = old_server
        .exec_first("SELECT data FROM snapshots WHERE page_id=?", (&id,))
        .unwrap()
        .unwrap();
    assert!(
        live.contains("For-guests") && !live.contains("For-members"),
        "{live}"
    );
    let publish = "UPDATE snapshots SET older_server=DEFAULT WHERE page_id=?";
    let refused = old_server.exec_drop(publish, (&id,));
    assert!(refused.unwrap_err().to_string().contains("not_for_members"));
    let refused = old_server.exec_drop("DELETE FROM pages WHERE id=?", (&id,));
    assert!(refused.unwrap_err().to_string().contains("member_pages"));

    // A server that knows pages for members but no versions does not list it in the trash.
    let trashed = create_test_page(&app, "/pay/trashed").await.id.to_string();
    let url = format!("/api/admin/pages/{trashed}");
    let mut page = admin_call(&app, "GET", &url, None).await;
    page["components"] = json!([{"id":"m", "type_id":"text", "region":"main", "shown_to":"members", "fields":{"title":"M", "body":""}}]);
    admin_call(&app, "PUT", &url, Some(page)).await;
    assert_eq!(
        send(&app, "DELETE", &url, None).await,
        StatusCode::NO_CONTENT
    );
    let listed: Option<i64> = old_server
        .query_first("SELECT 1 FROM trash WHERE kind IN ('page','members')")
        .unwrap();
    assert_eq!(listed, None);

    // It writes back a draft without saying who sees what. Until someone looks at it, the page
    // is for members rather than all of it for everyone.
    let mut draft = serde_json::to_value(find_page(&app, &id).await).unwrap();
    for component in draft["components"].as_array_mut().unwrap() {
        component.as_object_mut().unwrap().remove("shown_to");
        component.as_object_mut().unwrap().remove("version_of");
    }
    old_server
        .exec_drop(
            "UPDATE pages SET data=? WHERE id=?",
            (draft.to_string(), &id),
        )
        .unwrap();
    assert_eq!(json!(find_page(&app, &id).await.audience), "members");
}
