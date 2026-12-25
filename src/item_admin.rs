//! Admin handlers for shared items: drafts, review, publication and history.
//! They follow the page flow. Items have no path, so every member can edit and
//! submit any draft; only administrators and reviewers change what is live.
use std::collections::BTreeSet;

use axum::{
    Extension,
    extract::{Path as AxumPath, State},
    http::StatusCode,
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    ApiError, AppState, Audience, Fields, Item, ItemId, ItemTypeId, Json, PageId, PageLink, Result,
    SitePath,
    audience::Reader,
    auth,
    db::{Locked, db_error, json, load_one, parse, require_page},
    headless::{PreviewLink, PreviewVersion},
    history::{Event, Via},
    items::{self, ItemContent, require_item},
    pages::{self, live_content},
    path_id,
    schedule::now,
    trash,
    uses::{self, Source},
    webhooks::{self, News, Webhooks},
    workflow::ReviewStatus,
};

/// The latest review of an item. Its history keeps every decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemReview {
    pub id: ItemId,
    pub submission_id: String,
    pub content: ItemContent,
    pub submitted_by: String,
    /// What the submitter tells the reviewer.
    #[serde(default)]
    pub message: String,
    pub status: ReviewStatus,
    pub feedback: String,
    pub reviewed_by: Option<String>,
}

/// One publication or review event in an item's history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemEntry {
    /// Increases with every entry.
    #[serde(default)]
    pub id: i64,
    pub item_id: ItemId,
    pub event: Event,
    pub revision: i64,
    pub name: String,
    pub by: String,
    /// Unix seconds.
    pub at: i64,
    /// Set on publications only.
    pub via: Option<Via>,
    /// What the submitter told the reviewer. Set on submissions.
    #[serde(default)]
    pub message: String,
    pub feedback: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemVersion {
    pub entry: ItemEntry,
    pub content: ItemContent,
}

/// The live pages that show an item, directly or through other items.
#[derive(Serialize)]
pub(crate) struct LiveUses {
    pages: Vec<PageLink>,
    /// How many more are outside the member's grants.
    hidden: usize,
    planned: PlannedUses,
}

/// The pages that are not live with the item yet, but name it in their draft or schedule.
#[derive(Serialize)]
struct PlannedUses {
    pages: Vec<PlannedPage>,
    /// How many more are outside the member's grants.
    hidden: usize,
}

#[derive(Serialize)]
struct PlannedPage {
    #[serde(flatten)]
    page: PageLink,
    publish_at: Option<i64>,
}

/// Tells people about a submission, or a decision with its feedback.
fn tell(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    origin: Option<&str>,
    review: &ItemReview,
    event: &Event,
    by: &str,
    text: &str,
) -> Result<()> {
    hooks.tell(
        db,
        webhooks::Event::item("", &review.id, vec![]),
        News {
            event,
            title: &review.content.item.name,
            revision: review.content.item.revision,
            by,
            submitted_by: &review.submitted_by,
            message: text,
            publish_at: None,
            origin,
        },
    )
}

/// Appends an entry. `text` is the message of a submission or the feedback of a decision.
fn record(
    db: &mut Locked<'_>,
    content: &ItemContent,
    event: Event,
    by: &str,
    via: Option<Via>,
    text: &str,
) -> Result<()> {
    let snapshot = matches!(event, Event::Published)
        .then(|| json(content))
        .transpose()?;
    write_entry(db, &content.item, snapshot, event, by, via, text)
}

/// Records an event that has no version of its own.
pub(crate) fn record_event(db: &mut Locked<'_>, item: &Item, event: Event, by: &str) -> Result<()> {
    write_entry(db, item, None, event, by, None, "")
}

fn write_entry(
    db: &mut Locked<'_>,
    item: &Item,
    snapshot: Option<String>,
    event: Event,
    by: &str,
    via: Option<Via>,
    text: &str,
) -> Result<()> {
    let (message, feedback) = match event {
        Event::Submitted => (text, ""),
        _ => ("", text),
    };
    let entry = ItemEntry {
        id: 0,
        item_id: item.id.clone(),
        event,
        revision: item.revision,
        name: item.name.clone(),
        by: by.into(),
        at: now(),
        via,
        message: message.into(),
        feedback: feedback.into(),
    };
    db.exec_drop(
        "INSERT INTO item_history(item_id,data,content) VALUES(?,?,?)",
        (&entry.item_id, json(&entry)?, snapshot),
    )
    .map_err(db_error)
}

/// Callers build and validate `content` within this same locked transaction.
fn publish(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    mut content: ItemContent,
    by: &str,
    via: Via,
) -> Result<Item> {
    let draft = items::put_live(db, &mut content)?;
    let pages = uses::live_pages(db, &draft.id)?;
    let mut event =
        webhooks::Event::item("item.published", &draft.id, webhooks::paths_of(db, &pages)?);
    event.revision = Some(content.item.revision);
    hooks.enqueue(db, event)?;
    record(db, &content, Event::Published, by, Some(via), "")?;
    Ok(draft)
}

fn at_revision(db: &mut Locked<'_>, id: &str, revision: i64) -> Result<Item> {
    let item = require_item(db, &path_id(id)?)?;
    if item.revision != revision {
        return Err(ApiError::conflict("stale revision"));
    }
    Ok(item)
}

#[derive(Deserialize)]
pub(crate) struct NewItem {
    type_id: ItemTypeId,
    name: String,
    #[serde(default)]
    fields: Fields,
}

pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<NewItem>,
) -> Result<(StatusCode, Json<Item>)> {
    state
        .run_as(editor, move |db, _| {
            let item = Item {
                id: ItemId::from_name(&input.name),
                type_id: input.type_id,
                name: input.name,
                fields: input.fields,
                revision: 1,
                published_revision: None,
            };
            items::save_items(db, std::slice::from_ref(&item), &[])?;
            Ok((StatusCode::CREATED, Json(item)))
        })
        .await
}

pub(crate) async fn update(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(mut item): Json<Item>,
) -> Result<Json<Item>> {
    state
        .run_as(editor, move |db, _| {
            if item.id != id.as_str() {
                return Err(ApiError::bad("item id does not match path"));
            }
            let old = at_revision(db, &id, item.revision)?;
            item.published_revision = old.published_revision;
            if item == old {
                // As for a page: a new revision would cancel a waiting review.
                return Ok(Json(old));
            }
            item.revision += 1;
            items::save_items(db, std::slice::from_ref(&item), &[])?;
            Ok(Json(item))
        })
        .await
}

pub(crate) async fn delete(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let id: ItemId = path_id(&id)?;
            let item = items::delete(db, &id)?;
            let kind = trash::Kind::Item;
            trash::keep(db, kind, id.as_str(), &item, Audience::Public, &access.id)?;
            record_event(db, &item, Event::Deleted, &access.id)?;
            if item.published_revision.is_some() {
                // No page uses it, but the app may fetch it by ID.
                hooks.enqueue(db, webhooks::Event::item("item.unpublished", &id, vec![]))?;
            }
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct Revision {
    revision: i64,
}

pub(crate) async fn publish_item(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Revision>,
) -> Result<Json<Item>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let item = at_revision(db, &id, input.revision)?;
            let content = items::current_content(db, item)?;
            publish(db, &hooks, content, &access.id, Via::Publish).map(Json)
        })
        .await
}

pub(crate) async fn unpublish(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Item>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            access.reviewer()?;
            let item = require_item(db, &path_id(&id)?)?;
            let Some(live_revision) = item.published_revision else {
                return Ok(Json(item));
            };
            let pages = uses::live_pages(db, &item.id)?;
            let paths = webhooks::paths_of(db, &pages)?;
            let draft = items::take_down(db, &item.id)?;
            hooks.enqueue(
                db,
                webhooks::Event::item("item.unpublished", &item.id, paths),
            )?;
            let live = Item {
                revision: live_revision,
                ..item
            };
            record_event(db, &live, Event::Unpublished, &access.id)?;
            Ok(Json(draft))
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct Submission {
    revision: i64,
    #[serde(default)]
    message: String,
}

pub(crate) async fn submit(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Submission>,
) -> Result<Json<ItemReview>> {
    let hooks = state.webhooks.clone();
    let origin = state.origin.configured();
    state
        .run_as(editor, move |db, access| {
            let item = at_revision(db, &id, input.revision)?;
            let review = ItemReview {
                id: item.id.clone(),
                submission_id: Uuid::new_v4().to_string(),
                content: items::current_content(db, item)?,
                submitted_by: access.id,
                message: input.message.trim().into(),
                status: ReviewStatus::Submitted,
                feedback: String::new(),
                reviewed_by: None,
            };
            db.exec_drop(
                "INSERT INTO item_reviews(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
                (&review.id, json(&review)?),
            )
            .map_err(db_error)?;
            let mut found = BTreeSet::new();
            uses::collect(
                &review.content.item_type.fields,
                &review.content.item.fields,
                &mut found,
            );
            uses::replace(db, Source::Item(&review.id), uses::State::Review, &found)?;
            let (event, by) = (Event::Submitted, &review.submitted_by);
            tell(db, &hooks, origin.as_deref(), &review, &event, by, &review.message)?;
            record(db, &review.content, event, by, None, &review.message)?;
            Ok(Json(review))
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct SubmissionPreview {
    submission_id: String,
    page_id: PageId,
}

/// Issues a preview token for a live page that shows the submitted version of the item.
pub(crate) async fn preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<SubmissionPreview>,
) -> Result<Json<PreviewLink>> {
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let review: ItemReview = load_one(db, "item_reviews", &id)?;
            if review.submission_id != input.submission_id {
                return Err(ApiError::conflict("another submission replaced this one"));
            }
            access.page(&require_page(db, &input.page_id)?.slug)?;
            let page = live_content(db, &input.page_id)?
                .ok_or_else(ApiError::not_found)?
                .page;
            access.page(&page.slug)?;
            let version = PreviewVersion::ItemSubmission {
                item: review.id,
                submission: review.submission_id,
            };
            keys.preview_link(&page.id, &page.slug, version).map(Json)
        })
        .await
}

/// The version that readers see.
pub(crate) async fn read_live(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<ItemContent>> {
    state
        .read_as(editor, move |db, _| {
            let row: Option<String> = db
                .exec_first("SELECT data FROM item_snapshots WHERE item_id=?", (id,))
                .map_err(db_error)?;
            parse(&row.ok_or_else(ApiError::not_found)?).map(Json)
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct Decision {
    revision: i64,
    submission_id: String,
    feedback: String,
    approve: bool,
}

pub(crate) async fn decide(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Decision>,
) -> Result<Json<ItemReview>> {
    let hooks = state.webhooks.clone();
    let origin = state.origin.configured();
    state
        .run_as(editor, move |db, access| {
            access.reviewer()?;
            let mut review: ItemReview = load_one(db, "item_reviews", &id)?;
            if review.status != ReviewStatus::Submitted
                || review.content.item.revision != input.revision
                || review.submission_id != input.submission_id
            {
                return Err(ApiError::conflict(
                    "submission is no longer pending at this revision",
                ));
            }
            let item = require_item(db, &review.id)?;
            let current = items::current_content(db, item)?;
            // The same item and type reference the same media; only alt text can differ.
            if current.item != review.content.item || current.item_type != review.content.item_type
            {
                return Err(ApiError::conflict(
                    "draft or item type changed; submit again before reviewing",
                ));
            }
            if !input.approve && input.feedback.trim().is_empty() {
                return Err(ApiError::bad(
                    "feedback is required when requesting changes",
                ));
            }
            let (event, status) = if input.approve {
                (Event::Approved, ReviewStatus::Approved)
            } else {
                (Event::ChangesRequested, ReviewStatus::ChangesRequested)
            };
            let (by, feedback) = (&access.id, &input.feedback);
            tell(db, &hooks, origin.as_deref(), &review, &event, by, feedback)?;
            record(db, &review.content, event, by, None, feedback)?;
            if input.approve {
                publish(db, &hooks, current, &access.id, Via::Review)?;
            }
            review.status = status;
            review.feedback = input.feedback;
            review.reviewed_by = Some(access.id);
            db.exec_drop(
                "UPDATE item_reviews SET data=? WHERE id=?",
                (json(&review)?, &review.id),
            )
            .map_err(db_error)?;
            uses::clear(db, Source::Item(&review.id), uses::State::Review)?;
            Ok(Json(review))
        })
        .await
}

pub(crate) async fn live_uses(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<LiveUses>> {
    state
        .read_as(editor, move |db, access| {
            let item = require_item(db, &path_id(&id)?)?;
            let ids = uses::live_pages(db, &item.id)?;
            let mut pages = pages::published_links(db, &Reader::editor(), &ids)?;
            pages.retain(|page| access.allows(&page.slug));
            pages.sort_by(|a: &PageLink, b| SitePath::cmp(&a.slug, &b.slug));
            let mut waiting = uses::planned_pages(db, &item.id)?;
            waiting.retain(|(page, _)| !ids.contains(page.id.as_str()));
            let all = waiting.len();
            waiting.retain(|(page, _)| access.allows(&page.slug));
            // The next to go live comes first, and pages without a time last.
            waiting.sort_by(|(a, a_at), (b, b_at)| {
                (a_at.is_none(), a_at)
                    .cmp(&(b_at.is_none(), b_at))
                    .then_with(|| SitePath::cmp(&a.slug, &b.slug))
            });
            Ok(Json(LiveUses {
                hidden: ids.len() - pages.len(),
                pages,
                planned: PlannedUses {
                    hidden: all - waiting.len(),
                    pages: waiting
                        .into_iter()
                        .map(|(page, publish_at)| PlannedPage { page, publish_at })
                        .collect(),
                },
            }))
        })
        .await
}

/// The item's history, newest first, without versions.
pub(crate) async fn history(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<ItemEntry>>> {
    state
        .read_as(editor, move |db, _| {
            let item = require_item(db, &path_id(&id)?)?;
            let rows: Vec<(i64, String)> = db
                .exec(
                    "SELECT id,data FROM item_history WHERE item_id=? ORDER BY id DESC",
                    (&item.id,),
                )
                .map_err(db_error)?;
            rows.into_iter()
                .map(|(id, data)| {
                    let mut entry: ItemEntry = parse(&data)?;
                    entry.id = id;
                    Ok(entry)
                })
                .collect::<Result<_>>()
                .map(Json)
        })
        .await
}

pub(crate) async fn version(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath((id, entry_id)): AxumPath<(String, String)>,
) -> Result<Json<ItemVersion>> {
    state
        .read_as(editor, move |db, _| {
            let entry_id: i64 = path_id(&entry_id)?;
            let row: Option<(String, Option<String>)> = db
                .exec_first(
                    "SELECT data,content FROM item_history WHERE id=? AND item_id=?",
                    (entry_id, id),
                )
                .map_err(db_error)?;
            let (data, content) = row.ok_or_else(ApiError::not_found)?;
            let mut entry: ItemEntry = parse(&data)?;
            entry.id = entry_id;
            let content = parse(&content.ok_or_else(ApiError::not_found)?)?;
            Ok(Json(ItemVersion { entry, content }))
        })
        .await
}
