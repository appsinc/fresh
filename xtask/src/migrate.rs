//! `cargo xtask migrate` — bring a database to the current schema.
//!
//! **Why this exists when `apps/auth` already has a migration runner.**
//! That one is a bun script and it applies `apps/auth/migrations` only.
//! `apps/api` owns its own migrations (`0014-system-design.md`) and **had no
//! runner at all** — `apps/api/migrations/0001_documents.sql` was applied by
//! exactly one thing in the repository, a private helper inside
//! `crates/store/tests`, and never to a database a Worker could reach. That is
//! why `apps/api` had no integration tests: there was nowhere to run them.
//!
//! Both sets land in one database, in dependency order: `apps/auth`'s first,
//! because `file` references `organization` and the foreign key is the point.
//!
//! **One ledger, shared with the bun runner.** Both record into
//! `schema_migration` keyed by filename, so whichever runs first wins and the
//! other skips. The filenames are distinct across the two directories, so there
//! is nothing to collide.
//!
//! No dependencies, like the rest of xtask: it shells out to `psql`, preferring
//! one on `PATH` and falling back to the one inside the Docker container, so a
//! machine with no Postgres client still works.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Migration directories, in the order they must be applied.
const DIRS: [&str; 2] = ["apps/auth/migrations", "apps/api/migrations"];

pub(crate) const DEFAULT_URL: &str = "postgresql://fresh:fresh@localhost:5433/fresh";

const LEDGER: &str = "CREATE TABLE IF NOT EXISTS schema_migration (\
     name TEXT PRIMARY KEY, applied_at TIMESTAMPTZ NOT NULL DEFAULT now())";

/// How we reach `psql`.
enum Psql {
    /// On `PATH`, talking to a URL.
    Local(String),
    /// Inside the compose container, talking to its own socket.
    Docker { compose: PathBuf },
}

impl Psql {
    /// Prefer a local client; fall back to the container's.
    fn find(root: &Path, url: &str) -> Result<Self, String> {
        if which("psql") {
            return Ok(Self::Local(url.to_owned()));
        }
        let compose = root.join("docker/compose.yml");
        if compose.exists() && which("docker") {
            return Ok(Self::Docker { compose });
        }
        Err("no `psql` on PATH and no Docker to borrow one from — \
             install the Postgres client or run `just db-up`"
            .to_owned())
    }

    /// Run one SQL script, failing on the first error rather than carrying on.
    fn run(&self, sql: &str) -> Result<String, String> {
        let mut command = match self {
            Self::Local(url) => {
                let mut c = Command::new("psql");
                c.args([url, "-v", "ON_ERROR_STOP=1", "-X", "-q", "-f", "-"]);
                c
            }
            Self::Docker { compose } => {
                let mut c = Command::new("docker");
                c.args(["compose", "-f"]);
                c.arg(compose);
                c.args([
                    "exec",
                    "-T",
                    "postgres",
                    "psql",
                    "-U",
                    "fresh",
                    "-d",
                    "fresh",
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-X",
                    "-q",
                    "-f",
                    "-",
                ]);
                c
            }
        };

        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("starting psql: {e}"))?;

        use std::io::Write;
        child
            .stdin
            .take()
            .ok_or("psql stdin")?
            .write_all(sql.as_bytes())
            .map_err(|e| format!("writing to psql: {e}"))?;

        let out = child
            .wait_with_output()
            .map_err(|e| format!("waiting for psql: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}

fn which(binary: &str) -> bool {
    Command::new(binary)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Apply every unapplied migration. Returns the names applied by this call.
///
/// # Errors
/// A migration that fails leaves the ledger untouched for that file, because
/// each one is applied and recorded in a single transaction.
pub(crate) fn run(root: &Path, url: &str) -> Result<Vec<String>, String> {
    let psql = Psql::find(root, url)?;
    psql.run(LEDGER)?;

    let done = psql.run("\\pset tuples_only on\nSELECT name FROM schema_migration")?;
    let done: Vec<&str> = done
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    let mut applied = Vec::new();
    for dir in DIRS {
        let path = root.join(dir);
        if !path.exists() {
            return Err(format!("{dir} does not exist"));
        }
        for file in sql_files(&path)? {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("migration filename")?
                .to_owned();
            if done.contains(&name.as_str()) {
                continue;
            }
            let sql = std::fs::read_to_string(&file)
                .map_err(|e| format!("reading {}: {e}", file.display()))?;

            // One transaction per migration, like the bun runner. A
            // half-applied migration is worse than an unapplied one: the next
            // run starts from a schema nobody has ever described.
            let script = format!(
                "BEGIN;\n{sql}\nINSERT INTO schema_migration (name) VALUES ('{name}');\nCOMMIT;"
            );
            psql.run(&script)
                .map_err(|e| format!("migration {name} failed: {e}"))?;
            applied.push(name);
        }
    }
    Ok(applied)
}

fn sql_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "sql"))
        .collect();
    files.sort();
    Ok(files)
}

/// `DATABASE_URL`, or the local default from `docker/compose.yml`.
pub(crate) fn url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned())
}
