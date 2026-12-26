//! Repo automation and architecture guardrails.
//!
//! Rust rather than shell so one implementation runs on macOS, Windows, Linux and
//! CI. v1.1 brings Windows (D-026); a `.sh`/`.ps1` pair per task is a tax we do
//! not need to pay.
//!
//! Run with `cargo xtask <command>`.

mod app;
mod dmg;
mod migrate;
mod release;
mod tokens;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Crates that compile to native, browser wasm and Workers wasm (the three-target rule).
const PORTABLE: [&str; 3] = ["doc", "crdt", "mcp"];

/// Packages that must never appear in a portable crate's dependency graph.
const NOT_PORTABLE: [&str; 5] = ["tokio", "async-std", "reqwest", "rune", "wgpu"];

/// Items in a portable crate that imply a host.
const HOST_ONLY: [&str; 4] = ["std::fs", "std::net", "std::process", "std::thread"];

/// No `.rs` file may exceed this. A wide, shallow workspace compiles in parallel.
const MAX_LINES: usize = 800;

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_else(|| "help".into());
    match cmd.as_str() {
        "check" => run_checks(),
        "tokens" => generate_tokens(),
        "migrate" => run_migrations(),
        "release" => release::run(&std::env::args().skip(2).collect::<Vec<_>>()),
        "app" => app::run(&std::env::args().skip(2).collect::<Vec<_>>()),
        "dmg" => dmg::run(&std::env::args().skip(2).collect::<Vec<_>>()),
        "help" | "--help" | "-h" => {
            println!("cargo xtask check    run every architecture guardrail");
            println!("cargo xtask tokens   regenerate crates/ui/src/tokens.rs from tokens.css");
            println!("cargo xtask migrate  apply apps/auth's and apps/api's migrations");
            println!();
            println!("cargo xtask release plan      the next version and its changelog, to stdout");
            println!(
                "cargo xtask release prepare   write that version into Cargo.toml and CHANGELOG.md"
            );
            println!("cargo xtask app [--release] [--sign <id>] [--open]");
            println!(
                "                              build Fresh.app — the bundle macOS needs for a name and an icon"
            );
            println!(
                "cargo xtask dmg --app <path>  assemble the styled disk image around a built .app"
            );
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command: {other}\ntry: cargo xtask help");
            ExitCode::FAILURE
        }
    }
}

/// `cargo xtask migrate` — bring the local database to the current schema.
fn run_migrations() -> ExitCode {
    let root = repo_root();
    let url = migrate::url();
    match migrate::run(&root, &url) {
        Ok(applied) if applied.is_empty() => {
            println!("migrations: already up to date");
            ExitCode::SUCCESS
        }
        Ok(applied) => {
            println!("migrations applied:");
            for name in applied {
                println!("  {name}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("migrate: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A guardrail: a name and a check that reports every problem it found.
type Check = (&'static str, fn(&Path) -> Result<(), Vec<String>>);

fn run_checks() -> ExitCode {
    let root = repo_root();
    let checks: [Check; 11] = [
        ("renderer does not depend on rune", check_renderer_rune),
        ("portable crates stay portable", check_portable),
        ("apps/auth is the only JS package", check_single_js_package),
        ("docs/ is not tracked here", check_docs_untracked),
        ("no .rs file over 800 lines", check_file_sizes),
        ("no literal colours in crates/ui", check_no_literal_colors),
        ("generated tokens are up to date", check_tokens_current),
        ("the capability matrix does not overlap", check_matrix_split),
        ("apps/api writes no auth table", check_no_cross_writes),
        ("local MCP counts nothing", check_local_mcp_uncounted),
        ("diagnostics reach stderr", check_diagnostics_reach_stderr),
    ];

    let mut failed = false;
    for (name, f) in checks {
        match f(&root) {
            Ok(()) => println!("  ok    {name}"),
            Err(problems) => {
                failed = true;
                println!("  FAIL  {name}");
                for p in problems {
                    println!("          {p}");
                }
            }
        }
    }
    if failed {
        eprintln!("\narchitecture guardrails failed — see docs/specs/0014-system-design.md");
        return ExitCode::FAILURE;
    }
    println!("\nall guardrails pass");
    ExitCode::SUCCESS
}

/// D-006: the renderer talks to `rune-layout`/`-justify`/`-motion`, never `rune`
/// itself. This is what keeps Rune a swappable shell, and it is the easiest rule
/// in the repo to break by autocomplete.
fn check_renderer_rune(root: &Path) -> Result<(), Vec<String>> {
    match deps_of(root, "canvas") {
        Err(e) => Err(vec![e]),
        Ok(deps) if deps.contains("rune") => Err(vec![
            "crates/canvas depends on `rune` (D-006). Use rune-layout / rune-justify / rune-motion."
                .into(),
        ]),
        Ok(_) => Ok(()),
    }
}

/// The basis of one MCP tool surface: `doc`, `crdt` and `mcp` compile to all three
/// targets, so they carry no host assumptions.
fn check_portable(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();

    for krate in PORTABLE {
        match deps_of(root, krate) {
            Err(e) => problems.push(e),
            Ok(deps) => {
                for bad in NOT_PORTABLE {
                    if deps.contains(bad) {
                        problems.push(format!("crates/{krate} depends on `{bad}` — not portable"));
                    }
                }
            }
        }
        for file in rs_files(&root.join("crates").join(krate)) {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            for item in HOST_ONLY {
                if text.contains(item) {
                    problems.push(format!("{} uses `{item}`", rel(root, &file)));
                }
            }
        }
    }

    // The check that actually proves it: do they build for Workers/browser wasm?
    let out = Command::new("cargo")
        .current_dir(root)
        .args(["check", "--quiet", "--target", "wasm32-unknown-unknown"])
        .args(PORTABLE.iter().flat_map(|k| ["-p", k]))
        .output();
    match out {
        Ok(o) if !o.status.success() => problems.push(format!(
            "wasm32 build failed:\n{}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => problems.push(format!("could not run cargo check: {e}")),
        Ok(_) => {}
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// D-028: one JS package, and no monorepo tooling for one package.
fn check_single_js_package(root: &Path) -> Result<(), Vec<String>> {
    let mut found = Vec::new();
    walk(root, &mut |p| {
        if p.file_name().is_some_and(|n| n == "package.json") {
            found.push(rel(root, p));
        }
    });
    found.sort();
    match found.as_slice() {
        [] | [_] if found.first().is_none_or(|f| f == "apps/auth/package.json") => Ok(()),
        _ => Err(found
            .into_iter()
            .filter(|f| f != "apps/auth/package.json")
            .map(|f| format!("unexpected JS package: {f} — apps/auth is the only one"))
            .collect()),
    }
}

/// The planning record is a separate private repository. A root `git add` must
/// never pull it in.
fn check_docs_untracked(root: &Path) -> Result<(), Vec<String>> {
    let out = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "docs"])
        .output();
    match out {
        Ok(o) if !o.stdout.is_empty() => Err(vec![
            "docs/ is tracked in the app repo — it is the private planning record".into(),
        ]),
        _ => Ok(()),
    }
}

fn check_file_sizes(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for dir in ["apps", "crates", "xtask"] {
        for file in rs_files(&root.join(dir)) {
            let lines = std::fs::read_to_string(&file)
                .map(|t| t.lines().count())
                .unwrap_or(0);
            if lines > MAX_LINES {
                problems.push(format!(
                    "{} is {lines} lines (max {MAX_LINES})",
                    rel(root, &file)
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Everything in `crates/ui` paints through the token set (D-032). A literal
/// colour there is a surface that will miss a theme.
///
/// The allowlist is for colours that are deliberately literal: a collaborator's
/// presence colour is their identity, not chrome, so it must not flip (D-031).
fn check_no_literal_colors(root: &Path) -> Result<(), Vec<String>> {
    const ALLOWED: [&str; 0] = [];
    let mut problems = Vec::new();
    for file in rs_files(&root.join("crates/ui")) {
        if file.ends_with("tokens.rs") {
            continue; // generated: it is the one place colours are literal
        }
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            // A hex in a comment is prose, not paint.
            if line.trim_start().starts_with("//") {
                continue;
            }
            let Some(at) = line.find('#') else { continue };
            let hex: String = line[at + 1..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect();
            if !matches!(hex.len(), 3 | 6 | 8) || ALLOWED.contains(&hex.as_str()) {
                continue;
            }
            problems.push(format!(
                "{}:{} literal colour #{hex} — paint through the token set",
                rel(root, &file),
                n + 1
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// The generated module must match what `tokens.css` produces right now, or the
/// design system and the code have quietly diverged.
fn check_tokens_current(root: &Path) -> Result<(), Vec<String>> {
    let generated = match tokens::generate(root) {
        Ok(g) => g,
        Err(e) => return Err(vec![e]),
    };
    let on_disk = std::fs::read_to_string(root.join("crates/ui/src/tokens.rs")).unwrap_or_default();
    if on_disk == generated {
        Ok(())
    } else {
        Err(vec![
            "crates/ui/src/tokens.rs is stale — run `cargo xtask tokens`".into(),
        ])
    }
}

fn generate_tokens() -> ExitCode {
    let root = repo_root();
    match tokens::generate(&root) {
        Ok(out) => {
            let path = root.join("crates/ui/src/tokens.rs");
            if let Err(e) = std::fs::write(&path, out) {
                eprintln!("could not write {}: {e}", path.display());
                return ExitCode::FAILURE;
            }
            println!("wrote {}", rel(&root, &path));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

// ---- helpers ---------------------------------------------------------------

/// The workspace root, resolved when the task **runs**.
///
/// **Not `env!("CARGO_MANIFEST_DIR")`**, which is baked in when the binary is
/// compiled. A cached `xtask` therefore carried the path the checkout had at
/// build time, and this repository was renamed `canvas` to `fresh` — so every
/// guardrail went on reporting against a directory that no longer existed.
/// `cargo xtask check` printed four `ok` lines and two failures about missing
/// files, and `cargo xtask tokens` refused to read `crates/ui/tokens.css`. Both
/// looked like broken checks rather than a stale binary.
///
/// Walking up from the current directory for the workspace manifest is right
/// whenever it runs, and cannot go stale.
fn repo_root() -> PathBuf {
    let start = std::env::current_dir().expect("a current directory");
    for dir in start.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file()
            && std::fs::read_to_string(&manifest).is_ok_and(|t| t.contains("[workspace]"))
        {
            return dir.to_path_buf();
        }
    }
    // A build-time fallback, so running the task from outside the tree still
    // does something defensible rather than panicking.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the root")
        .to_path_buf()
}

/// Every package in `krate`'s dependency graph, by name.
fn deps_of(root: &Path, krate: &str) -> Result<BTreeSet<String>, String> {
    let out = Command::new("cargo")
        .current_dir(root)
        .args([
            "tree", "--quiet", "-p", krate, "--prefix", "none", "--format", "{p}",
        ])
        .output()
        .map_err(|e| format!("could not run cargo tree: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo tree failed for {krate}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| *n != krate)
        .map(str::to_owned)
        .collect())
}

fn rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(dir, &mut |p| {
        if p.extension().is_some_and(|e| e == "rs") {
            out.push(p.to_path_buf());
        }
    });
    out
}

fn walk(dir: &Path, f: &mut impl FnMut(&Path)) {
    // `build` is worker-build's output: it writes a shim and a package.json,
    // which would otherwise trip the single-JS-package guardrail the moment
    // anyone builds a Worker locally. Build output, exactly like `target`.
    const SKIP: [&str; 6] = [
        "target",
        "node_modules",
        ".git",
        "docs",
        ".wrangler",
        "build",
    ];
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if SKIP.iter().any(|s| *s == name) {
            continue;
        }
        if path.is_dir() {
            walk(&path, f);
        } else {
            f(&path);
        }
    }
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).display().to_string()
}

/// **D-057: one definition per capability, split by enforcer.**
///
/// `apps/auth` enforces `workspace`, `member` and `billing`; `apps/api`
/// enforces `file` and `comment`. Neither may declare what the other enforces.
///
/// This exists because the alternative to a guardrail is noticing. D-044
/// rejected OAuth scopes as a second permission system because two sources of
/// truth for one question drift, and permission drift fails **open** — a
/// viewer quietly gaining the ability to edit is not a build failure, it is a
/// support ticket six months later. The first version of `roles.ts` did
/// declare `file` and `comment` permissions it could never enforce, which is
/// how we know the mistake is easy to make.
fn check_matrix_split(root: &Path) -> Result<(), Vec<String>> {
    let path = root.join("apps/auth/src/roles.ts");
    let Ok(source) = std::fs::read_to_string(&path) else {
        // The file moving is a refactor, not a licence to stop checking.
        return Err(vec![format!("{} is missing", path.display())]);
    };

    // The statement block is the declaration; a mention in prose is not.
    let Some(block) = source
        .split_once("export const statement = {")
        .and_then(|(_, rest)| rest.split_once("} as const"))
        .map(|(block, _)| block)
    else {
        return Err(vec![format!(
            "{} has no `export const statement = {{ ... }} as const` block to check",
            path.display()
        )]);
    };

    let mut problems = Vec::new();
    for owned_by_api in ["file", "comment"] {
        for line in block.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if trimmed.starts_with(owned_by_api)
                && trimmed[owned_by_api.len()..].trim_start().starts_with(':')
            {
                problems.push(format!(
                    "apps/auth/src/roles.ts declares `{owned_by_api}`, which apps/api enforces \
                     (D-057). Two definitions of one capability drift, and permission drift \
                     fails open — put it in crates/authz instead."
                ));
            }
        }
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// **apps/api reads the auth tables and writes none of them.**
///
/// One Postgres, two owners (`0014-system-design.md`). `apps/auth` owns
/// identity and workspaces; `apps/api` owns files, folders, links and
/// comments. Each runs its own migrations.
///
/// Two writers to one table collide the first time nobody is watching, and the
/// collision is silent — the loser's write simply is not there, discovered
/// later as "my invitation disappeared". A convention does not survive the
/// afternoon somebody needs one quick update; this does.
///
/// Reads are deliberately fine: `apps/api` must join against `member` on every
/// authorization query.
/// Local MCP is unlimited and **uncounted** (D-020).
///
/// The promise is not "we currently set the limit high on the local path" — it
/// is that there is no counter there to raise. A counter is the kind of thing
/// that arrives innocently (one metric, one quota check "for diagnostics") and
/// is indistinguishable from metering once it exists, so the guardrail is
/// structural rather than a review habit.
///
/// Scoped to the local transport, not to `apps/desktop` as a whole: the editor
/// may legitimately throttle other things, and a check that forbade the word
/// everywhere would be noise the first time somebody debounced a keystroke.
fn check_local_mcp_uncounted(root: &Path) -> Result<(), Vec<String>> {
    /// What metering looks like when it shows up.
    const METERS: [&str; 6] = [
        "rate_limit",
        "ratelimit",
        "rate_limiter",
        "quota",
        "call_count",
        "usage_count",
    ];

    let path = root.join("apps/desktop/src/mcp.rs");
    let Ok(source) = std::fs::read_to_string(&path) else {
        // Not yet written, or renamed. Either way there is nothing to check,
        // and failing here would block a rename rather than metering.
        return Ok(());
    };

    let mut problems = Vec::new();
    for (number, line) in source.lines().enumerate() {
        // The file explains *why* there is no counter, so prose that names one
        // is the documentation working rather than a violation.
        let code = line.trim_start();
        if code.starts_with("//") || code.starts_with("///") || code.starts_with("//!") {
            continue;
        }
        let lowered = code.to_lowercase();
        for meter in METERS {
            if lowered.contains(meter) {
                problems.push(format!(
                    "{}:{} mentions `{meter}` outside a comment. Local MCP is \
                     uncounted (D-020) — the limit belongs in apps/api/src/limit.rs, \
                     on the remote path only.",
                    rel(root, &path),
                    number + 1,
                ));
            }
        }
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn check_no_cross_writes(root: &Path) -> Result<(), Vec<String>> {
    /// Owned by `apps/auth`. `revocation` and `stripe_event` are its own too,
    /// and are written only there.
    const AUTH_TABLES: [&str; 9] = [
        "user",
        "session",
        "account",
        "verification",
        "organization",
        "member",
        "invitation",
        "subscription",
        "revocation",
    ];
    const WRITES: [&str; 3] = ["insert into", "update ", "delete from"];

    let mut problems = Vec::new();
    for dir in ["apps/api/src", "apps/api/migrations", "crates/store/src"] {
        let base = root.join(dir);
        if !base.exists() {
            continue;
        }
        for path in rust_and_sql_files(&base) {
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            // Tests set up fixtures in auth tables on purpose; they are not
            // the running Worker, and forbidding them would mean no
            // integration test could seed a workspace.
            if path.components().any(|c| c.as_os_str() == "tests") {
                continue;
            }
            let lowered = source.to_lowercase();
            for table in AUTH_TABLES {
                for verb in WRITES {
                    for pattern in [
                        format!("{verb}{table} "),
                        format!("{verb}\"{table}\""),
                        format!("{verb}{table}("),
                    ] {
                        if lowered.contains(&pattern) {
                            problems.push(format!(
                                "{} writes `{table}`, which apps/auth owns \
                                 (0014-system-design.md). Two writers to one table collide \
                                 silently — ask apps/auth over the service binding instead.",
                                path.display()
                            ));
                        }
                    }
                }
            }
        }
    }

    problems.sort();
    problems.dedup();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Every `.rs` and `.sql` under `base`, recursively.
fn rust_and_sql_files(base: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![base.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs" || e == "sql") {
                out.push(path);
            }
        }
    }
    out
}

/// **A diagnostic that discards its own output.**
///
/// `cmd 2>/dev/null >&2` reads as "hide errors, report on stderr" and does
/// neither: redirections apply left to right, so stderr goes to `/dev/null`
/// and `>&2` then points stdout at where stderr *now* goes — the bin. The
/// `dev-up` recipe did exactly this, so every CI failure reported "the stack
/// did not come up" followed by an empty log, and three runs were spent
/// chasing faults that the real log would have named.
///
/// Nothing catches this: the shell is happy, the recipe exits with the code it
/// meant to, and the only symptom is silence where the explanation should be.
fn discards_its_own_output(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| {
            let l = l.trim();
            !l.starts_with('#')
                && l.contains("2>/dev/null")
                && l.split("2>/dev/null").nth(1).is_some_and(|rest| {
                    // `>&2` *after* stderr was silenced is the bug. The same
                    // two pieces in the other order are correct and common.
                    rest.contains(">&2")
                })
        })
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .collect()
}

fn check_diagnostics_reach_stderr(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for rel in ["justfile"] {
        let path = root.join(rel);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                problems.push(format!("{rel}: {e}"));
                continue;
            }
        };
        for (line, text) in discards_its_own_output(&text) {
            problems.push(format!(
                "{rel}:{line}: `2>/dev/null` before `>&2` sends both streams to \
                 /dev/null — swap them: `>&2 2>/dev/null`\n          {text}"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::discards_its_own_output;

    /// **The exact line that cost three CI runs.**
    #[test]
    fn the_swallowed_log_is_caught() {
        let found = discards_its_own_output("    tail -40 target/auth.log 2>/dev/null >&2 || true");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, 1, "reports the line number");
    }

    /// The correct order, and a comment describing the bug, are both fine.
    ///
    /// Without the comment exemption this guardrail would fail on the note
    /// that explains it, which is the kind of rule people delete.
    #[test]
    fn the_right_order_and_its_documentation_pass() {
        for ok in [
            "tail -40 log >&2 2>/dev/null || true",
            "    # `2>/dev/null >&2` sends stderr to /dev/null and *then* ...",
            "curl -fsS -m 2 \"http://127.0.0.1:$1/health\" >/dev/null 2>&1",
            "grep -q foo file 2>/dev/null",
        ] {
            assert!(discards_its_own_output(ok).is_empty(), "flagged: {ok}");
        }
    }

    /// **The repo's own justfile is clean.** This is the regression itself.
    #[test]
    fn the_justfile_keeps_its_diagnostics() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits one level below the root")
            .join("justfile");
        let text = std::fs::read_to_string(&path).expect("readable");
        let found = discards_its_own_output(&text);
        assert!(
            found.is_empty(),
            "a diagnostic discards its output: {found:?}"
        );
    }
}
