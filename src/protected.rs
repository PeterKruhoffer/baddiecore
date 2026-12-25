//! PDFs for members. The store keeps their bytes under a key that no public address reaches,
//! so `/media/{id}` stays free of database queries. The app that signs members in gets such a
//! file with its content key and the visitor it names, as it does a page.
use std::{collections::BTreeSet, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use mysql::{Pool, prelude::Queryable};
use object_store::{ObjectStoreExt, path::Path as Key};

use crate::{
    ApiError, AppState, Audience, Json, Result,
    audience::Asked,
    cache,
    db::{Locked, db_error},
    media::{self, Media, MediaId, PDF, Store, answered, public_key, store_error},
    member_groups,
    pages::stored_audience,
};

/// Where the bytes of a file for members are.
pub(crate) fn key(id: &MediaId) -> Key {
    Key::from(format!("members/{}", id.as_str()))
}

pub(crate) fn key_for(id: &MediaId, audience: &Audience) -> Key {
    if audience.is_public() {
        public_key(id)
    } else {
        key(id)
    }
}

pub(crate) fn only_pdfs() -> ApiError {
    ApiError::bad("only a PDF can be for members; everyone can load an image")
}

pub(crate) fn check_groups(db: &mut impl Queryable, audience: &Audience) -> Result<()> {
    let Audience::Groups(chosen) = audience else {
        return Ok(());
    };
    if chosen.is_empty() {
        return Err(ApiError::bad("choose at least one member group"));
    }
    let known = member_groups::load(db)?.groups;
    match chosen.iter().find(|id| known.iter().all(|g| g.id != **id)) {
        None => Ok(()),
        Some(id) => Err(ApiError::bad(format!(
            "there is no member group {}; an administrator adds it under Organization",
            String::from(id.clone())
        ))),
    }
}

/// Every writer waits while a file changes places, so a store that hangs must not keep them.
const CHANGE_LIMIT: Duration = Duration::from_secs(10);

/// Puts the bytes of `media` where `audience` needs them, in the transaction that saves it. The
/// lock keeps two changes of one file from deleting each other's copy. Callers are on a
/// blocking thread.
pub(crate) fn change(
    db: &mut Locked<'_>,
    store: &Store,
    media: &Media,
    audience: &Audience,
) -> Result<()> {
    if media.content_type != PDF {
        return Err(only_pdfs());
    }
    check_groups(db, audience)?;
    cache::clear(db)?;
    settle_now(store, &media.id, audience)
}

fn settle_now(store: &Store, id: &MediaId, audience: &Audience) -> Result<()> {
    tokio::runtime::Handle::current()
        .block_on(async { tokio::time::timeout(CHANGE_LIMIT, settle(store, id, audience)).await })
        .unwrap_or_else(|_late| {
            Err(ApiError(
                StatusCode::GATEWAY_TIMEOUT,
                "media storage did not answer in time; try again".into(),
            ))
        })
}

/// After a change that was not saved, puts the bytes back where the row says, so that no
/// public copy stays of a file that is still for members.
pub(crate) async fn undo(state: &AppState, id: MediaId) {
    let store = state.media.clone();
    let undone = state
        .db
        .run(move |db| match media::find(db, &id)? {
            Some(media) if media.content_type == PDF => {
                settle_now(&store, &media.id, &media.audience)
            }
            _ => Ok(()),
        })
        .await;
    if let Err(error) = undone {
        eprintln!(
            "could not put a file back after a failed change: {}",
            error.1
        );
    }
}

/// Can run again after a failure. The protected copy stays when a file opens to everyone,
/// so no step can lose the only copy.
async fn settle(store: &Store, id: &MediaId, audience: &Audience) -> Result<()> {
    let (open, closed) = (public_key(id), key(id));
    let (from, to) = if audience.is_public() {
        (&closed, &open)
    } else {
        (&open, &closed)
    };
    if media::stored_size(store, to).await?.is_none() {
        media::put(store, to, media::read(store, from).await?).await?;
    }
    if audience.is_public() {
        return Ok(());
    }
    match answered(store.delete(&open)).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
        Err(error) => Err(store_error(error)),
    }
}

/// After an import: puts the bytes of each PDF among `ids` where its row says.
pub(crate) async fn settle_all(
    db: &Pool,
    store: &Store,
    ids: impl Iterator<Item = &MediaId>,
) -> Result<()> {
    let ids: BTreeSet<&MediaId> = ids.collect();
    let mut library = media::list(&mut db.get_conn().map_err(db_error)?)?;
    library.retain(|item| item.media.content_type == PDF && ids.contains(&item.media.id));
    for item in library {
        settle(store, &item.media.id, &item.media.audience).await?;
    }
    Ok(())
}

/// Gives PDFs in an answer the audience they have now, because that changes without a
/// publication. Returns whether that took a query.
pub(crate) fn refresh<'a>(
    db: &mut impl Queryable,
    media: impl Iterator<Item = &'a mut Media>,
) -> Result<bool> {
    let mut files: Vec<&mut Media> = media.filter(|media| media.content_type == PDF).collect();
    // MySQL takes at most 65,535 values in one statement.
    for files in files.chunks_mut(10_000) {
        let marks = vec!["?"; files.len()].join(",");
        let ids: Vec<&str> = files.iter().map(|file| file.id.as_str()).collect();
        let found: Vec<(String, Option<String>)> = db
            .exec(
                format!(
                    "SELECT id,JSON_EXTRACT(data,'$.audience') FROM media WHERE id IN ({marks})"
                ),
                ids,
            )
            .map_err(db_error)?;
        for (id, audience) in found {
            let audience = stored_audience(audience)?;
            for file in files.iter_mut().filter(|file| file.id.as_str() == id) {
                file.audience = audience.clone();
            }
        }
    }
    Ok(!files.is_empty())
}

/// Any file, for the visitor that the app names. One that is not for them is a 404 that says
/// for whom it is, as for a page.
pub(crate) async fn for_app(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Response> {
    let reader = asked.reader()?;
    let media = find(&state, &id).await?;
    if !reader.may_read(&media.audience) {
        let error = "this file is not for everyone; check the visitor's sign-in and request it with audience=members and their groups";
        let body = serde_json::json!({"error": error, "audience": media.audience});
        return Ok((StatusCode::NOT_FOUND, Json(body)).into_response());
    }
    send(&state, &media).await
}

/// Any file of the library, for people who work in the admin.
pub(crate) async fn for_editor(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response> {
    let media = find(&state, &id).await?;
    send(&state, &media).await
}

async fn find(state: &AppState, id: &str) -> Result<Media> {
    let id = MediaId::parse(id).ok_or_else(ApiError::not_found)?;
    let found = state.db.read(move |db| media::find(db, &id)).await?;
    found.ok_or_else(ApiError::not_found)
}

/// The routers around these handlers forbid every cache to keep the answer.
async fn send(state: &AppState, media: &Media) -> Result<Response> {
    let object = media::open(&state.media, &key_for(&media.id, &media.audience))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut response = media::send(object).await?;
    if media.content_type == PDF {
        // The address does not end in the filename, as a public one does.
        let name: String = media
            .filename
            .bytes()
            .map(|b| match b {
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'.' | b'_' => {
                    char::from(b).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect();
        response.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{name}"))
                .expect("a percent-encoded name is a valid header value"),
        );
    }
    Ok(response)
}
