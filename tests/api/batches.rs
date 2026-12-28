//! Duplicating pages, and publishing, moving or deleting many at once.
use super::*;

#[tokio::test]
async fn duplicating_a_page_copies_its_draft_and_links_copies_to_each_other() {
    let app = setup().await;
    let home = "home".to_owned();
    let mut parent = create_test_page(&app, "/campaign").await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let other = create_test_page(&app, "/campaigns").await;
    parent.aliases = vec![path("/offer")];
    parent.components =
        serde_json::from_value(json!([{"id":"c", "type_id":"cards", "region":"main",
        "hidden":true, "fields":{"title":"Read more", "cards":[
            {"title":"Terms", "link":child.id}, {"title":"Home", "link":home}]}}]))
        .unwrap();
    let url = format!("/api/admin/pages/{}", parent.id);
    let (_, saved) = ask(&app, "PUT", &url, json!(parent)).await;
    let publish = json!({"revision": saved["revision"]});
    let (status, _) = ask(&app, "POST", &format!("{url}/publish"), publish).await;
    assert_eq!(status, StatusCode::OK);

    let duplicate = format!("{url}/duplicate");
    let input = json!({"title":"Winter", "slug":"/winter", "descendants":true});
    let (status, copy) = ask(&app, "POST", &duplicate, input.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let pages = bootstrap(&app).await.pages;
    let at = |slug: &str| pages.iter().find(|p| p.slug == *slug).unwrap();
    let copied_child = at("/winter/terms");
    assert_ne!(copied_child.id, child.id);
    assert_eq!(copied_child.title, child.title);
    let cards = &copy["components"][0]["fields"]["cards"];
    assert_eq!(cards[0]["link"], json!(copied_child.id));
    assert_eq!(cards[1]["link"], "home");
    assert_eq!(copy["components"][0]["hidden"], true);
    assert_eq!(copy["title"], "Winter");
    assert_eq!(copy["revision"], 1);
    assert_eq!(copy["published_revision"], Value::Null);
    assert_eq!(copy["aliases"], json!([]));
    // The original stays as it was, and a page beside it is not one below it.
    assert_eq!(json!(at("/campaign"))["components"], saved["components"]);
    assert!(!pages.iter().any(|p| p.slug == "/winters"));
    assert_eq!(at("/campaigns").id, other.id);

    // One taken path stops the whole copy.
    create_test_page(&app, "/spring/terms").await;
    let input = json!({"title":"Spring", "slug":"/spring", "descendants":true});
    let (status, _) = ask(&app, "POST", &duplicate, input).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let before = bootstrap(&app).await.pages.len();
    // Alone, and into itself, it copies one page.
    let input = json!({"title":"Copy", "slug":"/campaign/copy"});
    let (status, copy) = ask(&app, "POST", &duplicate, input).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        copy["components"][0]["fields"]["cards"][0]["link"],
        json!(child.id)
    );
    assert_eq!(bootstrap(&app).await.pages.len(), before + 1);
}

async fn live_title(app: &TestApp, slug: &str) -> Value {
    let url = format!("/api/content?slug={slug}");
    ask(app, "GET", &url, Value::Null).await.1["page"]["title"].take()
}

#[tokio::test]
async fn a_batch_publishes_all_pages_or_none_even_when_they_swap_paths() {
    let app = setup().await;
    let a = create_test_page(&app, "/a").await;
    let b = create_test_page(&app, "/b").await;
    let c = create_test_page(&app, "/c").await;
    let (status, changed) = batch(&app, json!({"action":"publish"}), &[&a, &b]).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed, json!([a.id, b.id]));

    // The drafts trade places, which one publication at a time could never put live.
    let save = async |page: &Page, slug: &str, title: &str| {
        let mut page = json!(page);
        page["slug"] = json!(slug);
        page["title"] = json!(title);
        let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
        let (status, saved) = ask(&app, "PUT", &url, page).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        serde_json::from_value::<Page>(saved).unwrap()
    };
    let mut moved = save(&a, "/temporary", "Was A").await;
    // The move kept /a for the page that is live there, which gives it up here.
    assert_eq!(moved.aliases, vec![path("/a")]);
    moved.aliases.clear();
    let moved = save(&moved, "/temporary", "Was A").await;
    let mut new_b = save(&b, "/a", "Was B").await;
    new_b.aliases.clear();
    let new_b = save(&new_b, "/a", "Was B").await;
    let new_a = save(&moved, "/b", "Was A").await;
    let publish = json!({"action":"publish"});
    let (status, _) = batch(&app, publish.clone(), &[&new_a]).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Both stale pages are named, and the page that could go live stays offline.
    let (status, error) = batch(&app, publish.clone(), &[&a, &c, &b]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "/b: someone saved a newer version; /a: someone saved a newer version"
    );
    assert_eq!(live_title(&app, "/c").await, Value::Null);

    let (status, error) = batch(&app, publish, &[&new_a, &new_b]).await;
    assert_eq!(status, StatusCode::OK, "{error}");
    assert_eq!(live_title(&app, "/a").await, "Was B");
    assert_eq!(live_title(&app, "/b").await, "Was A");

    let pages = bootstrap(&app).await.pages;
    let current: Vec<_> = pages
        .iter()
        .filter(|page| page.id == a.id || page.id == b.id)
        .collect();
    let (status, _) = batch(&app, json!({"action":"unpublish"}), &current).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(live_title(&app, "/a").await, Value::Null);
    assert_eq!(live_title(&app, "/b").await, Value::Null);
}

#[tokio::test]
async fn a_batch_moves_pages_with_what_is_below_them_or_moves_nothing() {
    let app = setup().await;
    let mut pages = Vec::new();
    for slug in ["/x", "/x/y", "/x/y/z", "/q/y", "/xy", "/to"] {
        pages.push(create_test_page(&app, slug).await);
    }
    let [x, xy_page, z, other_y, beside, _] = &pages[..] else {
        panic!()
    };
    let to = json!({"action":"move", "parent":"/to"});
    // Two pages that end alike cannot share a place.
    let (status, error) = batch(&app, to.clone(), &[xy_page, other_y]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let error = error["error"].as_str().unwrap();
    assert!(error.starts_with("/to/y: "), "{error}");
    let (status, _) = batch(&app, json!({"action":"move", "parent":"/x/y"}), &[x]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A listed page below another listed page keeps its place under it.
    let (status, changed) = batch(&app, to, &[z, x]).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let now = bootstrap(&app).await.pages;
    let slug = |page: &Page| now.iter().find(|p| p.id == page.id).unwrap().slug.clone();
    assert_eq!(slug(x), path("/to/x"));
    assert_eq!(slug(xy_page), path("/to/x/y"));
    assert_eq!(slug(z), path("/to/x/y/z"));
    assert_eq!(slug(beside), path("/xy"));
    assert_eq!(changed.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_batch_deletes_a_section_whose_pages_link_to_each_other() {
    let app = setup().await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let link_to = async |slug: &str, id: &str| {
        let mut page = create_test_page(&app, slug).await;
        page.components = serde_json::from_value(json!([{"id":"c", "type_id":"cards",
            "region":"main", "fields":{"title":"More", "cards":[{"title":"Terms", "link":id}]}}]))
        .unwrap();
        let url = format!("/api/admin/pages/{}", page.id);
        let (status, saved) = ask(&app, "PUT", &url, json!(page)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        serde_json::from_value::<Page>(saved).unwrap()
    };
    let parent = link_to("/campaign", child.id.as_str()).await;
    let beside = create_test_page(&app, "/campaigns").await;
    let outside = link_to("/outside", child.id.as_str()).await;
    batch(&app, json!({"action":"publish"}), &[&parent, &child]).await;

    let delete = json!({"action":"delete"});
    let (status, error) = batch(&app, delete.clone(), &[&parent]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "/campaign/terms: page is still linked from /outside"
    );
    assert_ne!(live_title(&app, "/campaign").await, Value::Null);

    // The homepage never takes the site with it.
    let pages = bootstrap(&app).await.pages;
    let home = pages.iter().find(|page| page.id == "home").unwrap();
    let (status, _) = batch(&app, delete.clone(), &[home]).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, deleted) = batch(&app, delete, &[&parent, &outside]).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted, json!([parent.id, outside.id, child.id]));
    let left = bootstrap(&app).await.pages;
    assert!(left.iter().any(|page| page.id == beside.id));
    assert!(!left.iter().any(|page| page.id == child.id));
    assert_eq!(live_title(&app, "/campaign/terms").await, Value::Null);
    let url = format!("/api/admin/trash/pages/{}/restore", parent.id);
    let (status, back) = ask(&app, "POST", &url, json!({"descendants":true})).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["pages"].as_array().unwrap().len(), 2);
    assert_eq!(back["left_out"], json!([]));
}

#[tokio::test]
async fn a_batch_respects_roles_and_paths() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let news = create_test_page(&app, "/news").await;
    let private = create_test_page(&app, "/private").await;
    let refused = StatusCode::FORBIDDEN;
    for (action, pages, status) in [
        (json!({"action":"submit"}), vec![&news], StatusCode::OK),
        (json!({"action":"submit"}), vec![&news, &private], refused),
        (json!({"action":"publish"}), vec![&news], refused),
        (
            json!({"action":"move", "parent":"/private"}),
            vec![&news],
            refused,
        ),
        (
            json!({"action":"move", "parent":"/news"}),
            vec![&private],
            refused,
        ),
    ] {
        let mut body = action.clone();
        body["pages"] = pages
            .iter()
            .map(|page| json!({"id": page.id, "revision": page.revision}))
            .collect();
        let url = "/api/admin/batch";
        let response = call(&scoped, "POST", url, Some("editor"), Some(&body)).await;
        assert_eq!(response.status(), status, "{action}");
    }
    let reviews = bootstrap(&app).await.reviews;
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].id, news.id);
}

#[tokio::test]
async fn editors_duplicate_only_from_and_into_their_paths() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let news = create_test_page(&app, "/news").await;
    let private = create_test_page(&app, "/private").await;
    for (id, slug, status) in [
        (&news.id, "/news/copy", StatusCode::CREATED),
        (&news.id, "/newspaper", StatusCode::FORBIDDEN),
        (&private.id, "/news/leak", StatusCode::FORBIDDEN),
    ] {
        let url = format!("/api/admin/pages/{id}/duplicate");
        let input = json!({"title":"Copy", "slug":slug});
        let response = call(&scoped, "POST", &url, Some("editor"), Some(&input)).await;
        assert_eq!(response.status(), status, "{slug}");
    }
}
