//! A database of its own for each test, dropped afterwards.
use mysql::{Opts, Pool, prelude::Queryable};

pub struct TestDatabase {
    pub admin: Pool,
    pub name: String,
    pub url: String,
}

impl TestDatabase {
    pub fn new() -> Self {
        let base = std::env::var("TEST_DATABASE_URL")
            .expect("Set TEST_DATABASE_URL to a disposable MySQL server URL without a database or query string");
        let opts = Opts::from_url(&base).expect("invalid TEST_DATABASE_URL");
        assert!(opts.get_db_name().is_none() && !base.contains('?'));
        // Tests create several independent app/CLI pools in parallel. Keep idle
        // connections at zero rather than exhausting MySQL's default limit.
        // AppState requires room for 32 concurrent jobs.
        let admin =
            Pool::new(Opts::from_url(&format!("{base}?pool_min=0&pool_max=4")).unwrap()).unwrap();
        // MariaDB and other MySQL versions accept SQL that MySQL 8.4 rejects, and the reverse,
        // so a pass against them says nothing about CI or production.
        let version: String = admin
            .get_conn()
            .unwrap()
            .query_first("SELECT VERSION()")
            .unwrap()
            .unwrap();
        assert!(
            version.starts_with("8.4.") && !version.contains("MariaDB"),
            "TEST_DATABASE_URL must point at MySQL 8.4, as CI does, not {version}; rerun with CHECK_MYSQL=docker"
        );
        let pool_query = "pool_min=0&pool_max=32";
        let name = format!("baddie_test_{}", uuid::Uuid::new_v4().simple());
        admin
            .get_conn()
            .unwrap()
            .query_drop(format!("CREATE DATABASE `{name}`"))
            .unwrap();
        let url = format!("{}/{name}?{pool_query}", base.trim_end_matches('/'));
        Self { admin, name, url }
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        self.admin
            .get_conn()
            .unwrap()
            .query_drop(format!("DROP DATABASE `{}`", self.name))
            .unwrap();
    }
}
