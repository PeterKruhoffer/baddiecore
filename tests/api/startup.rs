//! Starting and stopping the server, upgrading its database, and its MySQL connections.
use super::*;

fn schema(url: &str) -> Vec<(String, String)> {
    let mut conn = Pool::new(Opts::from_url(url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let tables: Vec<String> = conn
        .query("SELECT table_name FROM information_schema.tables WHERE table_schema=DATABASE() ORDER BY table_name")
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let (name, ddl): (String, String) = conn
                .query_first(format!("SHOW CREATE TABLE `{table}`"))
                .unwrap()
                .unwrap();
            (name, ddl)
        })
        .collect()
}

#[test]
fn databases_from_before_versioning_upgrade_to_the_current_schema() {
    let fresh = TestDatabase::new();
    drop(AppState::open(&fresh.url, Some(PASSWORD.into()), false, memory()).unwrap());

    // The schema and data formats from before migrations existed. Keep this fixture unchanged.
    let old = TestDatabase::new();
    let pool = Pool::new(Opts::from_url(&old.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    for statement in [
        "CREATE TABLE IF NOT EXISTS cms_lock(id INT PRIMARY KEY) ENGINE=InnoDB",
        "INSERT IGNORE INTO cms_lock(id) VALUES(1)",
        "CREATE TABLE IF NOT EXISTS components(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS templates(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS pages(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS snapshots(page_id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, slug VARBINARY(2048) NOT NULL UNIQUE, data LONGTEXT NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS route_aliases(slug VARBINARY(2048) PRIMARY KEY, page_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, FOREIGN KEY(page_id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS organization(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS sync_base(path VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, hash CHAR(64) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS reviews(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, data LONGTEXT NOT NULL, FOREIGN KEY(id) REFERENCES pages(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS accounts(id VARCHAR(255) COLLATE utf8mb4_bin PRIMARY KEY, password_hash VARCHAR(255) NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS sessions(token_hash CHAR(64) PRIMARY KEY, account_id VARCHAR(255) COLLATE utf8mb4_bin NOT NULL, expires_at BIGINT NOT NULL, FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "INSERT INTO sync_base(path,hash) VALUES('components/old.yaml',REPEAT('a',64))",
    ] {
        conn.query_drop(statement).unwrap();
    }
    // Fields named like the old keys belong to the editors, on the page and inside a component.
    let kinds = json!([{"name":"blocks","kind":"text"}, {"name":"component_id","kind":"text"}]);
    let values = json!({"blocks":"Tower blocks", "component_id":"c-1"});
    let component =
        json!({"id":"text", "name":"Text", "description":"", "renderer":"text", "fields":kinds});
    let template = json!({"id":"homepage", "name":"Homepage", "description":"", "fields":kinds,
        "regions":[{"name":"main", "allowed_components":["text"], "max_components":3}]});
    let page = json!({"id":"home", "title":"Home", "slug":"/", "template_id":"homepage", "fields":values,
        "blocks":[{"id":"a", "component_id":"text", "region":"main", "fields":values}],
        "revision":1, "published_revision":1});
    let content = json!({"page":page, "template":template, "components":[component]});
    let review = json!({"id":"home", "submission_id":"s", "content":content, "submitted_by":"admin",
        "status":"approved", "feedback":"", "reviewed_by":"admin"});
    for (statement, data) in [
        (
            "INSERT INTO components(id,data) VALUES('text',?)",
            &component,
        ),
        (
            "INSERT INTO templates(id,data) VALUES('homepage',?)",
            &template,
        ),
        (
            "INSERT INTO pages(id,slug,data) VALUES('home','/',?)",
            &page,
        ),
        (
            "INSERT INTO snapshots(page_id,slug,data) VALUES('home','/',?)",
            &content,
        ),
        ("INSERT INTO reviews(id,data) VALUES('home',?)", &review),
    ] {
        conn.exec_drop(statement, (data.to_string(),)).unwrap();
    }

    // Two instances upgrading at once must apply each migration exactly once.
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                drop(AppState::open(&old.url, Some(PASSWORD.into()), false, memory()).unwrap())
            });
        }
    });
    assert_eq!(schema(&old.url), schema(&fresh.url));
    let versions = "SELECT version FROM schema_migrations ORDER BY version";
    let fresh_versions: Vec<i64> = Pool::new(Opts::from_url(&fresh.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query(versions)
        .unwrap();
    assert!(!fresh_versions.is_empty());
    assert_eq!(conn.query::<i64, _>(versions).unwrap(), fresh_versions);
    let mut stored = |query: &str| -> Value {
        serde_json::from_str(&conn.query_first::<String, _>(query).unwrap().unwrap()).unwrap()
    };
    let draft = stored("SELECT data FROM pages");
    assert_eq!(
        draft["components"],
        json!([{"id":"a", "type_id":"text", "region":"main", "fields":values}])
    );
    assert_eq!(draft["fields"], values);
    assert!(draft.get("blocks").is_none());
    let live = stored("SELECT data FROM snapshots");
    assert_eq!(live["page"], draft);
    assert_eq!(live["component_types"], json!([component]));
    assert_eq!(live["template"], stored("SELECT data FROM templates"));
    assert_eq!(
        live["template"]["regions"],
        json!([{"name":"main", "allowed_component_types":["text"], "max_components":3}])
    );
    assert_eq!(stored("SELECT data FROM reviews")["content"], live);
    // Old export folders have another format, so nothing may count as already synced.
    assert_eq!(
        conn.query_first::<i64, _>("SELECT COUNT(*) FROM sync_base")
            .unwrap(),
        Some(0)
    );
}

#[test]
fn an_upgrade_interrupted_after_any_schema_change_continues_at_the_next_start() {
    let fresh = TestDatabase::new();
    drop(AppState::open(&fresh.url, Some(PASSWORD.into()), false, memory()).unwrap());
    let db = TestDatabase::new();
    let mut conn = db.admin.get_conn().unwrap();
    let name = &db.name;
    conn.query_drop(format!(
        "CREATE TABLE `{name}`.schema_migrations(version INT PRIMARY KEY) ENGINE=InnoDB"
    ))
    .unwrap();
    let last: i64 = conn
        .query_first(format!(
            "SELECT MAX(version) FROM `{}`.schema_migrations",
            fresh.name
        ))
        .unwrap()
        .unwrap();
    // MySQL commits a schema change at once, so a server can stop before it records the
    // change. Refusing the record leaves the database exactly as that does.
    for version in 1..=last {
        conn.query_drop(format!("DROP TRIGGER IF EXISTS `{name}`.stop"))
            .unwrap();
        conn.query_drop(format!(
            "CREATE TRIGGER `{name}`.stop BEFORE INSERT ON `{name}`.schema_migrations FOR EACH ROW \
             IF NEW.version={version} THEN SIGNAL SQLSTATE '45000'; END IF"
        ))
        .unwrap();
        assert!(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).is_err());
        let applied: Option<i64> = conn
            .query_first(format!(
                "SELECT COALESCE(MAX(version),0) FROM `{name}`.schema_migrations"
            ))
            .unwrap();
        assert_eq!(applied, Some(version - 1), "stuck at migration {version}");
    }
    conn.query_drop(format!("DROP TRIGGER `{name}`.stop"))
        .unwrap();
    drop(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap());
    assert_eq!(schema(&db.url), schema(&fresh.url));
}

#[test]
fn startup_requires_a_connection_for_every_database_job() {
    let db = TestDatabase::new();
    let small = db.url.replace("pool_max=32", "pool_max=31");
    let error = AppState::open(&small, Some(PASSWORD.into()), false, memory())
        .err()
        .expect("pool_max=31 was accepted");
    assert!(
        error.contains("pool_max") && error.contains("32"),
        "{error}"
    );
    // Without pool_max the driver default of 100 applies.
    let default = db.url.split('?').next().unwrap();
    drop(AppState::open(default, Some(PASSWORD.into()), false, memory()).unwrap());
}

#[tokio::test]
async fn connections_mysql_closed_while_idle_are_replaced() {
    let db = TestDatabase::new();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap(),
        tempfile::tempdir().unwrap().path(),
    );
    let health = || call(&app, "GET", "/health", None, None::<&Value>);
    assert_eq!(health().await.status(), StatusCode::OK);
    // As MySQL does after wait_timeout or a restart.
    let mut admin = db.admin.get_conn().unwrap();
    let ids: Vec<u64> = admin
        .exec(
            "SELECT id FROM information_schema.processlist WHERE db=?",
            (&db.name,),
        )
        .unwrap();
    assert!(!ids.is_empty());
    for id in ids {
        admin.query_drop(format!("KILL {id}")).unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(health().await.status(), StatusCode::OK);
}

/// The program itself, with its output piped to the test.
fn server(database: &str, bind: &str, media: &std::path::Path) -> std::process::Command {
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_baddiecore"));
    server
        .env("DATABASE_URL", database)
        .env("BADDIE_BIND", bind)
        .env("BADDIE_ADMIN_PASSWORD", PASSWORD)
        .env("BADDIE_MEDIA_STORE", format!("file://{}", media.display()))
        .stdout(std::process::Stdio::piped());
    server
}

#[test]
fn a_server_that_starts_before_mysql_waits_for_it() {
    use std::io::{BufRead, BufReader};
    let db = TestDatabase::new();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap();
    drop(free);
    let mut url = url::Url::parse(&db.url).unwrap();
    url.set_port(Some(address.port())).unwrap();
    let media = tempfile::tempdir().unwrap();
    let mut server = server(url.as_str(), "127.0.0.1:0", media.path())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(server.stderr.take().unwrap());
    let mut line = String::new();
    log.read_line(&mut line).unwrap();
    assert!(line.starts_with("waiting for MySQL"), "{line}");
    let _mysql = LossyMySql::on(std::net::TcpListener::bind(address).unwrap(), &db);
    line.clear();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    server.kill().unwrap();
    server.wait().unwrap();
    assert!(line.starts_with("listening"), "{line}");
}

/// Tells the server to stop, and returns whether it did so in time and without an error.
#[cfg(unix)]
fn stops(mut server: std::process::Child) -> bool {
    use std::time::{Duration, Instant};
    let pid = server.id().to_string();
    let told = std::process::Command::new("kill").arg(pid).status();
    assert!(told.unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(8);
    let stopped = loop {
        match server.try_wait().unwrap() {
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            stopped => break stopped,
        }
    };
    let _ = server.kill();
    let _ = server.wait();
    stopped.is_some_and(|status| status.success())
}

/// Until the old server stops, a deploy on one machine cannot start the new one.
#[cfg(unix)]
#[test]
fn a_stalled_visitor_does_not_keep_the_server_from_stopping() {
    use std::io::{BufRead, BufReader, Write};
    let db = TestDatabase::new();
    let media = tempfile::tempdir().unwrap();
    // Dropping the listener frees a port that nothing else uses.
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut server = server(&db.url, &address.to_string(), media.path())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("listening"), "{line}");
    let mut visitor = std::net::TcpStream::connect(address).unwrap();
    visitor.write_all(b"GET / HTTP/1.1\r\nHo").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(stops(server), "still running after 8 seconds, or failed");
}

/// A deploy that is replaced or cancelled at once stops a server that has only just started.
#[cfg(unix)]
#[test]
fn a_server_told_to_stop_while_it_starts_stops() {
    use std::io::Read;
    let db = TestDatabase::new();
    let media = tempfile::tempdir().unwrap();
    let mut server = server(&db.url, "127.0.0.1:0", media.path())
        .spawn()
        .unwrap();
    // The first byte of "listening", which the server prints before it serves.
    let mut stdout = server.stdout.take().unwrap();
    stdout.read_exact(&mut [0]).unwrap();
    assert!(stops(server), "still running after 8 seconds, or failed");
}

/// Without probes, a job whose MySQL machine vanished would hold its slot for good.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn idle_mysql_connections_are_probed() {
    let app = setup().await;
    let mysql = LossyMySql::new(&app.db);
    let port = url::Url::parse(&mysql.url).unwrap().port().unwrap();
    let _state = AppState::open(&mysql.url, None, false, memory()).unwrap();
    // Fields: number, local address, remote address, state, queues, then the running timer,
    // which is 02 for keepalive.
    let sockets = std::fs::read_to_string("/proc/net/tcp").unwrap();
    let timers: Vec<&str> = sockets
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields[2].ends_with(&format!(":{port:04X}")) && fields[3] == "01")
        .map(|fields| &fields[5][..2])
        .collect();
    assert!(
        !timers.is_empty() && timers.iter().all(|timer| *timer == "02"),
        "{timers:?}"
    );
}

/// A server whose machine dies during a save holds the CMS lock until MySQL ends its
/// connection, and until then no other server can save.
#[tokio::test]
async fn mysql_soon_ends_the_save_of_a_server_that_died() {
    let app = setup().await;
    let mut conn = app.db.admin.get_conn().unwrap();
    let name = &app.db.name;
    for statement in [
        format!("CREATE TABLE `{name}`.seen(seconds INT)"),
        format!(
            "CREATE TRIGGER `{name}`.seen BEFORE INSERT ON `{name}`.pages FOR EACH ROW \
             INSERT INTO seen(seconds) VALUES(@@SESSION.wait_timeout)"
        ),
    ] {
        conn.query_drop(statement).unwrap();
    }
    create_test_page(&app, "/saved").await;
    let seconds: Option<u32> = conn
        .query_first(format!("SELECT seconds FROM `{name}`.seen"))
        .unwrap();
    assert!(seconds.is_some_and(|seconds| seconds <= 60), "{seconds:?}");
}

#[test]
fn failed_seed_rolls_back_all_inserts() {
    let db = TestDatabase::new();
    drop(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).unwrap());
    let pool = Pool::new(Opts::from_url(&db.url).unwrap()).unwrap();
    let mut conn = pool.get_conn().unwrap();
    for statement in [
        "DELETE FROM pages",
        "DELETE FROM templates",
        "DELETE FROM component_types",
        "INSERT INTO templates(id,data) VALUES('homepage','{}')",
    ] {
        conn.query_drop(statement).unwrap();
    }
    assert!(AppState::open(&db.url, Some(PASSWORD.into()), false, memory()).is_err());
    assert_eq!(
        conn.query_first::<i64, _>("SELECT COUNT(*) FROM component_types")
            .unwrap(),
        Some(0)
    );
}
