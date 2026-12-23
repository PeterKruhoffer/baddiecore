//! Keeps responses of the published-content routes in memory. Every request first reads
//! `live_version`, which `clear` changes in the transaction that changes live content, so
//! a publication shows at once on every server that shares the database.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use mysql::prelude::Queryable;

use crate::{
    ApiError, AppState, Result,
    db::{Locked, db_error},
};

/// Limit on stored paths and bodies per server. A full cache starts over.
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// Bounds how long a change made without `clear`, such as by hand in MySQL or by an older
/// server during a deploy, stays hidden.
const MAX_AGE: Duration = Duration::from_secs(60);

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

#[derive(Clone)]
pub(crate) struct Cache(Arc<Mutex<Entries>>);

impl Default for Cache {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Entries::new(None))))
    }
}

impl Cache {
    fn get(&self, version: &Option<String>, key: &str) -> Option<Bytes> {
        let entries = self.0.lock().unwrap();
        entries
            .is_current(version)
            .then(|| entries.responses.get(key).cloned())?
    }

    fn insert(&self, version: Option<String>, key: String, body: Bytes) {
        let size = key.len() + body.len();
        if size > MAX_BYTES {
            return;
        }
        let mut entries = self.0.lock().unwrap();
        if !entries.is_current(&version) || entries.bytes + size > MAX_BYTES {
            *entries = Entries::new(version);
        }
        // Requests that missed together each insert the response; count it once.
        if !entries.responses.contains_key(&key) {
            entries.bytes += size;
            entries.responses.insert(key, body);
        }
    }
}

/// Makes every server build its responses again. Call it in each transaction that writes
/// or deletes rows of `snapshots` or `item_snapshots`, cascading deletes included.
pub(crate) fn clear(db: &mut Locked<'_>) -> Result<()> {
    db.exec_drop(
        "INSERT INTO live_version(id,version) VALUES(1,?) ON DUPLICATE KEY UPDATE version=VALUES(version)",
        (uuid::Uuid::new_v4().to_string(),),
    )
    .map_err(db_error)
}

/// Middleware for routes whose successful GET responses are JSON built from live content.
pub(crate) async fn serve(State(state): State<AppState>, request: Request, next: Next) -> Response {
    // A preview token shows drafts, and expires without a write.
    let has_token = url::form_urlencoded::parse(request.uri().query().unwrap_or("").as_bytes())
        .any(|(name, _)| name == "token");
    if request.method() != Method::GET || has_token {
        return next.run(request).await;
    }
    // Read before the content, so a response is never older than the version it is stored under.
    let version = state
        .db
        .read(|db| {
            db.query_first::<String, _>("SELECT version FROM live_version WHERE id=1")
                .map_err(db_error)
        })
        .await;
    let version = match version {
        Ok(version) => version,
        Err(error) => return error.into_response(),
    };
    let key = request.uri().to_string();
    if let Some(body) = state.cache.get(&version, &key) {
        return ([(header::CONTENT_TYPE, "application/json")], body).into_response();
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
    state.cache.insert(version, key, body.clone());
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
        cache.0.lock().unwrap().since = past;
        assert!(cache.get(&None, "/").is_none());
    }
}
