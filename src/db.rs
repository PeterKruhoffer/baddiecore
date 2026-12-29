//! Database jobs. The server's pool lives only inside `Database`, so every
//! request-time connection is counted against one of its slot limits.
//! Writes to CMS data take `&mut Locked`, which only a `cms_lock` transaction
//! hands out. Also owns schema migrations and the JSON row helpers.
use std::{
    collections::{BTreeMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use mysql::{
    Binary, Conn, DriverError, Opts, OptsBuilder, Params, Pool, PoolConstraints, PooledConn,
    QueryResult, Statement, Text, Transaction, TxOpts,
    prelude::{AsStatement, Queryable},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use serde::Serialize;
use serde_json::Value;

use crate::{
    ApiError, ComponentType, ComponentTypeId, Item, ItemType, Page, PageId, Result, Template,
    TemplateId, definitions::load_all,
};

/// Limit on editorial jobs per Database.
const EDITORIAL_JOBS: usize = 16;
/// Limit on public reads per Database.
const PUBLIC_JOBS: usize = 12;
/// How long a public read waits for a free slot. A burst of visitors then queues for
/// some milliseconds instead of getting errors, while a stalled MySQL still fails fast.
pub(crate) const PUBLIC_WAIT: Duration = Duration::from_secs(1);
/// The same for editorial jobs. An editor would rather wait than see a save refused, for
/// example while a large package installs.
const EDITORIAL_WAIT: Duration = Duration::from_secs(10);
/// Limit on sign-in and session queries per Database.
const SESSION_JOBS: usize = 4;

/// Connections a server pool needs so every slot can hold one.
pub(crate) const CONNECTIONS: usize = EDITORIAL_JOBS + PUBLIC_JOBS + SESSION_JOBS;

/// MySQL ends a connection that sends nothing for this long, and with it the transaction. A
/// server whose machine died would otherwise keep the CMS lock, and every other server from
/// saving, for MySQL's default of 8 hours. `checkout` replaces connections that ended idle.
const IDLE_SECONDS: u32 = 60;

/// Fails when the URL's pool_max cannot give `min_connections` jobs a connection each.
pub(crate) fn connect(
    database_url: &str,
    min_connections: usize,
) -> std::result::Result<Pool, String> {
    let opts = Opts::from_url(database_url).map_err(|error| match error {
        // Hosts hand out URLs with parameters of other clients, such as sslmode.
        mysql::UrlError::UnknownParameter(name) => {
            format!("DATABASE_URL has an unknown parameter: {name}")
        }
        _may_quote_password => "DATABASE_URL must be a MySQL URL".into(),
    })?;
    let max = opts.get_pool_opts().constraints().max();
    if max < min_connections {
        return Err(format!(
            "DATABASE_URL pool_max is {max}; it must be at least {min_connections} so every database job can get a connection"
        ));
    }
    // Defaults for options the URL leaves out. The pool never closes a connection,
    // and each one keeps buffers as large as the largest rows it read, so open them on
    // demand rather than 10 up front. Jobs keep no session state, and resetting a returned
    // connection drops its prepared statements, so every query would be prepared again.
    // The pool's health check pings on every checkout; `checkout` pings only
    // connections that sat idle, which saves a round trip on each busy request.
    let given: Vec<String> = url::Url::parse(database_url)
        .map(|url| url.query_pairs().map(|(key, _)| key.into_owned()).collect())
        .unwrap_or_default();
    let mut pool = opts.get_pool_opts().clone();
    if !given.iter().any(|key| key == "pool_min") {
        pool = pool.with_constraints(PoolConstraints::new(1, max).expect("pool_max is at least 1"));
    }
    if !given.iter().any(|key| key == "reset_connection") {
        pool = pool.with_reset_connection(false);
    }
    if !given.iter().any(|key| key == "check_health") {
        pool = pool.with_check_health(false);
    }
    let opts = notice_lost_peer(opts, &given)
        .pool_opts(pool)
        .init(vec![format!("SET SESSION wait_timeout={IDLE_SECONDS}")]);
    // No query on content has run yet, so the message holds none: it names the address, the
    // user, or what is wrong with the certificate.
    Pool::new(opts).map_err(|e| format!("could not connect to MySQL: {e}"))
}

/// Fails a connection some 15 seconds after MySQL's machine or the network vanishes without
/// a word. By default Linux waits many minutes, a job that only waits for an answer waits
/// for good, and one slow connection attempt holds up everyone who needs the pool. A query
/// may still take as long as it likes while MySQL's machine responds.
fn notice_lost_peer(opts: Opts, given: &[String]) -> OptsBuilder {
    let unset = |name: &str| !given.iter().any(|key| key == name);
    let mut opts = OptsBuilder::from_opts(opts);
    if unset("tcp_connect_timeout_ms") {
        opts = opts.tcp_connect_timeout(Some(Duration::from_secs(5)));
    }
    if unset("tcp_keepalive_time_ms") {
        opts = opts.tcp_keepalive_time_ms(Some(5_000));
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if unset("tcp_keepalive_probe_interval_secs") {
        opts = opts.tcp_keepalive_probe_interval_secs(Some(5));
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if unset("tcp_keepalive_probe_count") {
        opts = opts.tcp_keepalive_probe_count(Some(2));
    }
    // Keepalive says nothing while sent data waits for its receipt.
    #[cfg(target_os = "linux")]
    if unset("tcp_user_timeout_ms") {
        opts = opts.tcp_user_timeout_ms(Some(15_000));
    }
    opts
}

/// Returns once MySQL answers, also when it refuses the sign-in. Until then the server cannot start,
/// and a host that restarts it only a few times would leave it down for good.
pub async fn wait_for_mysql(database_url: &str) {
    let Ok(opts) = Opts::from_url(database_url) else {
        return; // `connect` reports it
    };
    let opts: Opts = notice_lost_peer(opts, &[]).into();
    loop {
        let opts = opts.clone();
        match tokio::task::spawn_blocking(move || Conn::new(opts)).await {
            Ok(Err(
                error @ (mysql::Error::IoError(_)
                | mysql::Error::DriverError(
                    DriverError::CouldNotConnect(_) | DriverError::ConnectTimeout,
                )),
            )) => {
                eprintln!("waiting for MySQL: {error}");
            }
            _ => return,
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[derive(Clone)]
pub(crate) struct Database {
    pool: Pool,
    /// Editor-side jobs: locked transactions, package work and scheduled publishing.
    editorial: Arc<Semaphore>,
    /// Lock-free public reads: content, alias lookups and health checks.
    public: Arc<Semaphore>,
    /// Sign-in and session queries, which run before any editorial job.
    sessions: Arc<Semaphore>,
}

/// A connection checked out this recently is trusted without a ping, like
/// HikariCP's 500 ms bypass. MySQL's shortest wait_timeout is 1 s.
const TRUST_RECENT: Duration = Duration::from_millis(500);

/// Count of MySQL errors other than server replies, such as a closed socket.
/// Each one stops trusting every connection until it is pinged again.
static LOST: AtomicU64 = AtomicU64::new(0);

/// When each connection was last checked out, and `LOST` then. Keyed by MySQL's
/// connection ID, which is unique per server, so every pool can share it.
static CHECKOUTS: Mutex<BTreeMap<u32, (Instant, u64)>> = Mutex::new(BTreeMap::new());

impl Database {
    pub(crate) fn new(pool: Pool) -> Self {
        Self::with_jobs(pool, [EDITORIAL_JOBS, PUBLIC_JOBS, SESSION_JOBS])
    }

    fn with_jobs(pool: Pool, [editorial, public, sessions]: [usize; 3]) -> Self {
        // Bound running and queued blocking jobs independently of Tokio's thread pool.
        // Each kind of job has its own limit, so one kind cannot starve another.
        Self {
            pool,
            editorial: Arc::new(Semaphore::new(editorial)),
            public: Arc::new(Semaphore::new(public)),
            sessions: Arc::new(Semaphore::new(sessions)),
        }
    }

    /// Editorial work inside the `cms_lock` transaction.
    pub(crate) async fn run<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Locked<'_>) -> Result<T> + Send + 'static,
    {
        self.job(slot(&self.editorial, EDITORIAL_WAIT).await?, move |conn| {
            locked(conn, TransactionMode::Commit, f)
        })
        .await
    }

    /// Read-only editorial work in a consistent-snapshot transaction. All CMS writes
    /// commit atomically under `cms_lock`, so the snapshot sees each one entirely or
    /// not at all, without waiting for or holding that lock.
    pub(crate) async fn snapshot<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Transaction<'_>) -> Result<T> + Send + 'static,
    {
        self.job(slot(&self.editorial, EDITORIAL_WAIT).await?, move |conn| {
            in_snapshot(conn, f)
        })
        .await
    }

    /// Public reads that need several queries to agree on one moment.
    pub(crate) async fn read_snapshot<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Transaction<'_>) -> Result<T> + Send + 'static,
    {
        self.job(slot(&self.public, PUBLIC_WAIT).await?, move |conn| {
            in_snapshot(conn, f)
        })
        .await
    }

    /// Editorial work that must not wait on, or hold, the `cms_lock` row.
    pub(crate) async fn unlocked<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut PooledConn) -> Result<T> + Send + 'static,
    {
        self.job(slot(&self.editorial, EDITORIAL_WAIT).await?, f)
            .await
    }

    /// Sign-in and session queries. These wait for a slot instead of failing,
    /// so a burst of sign-ins queues rather than turning into errors.
    pub(crate) async fn sessions<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut PooledConn) -> Result<T> + Send + 'static,
    {
        let permit = self.sessions.clone().acquire_owned().await.unwrap();
        self.job(permit, f).await
    }

    /// Public, lock-free reads.
    pub(crate) async fn read<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut PooledConn) -> Result<T> + Send + 'static,
    {
        self.job(slot(&self.public, PUBLIC_WAIT).await?, f).await
    }

    /// Runs `f` on a live pooled connection. See `checkout`.
    fn job<T, F>(
        &self,
        permit: OwnedSemaphorePermit,
        f: F,
    ) -> impl Future<Output = Result<T>> + use<'_, T, F>
    where
        T: Send + 'static,
        F: FnOnce(&mut PooledConn) -> Result<T> + Send + 'static,
    {
        self.blocking(permit, move |db| f(&mut checkout(db)?))
    }

    async fn blocking<T, F>(&self, permit: OwnedSemaphorePermit, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Pool) -> Result<T> + Send + 'static,
    {
        let db = self.pool.clone();
        let (answer, result) = tokio::sync::oneshot::channel();
        // Boxed, because Tokio compiles its task code again for every type of closure it runs.
        let job: Box<dyn FnOnce() + Send> = Box::new(move || {
            let result = f(&db);
            // Keep the permit until the job ends, even if its HTTP request is cancelled.
            drop(permit);
            let _ = answer.send(result);
        });
        tokio::task::spawn_blocking(job);
        result.await.map_err(|_panicked| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database task failed".into(),
            )
        })?
    }
}

/// Runs `f` in a read-only transaction that sees one consistent snapshot.
pub(crate) fn in_snapshot<T>(
    conn: &mut PooledConn,
    f: impl FnOnce(&mut Transaction<'_>) -> Result<T>,
) -> Result<T> {
    // The driver would send the isolation level and the access mode separately.
    conn.query_drop("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .map_err(db_error)?;
    let mut tx = conn
        .start_transaction(TxOpts::default().set_with_consistent_snapshot(true))
        .map_err(db_error)?;
    let result = f(&mut tx)?;
    tx.commit().map_err(db_error)?;
    Ok(result)
}

/// The value of `live_version`, which every transaction that changes live content changes; see
/// cache. When it is the same before and after some queries, they all saw the same content.
/// Public reads check that instead of opening a transaction, which takes more round trips.
pub(crate) fn live_version(db: &mut impl Queryable) -> Result<Option<String>> {
    db.query_first("SELECT version FROM live_version WHERE id=1")
        .map_err(db_error)
}

/// Checks out a connection, pinging it unless it was checked out within
/// `TRUST_RECENT` and no connection was lost since. One that fails the ping is
/// discarded: resetting a closed connection fails, so the pool drops it.
fn checkout(db: &Pool) -> Result<PooledConn> {
    loop {
        let mut conn = db.get_conn().map_err(db_error)?;
        let id = conn.connection_id();
        let lost = LOST.load(Ordering::Relaxed);
        let last = CHECKOUTS.lock().unwrap().get(&id).copied();
        if last.is_some_and(|(at, then)| then == lost && at.elapsed() < TRUST_RECENT)
            || conn.as_mut().ping().is_ok()
        {
            CHECKOUTS.lock().unwrap().insert(id, (Instant::now(), lost));
            return Ok(conn);
        }
        conn.reset_connection(true);
    }
}

async fn slot(slots: &Arc<Semaphore>, wait: Duration) -> Result<OwnedSemaphorePermit> {
    match tokio::time::timeout(wait, slots.clone().acquire_owned()).await {
        Ok(permit) => Ok(permit.unwrap()),
        Err(_elapsed) => Err(busy()),
    }
}

pub(crate) fn busy() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "database is busy; retry later".into(),
    )
}

/// A transaction holding the `cms_lock` row. Only `transaction` creates one.
pub(crate) struct Locked<'a> {
    tx: Transaction<'a>,
    wait: Duration,
}

impl Locked<'_> {
    pub(crate) fn affected_rows(&self) -> u64 {
        self.tx.affected_rows()
    }

    /// Delays the caller's result by `wait` once the transaction has committed.
    pub(crate) fn wait_after_commit(&mut self, wait: Duration) {
        self.wait = wait;
    }
}

impl Queryable for Locked<'_> {
    fn query_iter<Q: AsRef<str>>(
        &mut self,
        query: Q,
    ) -> mysql::Result<QueryResult<'_, '_, '_, Text>> {
        self.tx.query_iter(query)
    }

    fn prep<Q: AsRef<str>>(&mut self, query: Q) -> mysql::Result<Statement> {
        self.tx.prep(query)
    }

    fn close(&mut self, stmt: Statement) -> mysql::Result<()> {
        self.tx.close(stmt)
    }

    fn exec_iter<S, P>(
        &mut self,
        stmt: S,
        params: P,
    ) -> mysql::Result<QueryResult<'_, '_, '_, Binary>>
    where
        S: AsStatement,
        P: Into<Params>,
    {
        self.tx.exec_iter(stmt, params)
    }

    fn exec_batch<S, P, I>(&mut self, stmt: S, params: I) -> mysql::Result<()>
    where
        S: AsStatement,
        P: Into<Params>,
        I: IntoIterator<Item = P>,
    {
        self.tx.exec_batch(stmt, params)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TransactionMode {
    Commit,
    Rollback,
}

/// Runs `f` holding the `cms_lock` row. Synchronous, for startup and the CLI.
pub(crate) fn transaction<T>(
    db: &Pool,
    mode: TransactionMode,
    f: impl FnOnce(&mut Locked<'_>) -> Result<T>,
) -> Result<T> {
    locked(&mut db.get_conn().map_err(db_error)?, mode, f)
}

fn locked<T>(
    conn: &mut PooledConn,
    mode: TransactionMode,
    f: impl FnOnce(&mut Locked<'_>) -> Result<T>,
) -> Result<T> {
    let tx = conn
        .start_transaction(TxOpts::default())
        .map_err(db_error)?;
    let mut tx = Locked {
        tx,
        wait: Duration::ZERO,
    };
    // All server and CLI writes share the same lock. Errors roll back the batch.
    tx.query_drop("SELECT id FROM cms_lock WHERE id=1 FOR UPDATE")
        .map_err(db_error)?;
    let result = f(&mut tx)?;
    match mode {
        TransactionMode::Commit => {
            tx.tx.commit().map_err(db_error)?;
            // The commit released the lock, so other writers do not wait.
            std::thread::sleep(tx.wait);
        }
        TransactionMode::Rollback => tx.tx.rollback().map_err(db_error)?,
    }
    Ok(result)
}

#[derive(Default)]
pub(crate) struct StoredData {
    pub(crate) pages: Vec<Page>,
    pub(crate) templates: Vec<Template>,
    pub(crate) component_types: Vec<ComponentType>,
    pub(crate) item_types: Vec<ItemType>,
    pub(crate) items: Vec<Item>,
}

/// Schema changes, applied in order at startup. Version N is entry N-1.
/// Append new statements to the end; never edit, reorder or remove applied ones.
/// Each entry runs once and is recorded in `schema_migrations`. A server can stop between
/// the two, so an entry must be one statement that `is_applied` recognizes when it runs
/// again. Do not alter `cms_lock` here; migrations run while holding its row lock.
const MIGRATIONS: &[&str] = &[
    // 1-10: baseline. `IF NOT EXISTS` lets databases created before versioning adopt it.
    "CREATE TABLE IF NOT EXISTS components(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS templates(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS pages(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS snapshots(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS route_aliases(slug VARBINARY(2048) PRIMARY KEY, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS organization(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // What each Git export path held at this database's last pull or push. See serialization.
    "CREATE TABLE IF NOT EXISTS sync_base(path VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, hash CHAR(64) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS reviews(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS accounts(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, password_hash VARCHAR(255) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "CREATE TABLE IF NOT EXISTS sessions(token_hash CHAR(64) PRIMARY KEY, account_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, expires_at BIGINT NOT NULL, FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 11: every draft slug and alias, so a write checks its own paths without loading every page. See claim_paths.
    "CREATE TABLE IF NOT EXISTS page_paths(path VARBINARY(2048) PRIMARY KEY, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, INDEX(page_id), FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 12: at most one snapshot per page waiting to go live at publish_at (Unix seconds). See schedule.
    "CREATE TABLE IF NOT EXISTS scheduled_publications(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, publish_at BIGINT NOT NULL, revision BIGINT NOT NULL, scheduled_by VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, error TEXT NULL, data LONGTEXT NOT NULL, INDEX(publish_at), FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 13: uploaded images. `data` holds the metadata; bytes never change after upload. See media.
    "CREATE TABLE IF NOT EXISTS media(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, bytes LONGBLOB NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 14: media bytes moved to the media store; the row keeps only metadata.
    "ALTER TABLE media DROP COLUMN bytes",
    // 15: every publication and review event per page. `content` holds the snapshot of each publication. See history.
    "CREATE TABLE IF NOT EXISTS page_history(id BIGINT AUTO_INCREMENT PRIMARY KEY, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, data LONGTEXT NOT NULL, content LONGTEXT NULL, INDEX(page_id, id), FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 16: outgoing publication webhooks, kept 30 days after they finish as the delivery log. See webhooks.
    "CREATE TABLE IF NOT EXISTS webhook_deliveries(seq BIGINT AUTO_INCREMENT PRIMARY KEY, id CHAR(36) NOT NULL UNIQUE, created_at BIGINT NOT NULL, body LONGTEXT NOT NULL, attempts INT NOT NULL, next_attempt_at BIGINT NULL, delivered_at BIGINT NULL, error TEXT NULL, INDEX(next_attempt_at), INDEX(created_at)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 17: last draft save, independent of publication and review events.
    "CREATE TABLE IF NOT EXISTS draft_edits(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, edited_at BIGINT NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 18: each snapshot without blocks, regions and components, kept by MySQL on write,
    // so page listings read a few hundred bytes per page instead of the whole snapshot.
    "ALTER TABLE snapshots ADD COLUMN summary JSON AS (JSON_REMOVE(data, '$.page.blocks', '$.template.regions', '$.components')) STORED",
    // 19: agents signed in to /mcp, by browser sign-in or personal token. Members of a custom
    // sign-in provider have no accounts row, so member_id has no foreign key. See agents.
    "CREATE TABLE IF NOT EXISTS agent_tokens(id CHAR(36) PRIMARY KEY, token_hash CHAR(64) NOT NULL UNIQUE, member_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, name VARCHAR(255) NOT NULL, personal BOOLEAN NOT NULL, can_write BOOLEAN NOT NULL, created_at BIGINT NOT NULL, expires_at BIGINT NOT NULL, last_used_at BIGINT NULL, INDEX(member_id), INDEX(expires_at)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 20: browser sign-ins approved but not yet collected by the app, each for one minute.
    "CREATE TABLE IF NOT EXISTS agent_codes(code_hash CHAR(64) PRIMARY KEY, member_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, name VARCHAR(255) NOT NULL, client_hash CHAR(64) NOT NULL, redirect_uri TEXT NOT NULL, challenge VARCHAR(255) NOT NULL, can_write BOOLEAN NOT NULL, expires_at BIGINT NOT NULL, INDEX(member_id), INDEX(expires_at)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 21: definitions of shared items, such as category or teacher.
    "CREATE TABLE IF NOT EXISTS item_types(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 22: drafts of shared items. An item keeps its type for life.
    "CREATE TABLE IF NOT EXISTS items(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, type_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, data LONGTEXT NOT NULL, FOREIGN KEY(type_id) REFERENCES item_types(id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 23: the live version of each published item, with its type and media as published.
    "CREATE TABLE IF NOT EXISTS item_snapshots(item_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(item_id) REFERENCES items(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 24: the latest review of each item, as `reviews` holds for pages.
    "CREATE TABLE IF NOT EXISTS item_reviews(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(id) REFERENCES items(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 25: every publication and review event per item, as `page_history` holds for pages.
    "CREATE TABLE IF NOT EXISTS item_history(id BIGINT AUTO_INCREMENT PRIMARY KEY, item_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, data LONGTEXT NOT NULL, content LONGTEXT NULL, INDEX(item_id, id), FOREIGN KEY(item_id) REFERENCES items(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 26: which page or item directly references each item, per stored version of the source. See uses.
    "CREATE TABLE IF NOT EXISTS item_uses(item_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, source_kind VARCHAR(8) COLLATE utf8mb4_bin NOT NULL, source_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, state VARCHAR(8) COLLATE utf8mb4_bin NOT NULL, PRIMARY KEY(source_kind, source_id, state, item_id), INDEX(item_id, state), FOREIGN KEY(item_id) REFERENCES items(id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 27-29: a block became a component, and its definition a component type. 28 runs the
    // function of that name, because SQL cannot rename keys inside lists.
    "RENAME TABLE components TO component_types",
    "rename_stored_keys",
    "ALTER TABLE snapshots DROP COLUMN summary, ADD COLUMN summary JSON AS (JSON_REMOVE(data, '$.page.components', '$.template.regions', '$.component_types')) STORED",
    // 30: export folders from before that rename use format 1, which pull and push now reject.
    "DELETE FROM sync_base",
    // 31-32: when a page unpublishes by itself (Unix seconds). It belongs to the live version, so
    // it goes when that does. On a scheduled version, NULL keeps the expiry of the version before it.
    "ALTER TABLE snapshots ADD COLUMN unpublish_at BIGINT NULL, ADD COLUMN expiry_set_by VARCHAR(255) COLLATE utf8mb4_bin NULL, ADD INDEX(unpublish_at)",
    "ALTER TABLE scheduled_publications ADD COLUMN unpublish_at BIGINT NULL",
    // 33: one row, changed whenever live content changes. See cache.
    "CREATE TABLE IF NOT EXISTS live_version(id INT PRIMARY KEY, version CHAR(36) NOT NULL) ENGINE=InnoDB",
    // 34: drafts of deleted pages and items, until someone restores them or deletes them permanently. See trash.
    "CREATE TABLE IF NOT EXISTS trash(kind VARCHAR(8) COLLATE utf8mb4_bin NOT NULL, id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, data LONGTEXT NOT NULL, deleted_by VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, deleted_at BIGINT NOT NULL, PRIMARY KEY(kind, id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 35-36: the history of a page or item in the trash outlives its row. MySQL gave the keys these names.
    "ALTER TABLE page_history DROP FOREIGN KEY page_history_ibfk_1",
    "ALTER TABLE item_history DROP FOREIGN KEY item_history_ibfk_1",
    // 37: the member who last saved the draft. NULL for a push from Git, and for older saves.
    "ALTER TABLE draft_edits ADD COLUMN edited_by VARCHAR(255) COLLATE utf8mb4_bin NULL",
    // 38: news of a review goes to its own address, apart from changes to live content. See webhooks.
    "ALTER TABLE webhook_deliveries ADD COLUMN review BOOLEAN NOT NULL DEFAULT FALSE",
    // 39: the page each webhook is about, so its editor finds the latest one. Item events have none.
    "ALTER TABLE webhook_deliveries ADD COLUMN page_id VARCHAR(255) COLLATE utf8mb4_bin AS (JSON_UNQUOTE(JSON_EXTRACT(body, '$.page_id'))) STORED, ADD INDEX(page_id, seq)",
    // 40: an account has a password hash, or an issuer and subject for single sign-on.
    // `verified_at` is when the provider last vouched for it (Unix seconds). See auth::sso.
    "ALTER TABLE accounts MODIFY password_hash VARCHAR(255) NULL, ADD COLUMN issuer VARBINARY(255) NULL, ADD COLUMN subject VARBINARY(255) NULL, ADD COLUMN verified_at BIGINT NULL, ADD UNIQUE INDEX(issuer, subject)",
    // 41: what the hourly check with the provider needs: the token to ask with, and when to
    // ask next (Unix seconds), or NULL for never. See auth::sso.
    "ALTER TABLE accounts ADD COLUMN refresh_token BLOB NULL, ADD COLUMN check_at BIGINT NULL, ADD INDEX(check_at)",
    // 42-45: pages for members, kept so that a server from before them neither shows nor opens
    // one. It never writes the column, so its saves keep the setting; it never reads the table;
    // and `older_server`, which only its publications leave at 'public', makes MySQL refuse
    // them while the page is set to members. A row of `member_pages` makes MySQL refuse its
    // deletions, because its trash would forget whom the page is for. See audience.
    "ALTER TABLE pages ADD COLUMN audience VARCHAR(16) COLLATE utf8mb4_bin NOT NULL DEFAULT 'public', ADD UNIQUE INDEX id_audience(id, audience)",
    "CREATE TABLE IF NOT EXISTS member_snapshots(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL, summary JSON AS (JSON_REMOVE(data, '$.page.components', '$.template.regions', '$.component_types')) STORED, unpublish_at BIGINT NULL, expiry_set_by VARCHAR(255) COLLATE utf8mb4_bin NULL, INDEX(unpublish_at), FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "ALTER TABLE snapshots ADD COLUMN older_server VARCHAR(16) COLLATE utf8mb4_bin NULL DEFAULT 'public', ADD CONSTRAINT snapshots_not_for_members FOREIGN KEY(page_id, older_server) REFERENCES pages(id, audience) ON DELETE CASCADE",
    "CREATE TABLE IF NOT EXISTS member_pages(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, FOREIGN KEY(page_id) REFERENCES pages(id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 46-47: the page fields of live pages for everyone, for listings. A snapshot that a server
    // from before them inserts has no rows and says so. See live_fields.
    "CREATE TABLE IF NOT EXISTS live_fields(name VARCHAR(64) COLLATE utf8mb4_bin NOT NULL, value VARCHAR(255) COLLATE utf8mb4_0900_bin NOT NULL, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, PRIMARY KEY(name, value, page_id), INDEX(page_id, name), FOREIGN KEY(page_id) REFERENCES snapshots(page_id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    "ALTER TABLE snapshots ADD COLUMN indexed BOOLEAN NOT NULL DEFAULT FALSE, ADD INDEX(indexed)",
    // 48: the whole live version of a public page with components that not everyone sees. Its row
    // in `snapshots` has only what everyone sees, so public reads cannot show more. It goes when
    // that row does, also when an older server deletes it. See audience.
    "CREATE TABLE IF NOT EXISTS full_versions(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(page_id) REFERENCES snapshots(page_id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 49-55: finds the stored versions that use a media file. MySQL keeps these indexes, also when an
    // older server writes. See media_uses.
    "ALTER TABLE snapshots ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE member_snapshots ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE full_versions ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE scheduled_publications ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE item_snapshots ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE reviews ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.content.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.content.media[*].id')) AS CHAR(36) ARRAY)))",
    "ALTER TABLE item_reviews ADD INDEX media((CAST(IF(JSON_LENGTH(JSON_EXTRACT(data,'$.content.media[*].id'))>100,JSON_ARRAY('many'),JSON_EXTRACT(data,'$.content.media[*].id')) AS CHAR(36) ARRAY)))",
    // 56-57: the media that each draft uses, and whether an older server has saved it since. See media_uses.
    "ALTER TABLE pages ADD COLUMN media JSON NULL, ADD COLUMN media_revision BIGINT NULL, ADD COLUMN media_outdated BOOLEAN AS (NOT (JSON_VALUE(data,'$.revision' RETURNING SIGNED)<=>media_revision)) VIRTUAL, ADD INDEX media((CAST(IF(JSON_LENGTH(media)>100,JSON_ARRAY('many'),media) AS CHAR(36) ARRAY))), ADD INDEX(media_outdated)",
    "ALTER TABLE items ADD COLUMN media JSON NULL, ADD COLUMN media_revision BIGINT NULL, ADD COLUMN media_outdated BOOLEAN AS (NOT (JSON_VALUE(data,'$.revision' RETURNING SIGNED)<=>media_revision)) VIRTUAL, ADD INDEX media((CAST(IF(JSON_LENGTH(media)>100,JSON_ARRAY('many'),media) AS CHAR(36) ARRAY))), ADD INDEX(media_outdated)",
    // 58: the media fields of each definition as the lists of 56-57 were made with. An older server
    // may change a definition without listing the drafts again. See media_uses.
    "CREATE TABLE IF NOT EXISTS media_definitions(kind VARCHAR(32) COLLATE utf8mb4_bin NOT NULL, id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, fields LONGTEXT NOT NULL, PRIMARY KEY(kind, id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    // 59: what each open tab of the admin shows. No foreign key to pages or items, because MySQL's
    // check of it would wait for a running save. See activity.
    "CREATE TABLE IF NOT EXISTS open_tabs(member_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, tab CHAR(36) COLLATE utf8mb4_bin NOT NULL, kind VARCHAR(8) COLLATE utf8mb4_bin NOT NULL, open_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, seen_at BIGINT NOT NULL, PRIMARY KEY(member_id, tab)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
];

/// Migration 28. Renames the keys by their place in the document, because editors may
/// have fields named `blocks` or `components`. Keys already renamed stay as they are.
fn rename_stored_keys(conn: &mut PooledConn) -> Result<()> {
    fn rename(object: &mut Value, old: &str, new: &str) {
        if let Some(object) = object.as_object_mut()
            && let Some(value) = object.remove(old)
        {
            object.insert(new.into(), value);
        }
    }
    fn each(value: &mut Value, key: &str, old: &str, new: &str) {
        for entry in value[key].as_array_mut().into_iter().flatten() {
            rename(entry, old, new);
        }
    }
    fn page(page: &mut Value) {
        rename(page, "blocks", "components");
        each(page, "components", "component_id", "type_id");
    }
    fn template(template: &mut Value) {
        each(
            template,
            "regions",
            "allowed_components",
            "allowed_component_types",
        );
    }
    fn content(content: &mut Value) {
        page(&mut content["page"]);
        template(&mut content["template"]);
        rename(content, "components", "component_types");
    }
    type Rename = fn(&mut Value);
    let stored: [(&str, &str, &str, Rename); 6] = [
        ("pages", "id", "data", page),
        ("templates", "id", "data", template),
        ("snapshots", "page_id", "data", content),
        ("scheduled_publications", "page_id", "data", content),
        ("page_history", "id", "content", content),
        ("reviews", "id", "data", |review| {
            content(&mut review["content"])
        }),
    ];
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(db_error)?;
    for (table, key, column, rename) in stored {
        // One document at a time, since a history can outgrow memory.
        let ids: Vec<String> = tx
            .query(format!(
                "SELECT CAST({key} AS CHAR) FROM {table} WHERE {column} IS NOT NULL"
            ))
            .map_err(db_error)?;
        for id in ids {
            let raw: String = tx
                .exec_first(
                    format!("SELECT {column} FROM {table} WHERE {key}=?"),
                    (&id,),
                )
                .map_err(db_error)?
                .ok_or_else(ApiError::not_found)?;
            let mut document: Value = parse(&raw)?;
            rename(&mut document);
            tx.exec_drop(
                format!("UPDATE {table} SET {column}=? WHERE {key}=?"),
                (json(&document)?, id),
            )
            .map_err(db_error)?;
        }
    }
    tx.commit().map_err(db_error)
}

/// Whether `error` says that a schema change is already in place, because a server stopped
/// after MySQL committed it and before recording it.
fn is_applied(conn: &mut PooledConn, statement: &str, error: &mysql::Error) -> bool {
    let code = |error: &mysql::Error| match error {
        mysql::Error::MySqlError(error) => error.code,
        _ => 0,
    };
    match code(error) {
        1060 | 1061 => true, // the column or index to add exists
        1091 => true,        // the column to drop is gone
        // The new table name exists. The rename is done only if the old one is gone.
        1050 => statement
            .strip_prefix("RENAME TABLE ")
            .and_then(|names| names.split(' ').next())
            .and_then(|old| {
                conn.query_drop(format!("SELECT 1 FROM {old} LIMIT 1"))
                    .err()
            })
            .is_some_and(|error| code(&error) == 1146),
        _ => false,
    }
}

pub(crate) fn migrate(db: &Pool) -> Result<()> {
    let mut conn = db.get_conn().map_err(db_error)?;
    for statement in [
        "CREATE TABLE IF NOT EXISTS cms_lock(id INT PRIMARY KEY) ENGINE=InnoDB",
        "INSERT IGNORE INTO cms_lock(id) VALUES(1)",
        "CREATE TABLE IF NOT EXISTS schema_migrations(version INT PRIMARY KEY) ENGINE=InnoDB",
    ] {
        conn.query_drop(statement).map_err(db_error)?;
    }
    // DDL commits implicitly, which would release a lock taken on the same
    // connection. Hold the shared lock row on `lock` and migrate on `conn`.
    let mut lock = db.get_conn().map_err(db_error)?.unwrap();
    // It sends nothing while a long schema change runs on `conn`.
    lock.query_drop("SET SESSION wait_timeout=DEFAULT")
        .map_err(db_error)?;
    let mut tx = lock
        .start_transaction(TxOpts::default())
        .map_err(db_error)?;
    tx.query_drop("SELECT id FROM cms_lock WHERE id=1 FOR UPDATE")
        .map_err(db_error)?;
    let applied: usize = conn
        .query_first("SELECT COALESCE(MAX(version), 0) FROM schema_migrations")
        .map_err(db_error)?
        .unwrap();
    for (index, statement) in MIGRATIONS.iter().enumerate().skip(applied) {
        if *statement == "rename_stored_keys" {
            rename_stored_keys(&mut conn)?;
        } else if let Err(error) = conn.query_drop(statement)
            && !(index == applied && is_applied(&mut conn, statement, &error))
        {
            return Err(db_error(error));
        }
        conn.exec_drop(
            "INSERT INTO schema_migrations(version) VALUES(?)",
            (index + 1,),
        )
        .map_err(db_error)?;
    }
    tx.commit().map_err(db_error)
}

/// Every definition, and the page and item drafts too when `content` is set.
pub(crate) fn load_data(db: &mut impl Queryable, content: bool) -> Result<StoredData> {
    let (pages, items) = if content {
        (
            load_whole_table(db, "pages")?,
            load_whole_table(db, "items")?,
        )
    } else {
        Default::default()
    };
    Ok(StoredData {
        pages,
        items,
        item_types: load_all(db)?,
        templates: load_all(db)?,
        component_types: load_all(db)?,
    })
}

/// Selects a page draft. A server from before audiences drops the audience from the JSON when
/// it saves, so the column decides whether the page is public. Groups are only in the JSON, and
/// a page that says `public` there but not in the column is for all members. The column is
/// `parts` for a public page with components that not everyone sees. When such a server has
/// dropped who sees them, the page is for members until an editor looks at it. Every query
/// that loads a whole `Page` must use this, which `scripts/check` tests.
pub(crate) const PAGE_DATA: &str = r#"IF(audience='public' OR (audience='parts' AND (data LIKE '%"shown_to":%' OR data LIKE '%"version_of":%')) OR JSON_TYPE(JSON_EXTRACT(data, '$.audience'))<=>'OBJECT', data, JSON_SET(data, '$.audience', 'members'))"#;

/// A row for each ID in a JSON list, to join a table on. The text of the query is the same for any
/// number of IDs, so each connection prepares it once, and a list may hold more IDs than the
/// 65,535 `?` that MySQL allows in one query.
pub(crate) const IDS: &str =
    "JSON_TABLE(?,'$[*]' COLUMNS(id VARCHAR(255) COLLATE utf8mb4_bin PATH '$')) ids";

/// What to select for the JSON of the rows of `table`.
pub(crate) fn data_of(table: &str) -> &'static str {
    if table == "pages" { PAGE_DATA } else { "data" }
}

/// Every row of a table that grows with the site, such as `pages`, `items` or `reviews`, so
/// each call gets slower with it. `definitions::load_all` loads the few definitions.
pub(crate) fn load_whole_table<T: serde::de::DeserializeOwned>(
    db: &mut impl Queryable,
    table: &str,
) -> Result<Vec<T>> {
    let data = data_of(table);
    load_matching(
        db,
        &format!("SELECT {data} FROM {table} ORDER BY id"),
        |_| true,
    )
}

/// The `data` that `query` selects whose text passes `matches`. Parsing a row costs far more
/// than searching its text, so a caller that needs a few rows gives a check that lets
/// those through, and then checks the parsed values itself.
pub(crate) fn load_matching<T: serde::de::DeserializeOwned>(
    db: &mut impl Queryable,
    query: &str,
    matches: impl Fn(&str) -> bool,
) -> Result<Vec<T>> {
    let mut found = Vec::new();
    // Parses each row as it arrives, so the stored text is never all in memory.
    let rows = db.query_iter(query).map_err(db_error)?;
    for row in rows {
        let raw: String = mysql::from_row(row.map_err(db_error)?);
        if matches(&raw) {
            found.push(parse(&raw)?);
        }
    }
    Ok(found)
}

/// The rows of `table` that hold one of `ids` as a whole value anywhere, which every
/// reference is.
pub(crate) fn load_naming<T: serde::de::DeserializeOwned>(
    db: &mut impl Queryable,
    table: &str,
    ids: &HashSet<&str>,
) -> Result<Vec<T>> {
    let quoted = ids.iter().map(json).collect::<Result<Vec<_>>>()?;
    let data = data_of(table);
    load_matching(
        db,
        &format!("SELECT {data} FROM {table} ORDER BY id"),
        |raw| quoted.iter().any(|id| raw.contains(id)),
    )
}

pub(crate) fn require_page(db: &mut impl Queryable, id: &PageId) -> Result<Page> {
    load_one(db, "pages", id.as_str())
}

pub(crate) fn require_template(db: &mut impl Queryable, id: &TemplateId) -> Result<Template> {
    load_one(db, "templates", id.as_str())
}

pub(crate) fn require_component_type(
    db: &mut impl Queryable,
    id: &ComponentTypeId,
) -> Result<ComponentType> {
    load_one(db, "component_types", id.as_str())
}

pub(crate) fn load_one<T: serde::de::DeserializeOwned>(
    db: &mut impl Queryable,
    table: &str,
    id: &str,
) -> Result<T> {
    let data = data_of(table);
    let raw: Option<String> = db
        .exec_first(format!("SELECT {data} FROM {table} WHERE id=?"), (id,))
        .map_err(db_error)?;
    parse(&raw.ok_or_else(ApiError::not_found)?)
}

pub(crate) fn json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|error| {
        eprintln!("serialization failed: {error}");
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "serialization failed".into(),
        )
    })
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(|error| {
        // The message can quote stored content. Log what and where, never the value.
        eprintln!(
            "stored {} is invalid: {:?} error at line {}, column {}",
            std::any::type_name::<T>(),
            error.classify(),
            error.line(),
            error.column()
        );
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "stored data is invalid".into(),
        )
    })
}

pub(crate) fn db_error(error: mysql::Error) -> ApiError {
    // Server messages can contain submitted content. Log codes, never SQL or values.
    match &error {
        mysql::Error::MySqlError(error) => eprintln!(
            "MySQL operation failed: code={}, state={}",
            error.code, error.state
        ),
        mysql::Error::IoError(error) => eprintln!(
            "MySQL I/O failed: kind={:?}, os_code={:?}",
            error.kind(),
            error.raw_os_error()
        ),
        _ => eprintln!("MySQL operation failed: driver or protocol error"),
    }
    if !matches!(error, mysql::Error::MySqlError(_)) {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

pub(crate) fn constraint_error(error: mysql::Error) -> ApiError {
    if matches!(&error, mysql::Error::MySqlError(error) if error.code == 1062) {
        ApiError::conflict("id or slug already exists")
    } else {
        db_error(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancelled_requests_keep_their_database_slot_until_work_finishes() {
        // An empty pool is sufficient: this test never connects to a database.
        let db = Database::with_jobs(
            Pool::new(Opts::from_url("mysql://127.0.0.1/test?pool_min=0&pool_max=1").unwrap())
                .unwrap(),
            [1, 1, 1],
        );
        let (started, ready) = tokio::sync::oneshot::channel();
        let (finish, wait) = std::sync::mpsc::channel();
        let running = {
            let db = db.clone();
            tokio::spawn(async move {
                db.blocking(slot(&db.editorial, EDITORIAL_WAIT).await?, move |_| {
                    started.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    Ok(())
                })
                .await
            })
        };
        ready.await.unwrap();
        running.abort();
        assert!(running.await.unwrap_err().is_cancelled());
        tokio::time::pause();
        let (full, ()) = tokio::join!(
            slot(&db.editorial, EDITORIAL_WAIT),
            tokio::time::advance(EDITORIAL_WAIT * 2)
        );
        assert_eq!(full.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        tokio::time::resume();
        finish.send(()).unwrap();
        let permit = tokio::time::timeout(Duration::from_secs(2), db.editorial.acquire())
            .await
            .unwrap()
            .unwrap();
        drop(permit);
        assert_eq!(
            db.blocking(slot(&db.editorial, EDITORIAL_WAIT).await.unwrap(), |_| Ok(
                42
            ))
            .await
            .unwrap(),
            42
        );
    }
}
