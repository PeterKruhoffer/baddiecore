//! Page history: every publication, with its snapshot, and every review event.
//! Rows are only ever added, inside the same locked transaction as the change
//! they record. A page in the trash keeps its history until it is deleted permanently.
use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Content, Json, Page, PageId, Result, SitePath,
    audience::{Asked, Reader},
    auth,
    db::{Locked, db_error, json, parse, require_page},
    headless::{PreviewLink, PreviewVersion},
    items, pages, path_id, schedule,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Published,
    Submitted,
    Approved,
    ChangesRequested,
    /// The page went offline, by hand or at its expiry.
    Unpublished,
    /// Someone set, moved or removed the live page's expiry.
    ExpiryChanged,
    /// It went to the trash, and offline if it was live.
    Deleted,
    /// It came back from the trash as an unpublished draft.
    Restored,
}

/// How a publication went live, or how a page went offline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    Publish,
    Schedule,
    Review,
    /// The live version got another address, and nothing else changed.
    Move,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Increases with every entry; newer entries have larger IDs.
    #[serde(default)]
    pub id: i64,
    pub page_id: PageId,
    pub event: Event,
    /// The page revision published, submitted, decided on or live at the time.
    pub revision: i64,
    pub title: String,
    pub slug: SitePath,
    pub by: String,
    /// Unix seconds.
    pub at: i64,
    /// Set on publications, and to `Schedule` when a page unpublished at its expiry.
    pub via: Option<Via>,
    /// What the submitter told the reviewer. Set on submissions.
    #[serde(default)]
    pub message: String,
    pub feedback: String,
    /// The requested publication time of a submission, or the scheduled time of an approval.
    pub publish_at: Option<i64>,
    /// The expiry requested, approved, published with or changed to. None on an
    /// `ExpiryChanged` entry means it was removed.
    #[serde(default)]
    pub unpublish_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub entry: Entry,
    pub content: Content,
}

impl Entry {
    pub(crate) fn new(content: &Content, event: Event, by: &str) -> Self {
        Self::of(&content.page, event, by)
    }

    pub(crate) fn of(page: &Page, event: Event, by: &str) -> Self {
        Self {
            id: 0,
            page_id: page.id.clone(),
            event,
            revision: page.revision,
            title: page.title.clone(),
            slug: page.slug.clone(),
            by: by.into(),
            at: schedule::now(),
            via: None,
            message: String::new(),
            feedback: String::new(),
            publish_at: None,
            unpublish_at: None,
        }
    }
}

/// Appends an entry. A publication stores its snapshot so it can be viewed and restored.
pub(crate) fn record(db: &mut Locked<'_>, entry: &Entry, snapshot: Option<&Content>) -> Result<()> {
    db.exec_drop(
        "INSERT INTO page_history(page_id,data,content) VALUES(?,?,?)",
        (
            &entry.page_id,
            json(entry)?,
            snapshot.map(json).transpose()?,
        ),
    )
    .map_err(db_error)
}

/// The page's history, newest first, without snapshots. Entries recorded at
/// paths outside the member's grants are left out.
pub(super) async fn list(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<Entry>>> {
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let rows: Vec<(i64, String)> = db
                .exec(
                    "SELECT id,data FROM page_history WHERE page_id=? ORDER BY id DESC",
                    (&page.id,),
                )
                .map_err(db_error)?;
            let mut entries = Vec::with_capacity(rows.len());
            for (id, data) in rows {
                let mut entry: Entry = parse(&data)?;
                entry.id = id;
                if access.allows(&entry.slug) {
                    entries.push(entry);
                }
            }
            Ok(Json(entries))
        })
        .await
}

/// One publication of `page`, with its snapshot as it was stored.
pub(crate) fn find(db: &mut impl Queryable, page: &PageId, id: i64) -> Result<Version> {
    let row: Option<(String, Option<String>)> = db
        .exec_first(
            "SELECT data,content FROM page_history WHERE id=? AND page_id=?",
            (id, page),
        )
        .map_err(db_error)?;
    let (data, content) = row.ok_or_else(ApiError::not_found)?;
    let content = content.ok_or_else(ApiError::not_found)?;
    let mut entry: Entry = parse(&data)?;
    entry.id = id;
    Ok(Version {
        entry,
        content: parse(&content)?,
    })
}

/// One publication with its snapshot. Requires access to both the current and the published path.
pub(super) async fn version(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath((id, entry_id)): AxumPath<(String, String)>,
) -> Result<Json<Version>> {
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let mut version = find(db, &page.id, path_id(&entry_id)?)?;
            access.page(&version.entry.slug)?;
            // Like public reads, items and page links resolve to today's publications.
            pages::resolve(
                db,
                &items::View::Live,
                &Reader::editor(),
                &mut version.content,
            )?;
            Ok(Json(version))
        })
        .await
}

/// Issues a preview token for one publication, with the same access as `version`.
pub(super) async fn preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath((id, entry_id)): AxumPath<(String, String)>,
    Query(visitor): Query<Asked>,
) -> Result<Json<PreviewLink>> {
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let entry = find(db, &page.id, path_id(&entry_id)?)?.entry;
            access.page(&entry.slug)?;
            let version = PreviewVersion::Publication(entry.id);
            keys.preview_link(&page.id, &entry.slug, version, visitor)
                .map(Json)
        })
        .await
}

/// The newest entry of each history, so that an open admin can tell cheaply whether
/// anyone submitted, decided on or published anything.
#[derive(Debug, Serialize)]
pub(super) struct Activity {
    page_history: Option<i64>,
    item_history: Option<i64>,
}

pub(super) async fn activity(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<Activity>> {
    state
        .read_as(editor, |db, _| {
            let newest: Option<(Option<i64>, Option<i64>)> = db
                .query_first(
                    "SELECT (SELECT MAX(id) FROM page_history),(SELECT MAX(id) FROM item_history)",
                )
                .map_err(db_error)?;
            let (page_history, item_history) = newest.unwrap_or_default();
            Ok(Json(Activity {
                page_history,
                item_history,
            }))
        })
        .await
}
