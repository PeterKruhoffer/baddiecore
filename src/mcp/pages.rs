//! The tools for pages: finding, reading and writing them, and sending them to a reviewer.
use std::collections::BTreeMap;

use axum::extract::{Path, Query};
use mysql::prelude::Queryable;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{as_member, input, output};
use crate::{
    ApiError, AppState, Bootstrap, FieldValue, Json, Omitted, Page, PageId, Result, SitePath,
    agents::Caller,
    bootstrap, dates,
    db::{db_error, parse, require_page},
    headless, history, pages, path_id, workflow,
};

#[derive(Deserialize)]
struct PageArgument {
    page: String,
}

/// Resolves a path or ID. The caller checks access to the page itself.
async fn find_page(state: &AppState, caller: &Caller, input: PageArgument) -> Result<PageId> {
    let Some(path) = SitePath::parse(&input.page) else {
        return path_id(&input.page);
    };
    state
        .read_as(caller.editor.clone(), move |db, access| {
            access.page(&path)?;
            let id: Option<String> = db
                .exec_first("SELECT id FROM pages WHERE slug=?", (&path,))
                .map_err(db_error)?;
            path_id(&id.ok_or_else(ApiError::not_found)?)
        })
        .await
}

pub(super) async fn get_site(state: &AppState, caller: &Caller) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let data: Bootstrap<Omitted, workflow::SubmittedPage> = bootstrap::read(cms, member).await?.0;
    let pages: Vec<Value> = data
        .pages
        .iter()
        .map(|page| {
            let status = match page.published_revision {
                Some(revision) if revision == page.revision => "published",
                Some(_) => "published_with_draft_changes",
                None if data
                    .previously_published
                    .iter()
                    .any(|id| page.id == id.as_str()) =>
                {
                    "unpublished"
                }
                None => "never_published",
            };
            let review = data.reviews.iter().find(|review| review.id == page.id);
            let schedule = data.schedules.iter().find(|item| item.page_id == page.id);
            let expiry = data.expiries.iter().find(|item| item.page_id == page.id);
            json!({
                "id": page.id,
                "title": page.title,
                "slug": page.slug,
                "template_id": page.template_id,
                "audience": page.audience,
                "live_for_members": page.published_revision.map(|_| {
                    data.live_for_members.iter().any(|id| page.id == id.as_str())
                }),
                "revision": page.revision,
                "status": status,
                "review": review.map(|review| &review.status),
                "scheduled_for": schedule.map(|schedule| schedule.publish_at),
                "unpublish_at": expiry.map(|expiry| expiry.unpublish_at),
            })
        })
        .collect();
    let templates: Vec<Value> = data
        .templates
        .iter()
        .map(|template| json!({"id": template.id, "name": template.name}))
        .collect();
    Ok(
        json!({"you": data.access, "pages": pages, "templates": templates, "member_groups": data.member_groups.groups}),
    )
}

pub(super) async fn get_page(state: &AppState, caller: &Caller, arguments: Value) -> Result<Value> {
    let id = find_page(state, caller, input(arguments)?).await?;
    state
        .read_as(caller.editor.clone(), move |db, access| {
            let page = require_page(db, &id)?;
            access.page(&page.slug)?;
            let review: Option<String> = db
                .exec_first("SELECT data FROM reviews WHERE id=?", (&id,))
                .map_err(db_error)?;
            let review = review
                .map(|raw| parse::<workflow::Review>(&raw))
                .transpose()?
                .filter(|review| access.allows(&review.content.page.slug));
            Ok(json!({"page": page, "review": review.map(|r| review_summary(&r))}))
        })
        .await
}

pub(super) async fn get_history(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let id = find_page(state, caller, input(arguments)?).await?;
    output(history::list(cms, member, Path(id.into())).await?.0)
}

pub(super) async fn create_page(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let page = pages::create_page(cms, member, Json(input(arguments)?))
        .await?
        .1
        .0;
    Ok(page_summary(&page))
}

pub(super) async fn save_page(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let update: pages::PageUpdate = input(arguments)?;
    let id = Path(update.page.id.to_string());
    Ok(page_summary(
        &pages::update_page(cms, member, id, Json(update)).await?.0,
    ))
}

#[derive(Deserialize)]
struct FieldChange {
    page: String,
    revision: i64,
    component_id: Option<String>,
    fields: BTreeMap<String, Option<FieldValue>>,
}

pub(super) async fn set_fields(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let change: FieldChange = input(arguments)?;
    let id = find_page(state, caller, PageArgument { page: change.page }).await?;
    let mut page = state
        .read_as(caller.editor.clone(), move |db, access| {
            let page = require_page(db, &id)?;
            access.page(&page.slug)?;
            Ok(page)
        })
        .await?;
    let fields = match &change.component_id {
        None => &mut page.fields,
        Some(id) => {
            &mut page
                .components
                .iter_mut()
                .find(|component| component.id == *id)
                .ok_or_else(|| {
                    ApiError::bad(format!(
                        "the page has no component {id}; get_page lists its components"
                    ))
                })?
                .fields
        }
    };
    for (name, value) in change.fields {
        match value {
            Some(value) => fields.insert(name, value),
            None => fields.remove(&name),
        };
    }
    // The save compares this with the stored revision under the lock, so a
    // save between the read above and that check still fails.
    page.revision = change.revision;
    let id = Path(page.id.to_string());
    Ok(page_summary(
        &pages::update_page(cms, member, id, Json(page.into()))
            .await?
            .0,
    ))
}

pub(super) async fn preview_link(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let id = find_page(state, caller, input(arguments)?).await?;
    output(
        headless::issue_preview(
            cms,
            member,
            Path(id.into()),
            Query(Default::default()),
            Query(Default::default()),
        )
        .await?
        .0,
    )
}

#[derive(Deserialize)]
struct Submission {
    page: String,
    revision: i64,
    #[serde(default)]
    publish_at: Option<String>,
    #[serde(default)]
    unpublish_at: Option<String>,
    #[serde(default)]
    message: String,
}

pub(super) async fn submit_for_review(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let submission: Submission = input(arguments)?;
    let time = |name: &str, value: Option<String>| {
        value
            .map(|time| {
                dates::unix_time(&time).ok_or_else(|| {
                    ApiError::bad(format!(
                        "{name} must be a time with a zone, such as 2026-12-31T09:00:00+01:00"
                    ))
                })
            })
            .transpose()
    };
    let publish_at = time("publish_at", submission.publish_at)?;
    let unpublish_at = time("unpublish_at", submission.unpublish_at)?;
    let page = PageArgument {
        page: submission.page,
    };
    let id = find_page(state, caller, page).await?;
    let body = input(json!({
        "revision": submission.revision,
        "publish_at": publish_at,
        "unpublish_at": unpublish_at,
        "message": submission.message,
    }))?;
    let review = workflow::submit(cms, member, Path(id.into()), Json(body))
        .await?
        .0;
    Ok(review_summary(&review))
}

fn page_summary(page: &Page) -> Value {
    json!({"id": page.id, "slug": page.slug, "audience": page.audience, "revision": page.revision})
}

fn review_summary(review: &workflow::Review) -> Value {
    json!({
        "page_id": review.id,
        "revision": review.content.page.revision,
        "status": review.status,
        "submitted_by": review.submitted_by,
        "message": review.message,
        "feedback": review.feedback,
        "reviewed_by": review.reviewed_by,
        "publish_at": review.publish_at,
        "unpublish_at": review.unpublish_at,
    })
}
