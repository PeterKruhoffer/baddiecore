//! PDFs for members. The store keeps their bytes under a key that no public address reaches,
//! so `/media/{id}` stays free of database queries. The app that signs members in gets such a
//! file with its content key and the visitor it names, as it does a page.
use std::{collections::BTreeSet, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use mysql::{Pool, prelude::Queryable};
use object_store::{ObjectStoreExt, path::Path as Key};

use crate::{
    ApiError, AppState, Audience, Json, Result,
    audience::Asked,
    cache,
    db::{Locked, TransactionMode, db_error, transaction},
    media::{self, LibraryItem, Media, MediaId, PDF, Store, answered, public_key, store_error},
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
    let undone = state.db.run(move |db| place(db, &store, &id)).await;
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

/// Whether the row says who may open this PDF; see `LibraryItem::opened`.
fn is_settled(item: &LibraryItem) -> bool {
    item.media.content_type == PDF && (item.opened || !item.media.audience.is_public())
}

/// Puts the bytes of a PDF where its row says now. The lock keeps the row from changing meanwhile.
fn place(db: &mut Locked<'_>, store: &Store, id: &MediaId) -> Result<()> {
    match media::library_item(db, id)? {
        Some(item) if is_settled(&item) => settle_now(store, id, &item.media.audience),
        _ => Ok(()),
    }
}

/// Whether a PDF has a public copy although it is for members, or has none although it is for
/// everyone. Cheap enough to ask without the lock; `place` then decides again.
async fn is_misplaced(store: &Store, media: &Media) -> Result<bool> {
    let is_open = media::stored_size(store, &public_key(&media.id))
        .await?
        .is_some();
    Ok(is_open != media.audience.is_public())
}

/// After an import: puts the bytes of each PDF among `ids` where its row says. Returns the name
/// of each file for which that failed, with the reason.
pub(crate) async fn place_imported(
    db: &Pool,
    store: &Store,
    ids: impl Iterator<Item = &MediaId>,
) -> Vec<String> {
    let ids: BTreeSet<&MediaId> = ids.collect();
    let library = db
        .get_conn()
        .map_err(db_error)
        .and_then(|mut conn| media::list(&mut conn));
    let mut library = match library {
        Ok(library) => library,
        Err(error) => return vec![format!("the media library: {}", error.1)],
    };
    library.retain(|item| is_settled(item) && ids.contains(&item.media.id));
    let mut failed = Vec::new();
    for LibraryItem { media, .. } in library {
        let placed = match is_misplaced(store, &media).await {
            Ok(false) => Ok(()),
            Ok(true) => {
                let (db, store, id) = (db.clone(), store.clone(), media.id.clone());
                tokio::task::spawn_blocking(move || {
                    transaction(&db, TransactionMode::Commit, |tx| place(tx, &store, &id))
                })
                .await
                .expect("placing a file does not panic")
            }
            Err(error) => Err(error),
        };
        if let Err(error) = placed {
            failed.push(format!("{}: {}", media.filename, error.1));
        }
    }
    failed
}

impl AppState {
    /// Finishes changes that failed halfway: a PDF for members loses a public copy that a stopped
    /// server, an import or a slow store left, and one for everyone gets its own back.
    pub async fn place_files(&self) -> std::result::Result<(), String> {
        // Whatever was ever for members has a copy here, so no other file needs a look.
        let copies: Vec<_> = self.media.list(Some(&Key::from("members"))).collect().await;
        let mut closed = BTreeSet::new();
        for copy in copies {
            match copy {
                Ok(copy) => closed.extend(copy.location.filename().and_then(MediaId::parse)),
                // A store may refuse to list. Closing files must not depend on it.
                Err(error) => eprintln!("could not list the PDFs for members: {error}"),
            }
        }
        let mut library = self
            .db
            .snapshot(|db| media::list(db))
            .await
            .map_err(|e| e.1)?;
        library.retain(|item| {
            is_settled(item)
                && (!item.media.audience.is_public() || closed.contains(&item.media.id))
        });
        for LibraryItem { media, .. } in library {
            let (store, id) = (self.media.clone(), media.id.clone());
            let placed = match is_misplaced(&self.media, &media).await {
                Ok(false) => Ok(()),
                Ok(true) => self.db.run(move |db| place(db, &store, &id)).await,
                Err(error) => Err(error),
            };
            if let Err(error) = placed {
                eprintln!("could not put {} in its place: {}", media.filename, error.1);
            }
        }
        Ok(())
    }

    /// Calls `place_files` at the start and every ten minutes. Several servers may.
    pub async fn keep_files_in_place(self) {
        loop {
            if let Err(error) = self.place_files().await {
                eprintln!("could not check the PDFs for members: {error}");
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    }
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
