//! Keeps responses of the published-content routes in memory while `live_version` stays the
//! same. `clear` changes it in the transaction that changes live content. A server trusts the
//! version it read for `VERSION_AGE`, and a change waits that long after its commit before
//! anyone hears of it, so a read that follows a publication never gets the old content, on
//! any server that shares the database.
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    body::{Body, Bytes, to_bytes},
    extract::{OriginalUri, Request, State},
    http::{Method, StatusCode, Uri, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use mysql::prelude::Queryable;

use crate::{
    ApiError, AppState, Result,
    db::{Database, Locked, PUBLIC_WAIT, busy, db_error},
};

/// Limit on stored paths and bodies per server. A full cache starts over.
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// Bounds how long a change made without `clear`, such as by hand in MySQL or by an older
/// server during a deploy, stays hidden.
const MAX_AGE: Duration = Duration::from_secs(60);
/// How long a server may answer from the version it last read. Every change to live content
/// takes this much longer. All servers of a database must use the same value.
pub(crate) const VERSION_AGE: Duration = Duration::from_millis(2);

/// Responses built while `live_version` was `version`.
struct Entries {
    version: Option<String>,
    since: Instant,
    bytes: usize,
    responses: HashMap<String, Bytes>,
}

impl Entries {
    fn new(version: Option<String>) -> Self {
        Self {
            version,
            since: Instant::now(),
            bytes: 0,
            responses: HashMap::new(),
        }
    }

    fn is_current(&self, version: &Option<String>) -> bool {
        self.version == *version && self.since.elapsed() < MAX_AGE
    }
}

/// A `live_version` and the moment just before the query that read it.
struct Checked {
    at: Instant,
    version: Option<String>,
}

struct Shared {
    entries: Mutex<Entries>,
    checked: Mutex<Option<Checked>>,
    /// Whether a request is reading `live_version` for all that wait; see `Check`.
    checking: AtomicBool,
    check_ended: tokio::sync::Notify,
}

/// The right to read `live_version`, which one request has at a time. Dropping it wakes every
/// waiting request, also when the read failed or its client left. They must wake together:
/// passing a lock from one to the next takes longer than `VERSION_AGE` at 200 connections.
struct Check<'a>(&'a Shared);

impl<'a> Check<'a> {
    fn begin(shared: &'a Shared) -> Option<Self> {
        (!shared.checking.swap(true, Ordering::AcqRel)).then(|| Self(shared))
    }
}

impl Drop for Check<'_> {
    fn drop(&mut self) {
        self.0.checking.store(false, Ordering::Release);
        self.0.check_ended.notify_waiters();
    }
}

#[derive(Clone)]
pub(crate) struct Cache(Arc<Shared>);

impl Default for Cache {
    fn default() -> Self {
        Self(Arc::new(Shared {
            entries: Mutex::new(Entries::new(None)),
            checked: Mutex::new(None),
            checking: AtomicBool::new(false),
            check_ended: tokio::sync::Notify::new(),
        }))
    }
}

impl Cache {
    /// The current `live_version`, for a request that arrives now.
    async fn version(&self, db: &Database) -> Result<Option<String>> {
        let arrived = Instant::now();
        // A check that began after this request arrived is current for it, however long the
        // query took. Otherwise a slow database would make waiting requests check in turn.
        let known = || {
            let checked = self.0.checked.lock().unwrap();
            checked
                .as_ref()
                .filter(|checked| checked.at >= arrived || checked.at.elapsed() < VERSION_AGE)
                .map(|checked| checked.version.clone())
        };
        let deadline = tokio::time::Instant::from_std(arrived + PUBLIC_WAIT);
        let _check = loop {
            // Created before the tests below, so it also hears of a check that ends during them.
            let ended = self.0.check_ended.notified();
            if let Some(version) = known() {
                return Ok(version);
            }
            if let Some(check) = Check::begin(&self.0) {
                break check;
            }
            tokio::time::timeout_at(deadline, ended)
                .await
                .map_err(|_elapsed| busy())?;
        };
        let checked = db
            .read(|db| {
                let at = Instant::now();
                let version = db
                    .query_first("SELECT version FROM live_version WHERE id=1")
                    .map_err(db_error)?;
                Ok(Checked { at, version })
            })
            .await?;
        let version = checked.version.clone();
        *self.0.checked.lock().unwrap() = Some(checked);
        Ok(version)
    }

    fn get(&self, version: &Option<String>, key: &str) -> Option<Bytes> {
        let entries = self.0.entries.lock().unwrap();
        entries
            .is_current(version)
            .then(|| entries.responses.get(key).cloned())?
    }

    fn insert(&self, version: Option<String>, key: String, body: Bytes) {
        let size = key.len() + body.len();
        if size > MAX_BYTES {
            return;
        }
        let mut entries = self.0.entries.lock().unwrap();
        if !entries.is_current(&version) || entries.bytes + size > MAX_BYTES {
            *entries = Entries::new(version);
        }
        // Requests that missed together each insert the response; count it once.
        if !entries.responses.contains_key(&key) {
            entries.bytes += size;
            // A body keeps the spare room it was built with, up to its own size again.
            let body = Bytes::copy_from_slice(&body);
            entries.responses.insert(key, body);
        }
    }
}

/// Makes every server build its responses again. Call it in each transaction that writes
/// or deletes rows of `snapshots` or `item_snapshots`, cascading deletes included. The
/// transaction then returns `VERSION_AGE` after its commit, when no server trusts the old version.
pub(crate) fn clear(db: &mut Locked<'_>) -> Result<()> {
    db.wait_after_commit(VERSION_AGE);
    db.exec_drop(
        "INSERT INTO live_version(id,version) VALUES(1,?) ON DUPLICATE KEY UPDATE version=VALUES(version)",
        (uuid::Uuid::new_v4().to_string(),),
    )
    .map_err(db_error)
}

/// What a request's response is stored under, or None when it must not be stored.
fn key<'a>(method: &Method, uri: &'a Uri) -> Option<&'a str> {
    // A preview token shows drafts, and expires without a write.
    let has_token = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .any(|(name, _)| name == "token");
    let key = uri.path_and_query()?.as_str();
    (method == Method::GET && !has_token).then_some(key)
}

fn stored(body: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// Middleware around the whole router that answers headless reads from memory, because
/// passing the router's own layers costs about as much CPU as the rest of such an answer.
/// Everything not in memory goes on to the router and `serve`.
pub(crate) async fn serve_early(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(key) = key(request.method(), request.uri())
        .filter(|key| key.starts_with("/api/headless/"))
        .filter(|_| state.headless.can_read(request.headers()))
    else {
        return next.run(request).await;
    };
    let mut response = match state.cache.version(&state.db).await {
        Ok(version) => match state.cache.get(&version, key) {
            Some(body) => stored(body),
            None => return next.run(request).await,
        },
        Err(error) => error.into_response(),
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

/// Middleware for routes whose successful GET responses are JSON built from live content.
pub(crate) async fn serve(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    request: Request,
    next: Next,
) -> Response {
    let Some(key) = key(request.method(), &uri) else {
        return next.run(request).await;
    };
    // Read before the content, so a response is never older than the version it is stored under.
    let version = match state.cache.version(&state.db).await {
        Ok(version) => version,
        Err(error) => return error.into_response(),
    };
    if let Some(body) = state.cache.get(&version, key) {
        return stored(body);
    }
    let response = next.run(request).await;
    if response.status() != StatusCode::OK {
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = match to_bytes(body, usize::MAX).await {
        Ok(body) => body,
        Err(error) => {
            eprintln!("could not read a response to cache: {error}");
            return ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "could not build the response".into(),
            )
            .into_response();
        }
    };
    state.cache.insert(version, key.to_owned(), body.clone());
    Response::from_parts(parts, Body::from(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_cache_starts_over_and_repeated_inserts_count_once() {
        let cache = Cache::default();
        let version = Some("a".to_owned());
        let half = Bytes::from(vec![0; MAX_BYTES / 2 - 10]);
        for _ in 0..3 {
            cache.insert(version.clone(), "/1".into(), half.clone());
        }
        cache.insert(version.clone(), "/2".into(), half.clone());
        assert!(cache.get(&version, "/1").is_some());
        assert!(cache.get(&version, "/2").is_some());
        cache.insert(version.clone(), "/3".into(), half);
        assert!(cache.get(&version, "/1").is_none());
        assert!(cache.get(&version, "/3").is_some());
        let too_big = Bytes::from(vec![0; MAX_BYTES]);
        cache.insert(version.clone(), "/4".into(), too_big);
        assert!(cache.get(&version, "/3").is_some());
        assert!(cache.get(&version, "/4").is_none());
    }

    #[test]
    fn responses_expire_without_a_write() {
        let cache = Cache::default();
        cache.insert(None, "/".into(), Bytes::from_static(b"{}"));
        assert!(cache.get(&None, "/").is_some());
        let Some(past) = Instant::now().checked_sub(MAX_AGE) else {
            return; // the machine started less than MAX_AGE ago
        };
        cache.0.entries.lock().unwrap().since = past;
        assert!(cache.get(&None, "/").is_none());
    }
}
