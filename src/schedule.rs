//! Scheduled publication and expiry. Scheduling stores a validated snapshot,
//! exactly as publishing would build it, and releases that snapshot at `publish_at`.
//! Later draft or schema edits therefore never go live unreviewed. A live version
//! may have an expiry, `unpublish_at`, when the page unpublishes by itself.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Extension,
    extract::{Path as AxumPath, State},
    http::StatusCode,
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Content, Json, PageId, Result,
    audience::{self, LIVE_TABLES},
    auth,
    db::Locked,
    db::{db_error, json, require_page},
    history::{self, Event, Via},
    pages::{Release, check_published_paths, live_content, publish, take_offline},
    path_id, uses,
    webhooks::Webhooks,
    workflow,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Schedule {
    pub page_id: PageId,
    /// The page revision that goes live.
    pub revision: i64,
    /// Unix time in seconds.
    pub publish_at: i64,
    /// The expiry it goes live with. None keeps the expiry the page has then.
    #[serde(default)]
    pub unpublish_at: Option<i64>,
    pub scheduled_by: String,
    /// Why publication failed at `publish_at`. A failed schedule waits until it
    /// is replaced or cancelled.
    pub error: Option<String>,
}

/// When a live page unpublishes by itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Expiry {
    pub page_id: PageId,
    /// Unix time in seconds.
    pub unpublish_at: i64,
    pub set_by: String,
}

/// Unix time in seconds. Panics before 1970, because with 0 no session or key would expire.
pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is before 1970")
        .as_secs() as i64
}

const TEN_YEARS: i64 = 10 * 366 * 24 * 60 * 60;

pub(crate) fn validate_time(name: &str, at: i64) -> Result<()> {
    let now = now();
    if at <= now || at > now + TEN_YEARS {
        return Err(ApiError::bad(format!(
            "{name} must be in the future and within ten years"
        )));
    }
    Ok(())
}

/// Checks the expiry of a version that goes live at `publish_at`, or at once.
pub(crate) fn validate_expiry(unpublish_at: Option<i64>, publish_at: Option<i64>) -> Result<()> {
    let Some(unpublish_at) = unpublish_at else {
        return Ok(());
    };
    validate_time("expiry", unpublish_at)?;
    if publish_at.is_some_and(|publish_at| unpublish_at <= publish_at) {
        return Err(ApiError::bad("expiry must be after the publish time"));
    }
    Ok(())
}

/// Replaces the page's pending schedule. Callers build and validate the snapshot
/// within this same locked transaction.
pub(crate) fn store(
    db: &mut Locked<'_>,
    snapshot: &Content,
    publish_at: i64,
    unpublish_at: Option<i64>,
    scheduled_by: &str,
) -> Result<Schedule> {
    check_published_paths(db, &snapshot.page)?;
    let schedule = Schedule {
        page_id: snapshot.page.id.clone(),
        revision: snapshot.page.revision,
        publish_at,
        unpublish_at,
        scheduled_by: scheduled_by.into(),
        error: None,
    };
    db.exec_drop(
        "REPLACE INTO scheduled_publications(page_id,publish_at,unpublish_at,revision,scheduled_by,error,data) VALUES(?,?,?,?,?,NULL,?)",
        (
            &schedule.page_id,
            schedule.publish_at,
            schedule.unpublish_at,
            schedule.revision,
            &schedule.scheduled_by,
            json(snapshot)?,
        ),
    )
    .map_err(db_error)?;
    uses::replace_content(db, uses::State::Schedule, snapshot)?;
    Ok(schedule)
}

/// The version waiting to go live, if the page has a schedule.
pub(crate) fn content(db: &mut impl Queryable, id: &PageId) -> Result<Option<Content>> {
    let raw: Option<String> = db
        .exec_first(
            "SELECT data FROM scheduled_publications WHERE page_id=?",
            (id,),
        )
        .map_err(db_error)?;
    raw.map(|raw| audience::of_stored(db, &raw)).transpose()
}

/// Gives the waiting version another address. Its time, expiry and any error stay.
pub(crate) fn replace_address(db: &mut Locked<'_>, content: &Content) -> Result<()> {
    db.exec_drop(
        "UPDATE scheduled_publications SET data=?,revision=? WHERE page_id=?",
        (json(content)?, content.page.revision, &content.page.id),
    )
    .map_err(db_error)
}

fn stored_page_id(raw: &str) -> Result<PageId> {
    PageId::parse(raw).ok_or_else(|| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "stored data is invalid".into(),
        )
    })
}

pub(crate) fn load(db: &mut impl Queryable) -> Result<Vec<Schedule>> {
    type Row = (String, i64, i64, Option<i64>, String, Option<String>);
    let rows: Vec<Row> = db
        .query("SELECT page_id,revision,publish_at,unpublish_at,scheduled_by,error FROM scheduled_publications ORDER BY publish_at")
        .map_err(db_error)?;
    rows.into_iter()
        .map(
            |(page_id, revision, publish_at, unpublish_at, scheduled_by, error)| {
                Ok(Schedule {
                    page_id: stored_page_id(&page_id)?,
                    revision,
                    publish_at,
                    unpublish_at,
                    scheduled_by,
                    error,
                })
            },
        )
        .collect()
}

/// The expiry of every live page that has one, soonest first.
pub(crate) fn expiries(db: &mut impl Queryable) -> Result<Vec<Expiry>> {
    let rows: Vec<(String, i64, String)> = db
        .query("SELECT page_id,unpublish_at,expiry_set_by FROM snapshots WHERE unpublish_at IS NOT NULL \
             UNION ALL SELECT page_id,unpublish_at,expiry_set_by FROM member_snapshots WHERE unpublish_at IS NOT NULL ORDER BY unpublish_at")
        .map_err(db_error)?;
    rows.into_iter()
        .map(|(page_id, unpublish_at, set_by)| {
            Ok(Expiry {
                page_id: stored_page_id(&page_id)?,
                unpublish_at,
                set_by,
            })
        })
        .collect()
}

/// The live page's expiry. None when it has none or is not live.
pub(crate) fn expiry(db: &mut impl Queryable, page_id: &PageId) -> Result<Option<Expiry>> {
    let row: Option<(i64, String)> = db
        .exec_first(
            "SELECT unpublish_at,expiry_set_by FROM snapshots WHERE page_id=? AND unpublish_at IS NOT NULL \
             UNION ALL SELECT unpublish_at,expiry_set_by FROM member_snapshots WHERE page_id=? AND unpublish_at IS NOT NULL",
            (page_id, page_id),
        )
        .map_err(db_error)?;
    Ok(row.map(|(unpublish_at, set_by)| Expiry {
        page_id: page_id.clone(),
        unpublish_at,
        set_by,
    }))
}

/// Writes the live page's expiry and records the change in its history.
fn change_expiry(
    db: &mut Locked<'_>,
    live: &Content,
    unpublish_at: Option<i64>,
    by: &str,
) -> Result<()> {
    for table in LIVE_TABLES {
        db.exec_drop(
            format!("UPDATE {table} SET unpublish_at=?,expiry_set_by=? WHERE page_id=?"),
            (unpublish_at, unpublish_at.map(|_| by), &live.page.id),
        )
        .map_err(db_error)?;
    }
    let mut entry = history::Entry::new(live, Event::ExpiryChanged, by);
    entry.unpublish_at = unpublish_at;
    history::record(db, &entry, None)
}

/// Keeping a page online longer than decided is up to those who approve content.
fn may_extend(access: &workflow::Access) -> Result<()> {
    access.reviewer().map_err(|ApiError(status, _)| {
        ApiError(
            status,
            "only administrators and reviewers can postpone or remove an expiry".into(),
        )
    })
}

#[derive(Deserialize)]
pub(super) struct NewExpiry {
    unpublish_at: i64,
}

/// Anyone who may unpublish the page now may also set when it unpublishes, or
/// bring that forward.
pub(super) async fn set_expiry(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<NewExpiry>,
) -> Result<Json<Expiry>> {
    state
        .run_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let live = live_content(db, &page.id)?.ok_or_else(|| {
                ApiError::conflict("the page is not live; set its expiry when you publish it")
            })?;
            access.page(&live.page.slug)?;
            validate_expiry(Some(input.unpublish_at), None)?;
            if expiry(db, &page.id)?.is_some_and(|old| input.unpublish_at > old.unpublish_at) {
                may_extend(&access)?;
            }
            change_expiry(db, &live, Some(input.unpublish_at), &access.id)?;
            Ok(Json(Expiry {
                page_id: page.id,
                unpublish_at: input.unpublish_at,
                set_by: access.id,
            }))
        })
        .await
}

pub(super) async fn remove_expiry(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            may_extend(&access)?;
            let id: PageId = path_id(&id)?;
            expiry(db, &id)?.ok_or_else(ApiError::not_found)?;
            let live = live_content(db, &id)?.ok_or_else(ApiError::not_found)?;
            change_expiry(db, &live, None, &access.id)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[derive(Deserialize)]
pub(super) struct NewSchedule {
    revision: i64,
    publish_at: i64,
    #[serde(default)]
    unpublish_at: Option<i64>,
}

pub(super) async fn schedule_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<NewSchedule>,
) -> Result<Json<Schedule>> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let page = require_page(db, &path_id(&id)?)?;
            if page.revision != input.revision {
                return Err(ApiError::stale_revision());
            }
            validate_time("publish time", input.publish_at)?;
            validate_expiry(input.unpublish_at, Some(input.publish_at))?;
            let snapshot = workflow::current_content(db, page)?;
            Ok(Json(store(
                db,
                &snapshot,
                input.publish_at,
                input.unpublish_at,
                &access.id,
            )?))
        })
        .await
}

pub(super) async fn cancel(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            access.reviewer()?;
            let id: PageId = path_id(&id)?;
            db.exec_drop("DELETE FROM scheduled_publications WHERE page_id=?", (&id,))
                .map_err(db_error)?;
            if db.affected_rows() == 0 {
                return Err(ApiError::not_found());
            }
            uses::clear(db, uses::Source::Page(&id), uses::State::Schedule)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

/// Publishes the page's scheduled snapshot if it is still due and has not failed.
fn publish_if_due(db: &mut Locked<'_>, hooks: &Webhooks, page_id: &str, now: i64) -> Result<bool> {
    let row: Option<(String, i64, Option<i64>, String)> = db
        .exec_first(
            "SELECT scheduled_by,publish_at,unpublish_at,data FROM scheduled_publications WHERE page_id=? AND publish_at<=? AND error IS NULL",
            (page_id, now),
        )
        .map_err(db_error)?;
    match row {
        Some((by, at, unpublish_at, data)) => {
            let release = Release {
                by: &by,
                via: Via::Schedule,
                at,
                unpublish_at,
            };
            let snapshot = audience::of_stored(db, &data)?;
            publish(db, hooks, snapshot, release).map(|_| true)
        }
        None => Ok(false),
    }
}

/// Unpublishes the page if its expiry is still due, as the member who set it.
fn unpublish_if_due(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    page_id: &str,
    now: i64,
) -> Result<bool> {
    let id = stored_page_id(page_id)?;
    let Some(due) = expiry(db, &id)?.filter(|expiry| expiry.unpublish_at <= now) else {
        return Ok(false);
    };
    let live = live_content(db, &id)?.ok_or_else(ApiError::not_found)?;
    take_offline(db, hooks, &live, &due.set_by, Some(Via::Schedule)).map(|_| true)
}

impl AppState {
    /// Publishes every scheduled page whose time has come, then unpublishes every
    /// page whose expiry has passed, and returns how many it changed. A schedule that cannot publish, for example because another
    /// page now owns its path, records the error and stops retrying. Database
    /// failures return an error and leave the schedule for the next run.
    pub async fn publish_due(&self) -> std::result::Result<usize, String> {
        let now = now();
        // In this order, a version due before the old one expired replaces it with no
        // gap. A publication that keeps failing must not keep expired pages online.
        let published = self.publish_scheduled(now).await;
        let unpublished = self.unpublish_expired(now).await;
        Ok(published? + unpublished?)
    }

    async fn unpublish_expired(&self, now: i64) -> std::result::Result<usize, String> {
        let due: Vec<String> = self
            .db
            .unlocked(move |db| {
                db.exec_map(
                    "SELECT page_id,unpublish_at FROM snapshots WHERE unpublish_at<=? \
                     UNION ALL SELECT page_id,unpublish_at FROM member_snapshots WHERE unpublish_at<=? ORDER BY unpublish_at",
                    (now, now),
                    |(page_id, _): (String, i64)| page_id,
                )
                .map_err(db_error)
            })
            .await
            .map_err(|e| e.1)?;
        let mut unpublished = 0;
        let mut failed = None;
        for id in due {
            let page_id = id.clone();
            let hooks = self.webhooks.clone();
            match self
                .db
                .run(move |db| unpublish_if_due(db, &hooks, &page_id, now))
                .await
            {
                Ok(done) => {
                    unpublished += usize::from(done);
                    self.webhooks.wake();
                }
                // The other pages may still succeed, so go on.
                Err(error) => failed = Some(format!("page {id}: {}", error.1)),
            }
        }
        failed.map_or(Ok(unpublished), Err)
    }

    async fn publish_scheduled(&self, now: i64) -> std::result::Result<usize, String> {
        let due: Vec<String> = self
            .db
            .unlocked(move |db| {
                db.exec(
                    "SELECT page_id FROM scheduled_publications WHERE publish_at<=? AND error IS NULL ORDER BY publish_at",
                    (now,),
                )
                .map_err(db_error)
            })
            .await
            .map_err(|e| e.1)?;
        let mut published = 0;
        let mut failed = None;
        for id in due {
            let page_id = id.clone();
            let hooks = self.webhooks.clone();
            match self
                .db
                .run(move |db| publish_if_due(db, &hooks, &page_id, now))
                .await
            {
                Ok(done) => {
                    published += usize::from(done);
                    self.webhooks.wake();
                }
                Err(ApiError(status, message)) if status.is_client_error() => {
                    self.db.run(move |db| {
                        db.exec_drop(
                            "UPDATE scheduled_publications SET error=? WHERE page_id=? AND publish_at<=? AND error IS NULL",
                            (message, id, now),
                        )
                        .map_err(db_error)
                    })
                    .await
                    .map_err(|e| e.1)?;
                }
                // The other pages may still succeed, so go on.
                Err(error) => failed = Some(format!("page {id}: {}", error.1)),
            }
        }
        failed.map_or(Ok(published), Err)
    }

    /// Calls `publish_due` every 15 seconds. Servers spawn this once alongside
    /// the router; several instances may run it against one database.
    pub async fn publish_scheduled_pages(self) {
        loop {
            if let Err(error) = self.publish_due().await {
                eprintln!("scheduled publishing failed: {error}");
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    }
}
