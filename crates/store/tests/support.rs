//! A real Postgres per test, in its own schema.
//!
//! `docker/compose.yml` runs the real thing, so it does not get mocked
//! (`AGENTS.md`, **Testing**). A schema per test rather than a database per
//! test: creation is fast, teardown is one `DROP SCHEMA CASCADE`, and the
//! product migrations run on top of `apps/auth`'s because `file` references
//! `organization`.

#![allow(dead_code)]

use std::path::PathBuf;
use tokio_postgres::{Client, NoTls};

pub(crate) fn database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://fresh:fresh@localhost:5433/fresh".to_owned())
}

fn repo_root() -> PathBuf {
    // crates/store/tests -> repo root
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crate sits two levels under the root")
        .to_path_buf()
}

/// A connected client whose `search_path` is a schema of its own.
pub(crate) struct TestDb {
    pub client: Client,
    schema: String,
}

impl TestDb {
    /// Set up `label`'s schema with both migration sets applied.
    ///
    /// # Panics
    /// If Postgres is unreachable — which is a failure, not a skip. A silently
    /// skipped integration suite reads exactly like a passing one.
    pub(crate) async fn new(label: &str) -> Self {
        let schema = format!("t_store_{label}_{}", std::process::id());

        let admin = connect(&database_url()).await;
        admin
            .batch_execute(&format!(
                "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema};"
            ))
            .await
            .expect("create schema");

        let client = connect(&database_url()).await;
        client
            .batch_execute(&format!("SET search_path TO {schema}"))
            .await
            .expect("set search_path");

        let root = repo_root();
        // apps/auth's tables first: `file` references `organization`, and the
        // foreign key is the point — a file in a workspace that does not exist
        // should be impossible, not merely unlikely.
        for dir in ["apps/auth/migrations", "apps/api/migrations"] {
            let mut entries: Vec<_> = std::fs::read_dir(root.join(dir))
                .unwrap_or_else(|e| panic!("reading {dir}: {e}"))
                .filter_map(std::result::Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "sql"))
                .collect();
            entries.sort();
            for path in entries {
                let sql = std::fs::read_to_string(&path).expect("read migration");
                client
                    .batch_execute(&sql)
                    .await
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            }
        }

        Self { client, schema }
    }

    /// A workspace with an owner, which every file needs to hang from.
    pub(crate) async fn seed_workspace(&self) -> (String, String) {
        let user_id = uuid();
        let org_id = uuid();
        self.client
            .execute(
                r#"INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
                   VALUES ($1, 'Test Person', $2, true, now(), now())"#,
                // The whole id, not a prefix: two workspaces seeded in the same
                // millisecond shared an 8-character prefix and collided on the
                // unique email index.
                &[&user_id, &format!("{user_id}@example.test")],
            )
            .await
            .expect("seed user");
        self.client
            .execute(
                r#"INSERT INTO organization (id, name, slug, "createdAt") VALUES ($1, 'Test workspace', $2, now())"#,
                &[&org_id, &format!("ws-{org_id}")],
            )
            .await
            .expect("seed organization");
        self.client
            .execute(
                r#"INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
                   VALUES ($1, $2, $3, 'owner', now())"#,
                &[&uuid(), &org_id, &user_id],
            )
            .await
            .expect("seed member");
        (org_id, user_id)
    }

    pub(crate) async fn drop(self) {
        let admin = connect(&database_url()).await;
        let _ = admin
            .batch_execute(&format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema))
            .await;
    }
}

pub(crate) async fn connect(url: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(url, NoTls)
        .await
        .unwrap_or_else(|e| {
            panic!("Postgres on 5433 is required for these tests — run `just db-up`. ({e})")
        });
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

/// Ids are opaque strings in the schema, so the test helper does not need a
/// uuid crate to make one.
pub(crate) fn uuid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{nanos:x}{counter:04x}")
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
