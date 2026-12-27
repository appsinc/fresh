//! Which crates a change can possibly have broken.
//!
//! `cargo nextest run --workspace` compiles 313 crates to run a suite that
//! finishes in 2.4 seconds. The cost is not the tests, it is the build — so
//! what this selects is **crates to compile and test**, not tests to run.
//! Touching `crates/canvas` compiles 16 crates instead of 313; `crates/doc`,
//! 100.
//!
//! **The direction is reverse-dependencies, and getting it backwards is the
//! whole risk.** If `doc` changes, `doc`'s own tests prove very little: what
//! matters is everything that *depends* on `doc`, because their behaviour is
//! what changed underneath them. Selecting forward — "test `doc` and the
//! crates it uses" — would report green while `client`, `mcp`, `site` and
//! `web` went unbuilt.
//!
//! **It fails open, never closed.** A path this does not recognise selects the
//! whole workspace. A selector that errs toward running too much wastes
//! minutes; one that errs the other way reports a green check on code nobody
//! compiled, which is worse than having no selector at all.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Paths that can affect any crate, and so select everything.
///
/// Each of these changes how the whole workspace builds or runs, and none of
/// them belongs to a crate: a toolchain bump, a lockfile, the recipes CI
/// invokes, the container the live tests talk to. `assets/` is here because it
/// is read at build time by the bundler and at test time by the goldens, and
/// working out which is not worth the risk of being wrong.
const GLOBAL: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "justfile",
    ".github/",
    "docker/",
    "assets/",
    "xtask/",
];

/// Crates whose tests belong to a job of their own, and must not be run here.
///
/// `goldens` renders through a real GPU adapter. CI has none, so its own job
/// installs lavapipe — a Vulkan device that runs on the CPU — before running
/// it. Any other job that picks the crate up gets `no GPU adapter — these
/// tests need a real one` and fails on an absence it was never set up to have.
///
/// Before this, `--workspace` swept `goldens` into the `test` job as well, so
/// the suite ran twice: once in the job equipped for it, once in a job that
/// could only fail.
pub(crate) const OWN_SUITE: &[&str] = &["goldens"];

/// What to run, once the changed paths have been read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Everything — a global file changed, or nothing recognisable did.
    Workspace(String),
    /// Just these crates, which is the changed set plus everything that
    /// depends on it.
    Crates(BTreeSet<String>),
    /// The change touched only crates that own their suites elsewhere.
    Nothing,
}

impl Plan {
    /// The arguments to hand `cargo nextest run`.
    #[must_use]
    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Self::Workspace(_) => {
                let mut v = vec!["--workspace".to_owned()];
                for skip in OWN_SUITE {
                    v.push("--exclude".to_owned());
                    v.push((*skip).to_owned());
                }
                v
            }
            Self::Crates(set) => set
                .iter()
                .flat_map(|c| ["-p".to_owned(), c.clone()])
                .collect(),
            Self::Nothing => Vec::new(),
        }
    }
}

/// The crate a path belongs to, by longest matching directory.
///
/// Longest wins so a nested path cannot be claimed by a shorter prefix. The
/// map is directory → package name, because a crate's directory and its
/// package name are not required to match and in this workspace sometimes do
/// not.
#[must_use]
pub(crate) fn owner_of<'a>(path: &str, dirs: &'a BTreeMap<String, String>) -> Option<&'a str> {
    dirs.iter()
        .filter(|(dir, _)| path.starts_with(dir.as_str()))
        .max_by_key(|(dir, _)| dir.len())
        .map(|(_, name)| name.as_str())
}

/// Decide what to run from a list of changed paths.
///
/// `reverse` maps a crate to every crate that depends on it, directly or
/// transitively.
#[must_use]
pub(crate) fn plan(
    changed: &[String],
    dirs: &BTreeMap<String, String>,
    reverse: &BTreeMap<String, BTreeSet<String>>,
) -> Plan {
    if changed.is_empty() {
        return Plan::Workspace("nothing changed — not narrowing on an empty diff".into());
    }
    let mut seeds = BTreeSet::new();
    for path in changed {
        if let Some(global) = GLOBAL.iter().find(|g| path.starts_with(**g)) {
            return Plan::Workspace(format!("{path} is global ({global})"));
        }
        match owner_of(path, dirs) {
            Some(krate) => {
                seeds.insert(krate.to_owned());
            }
            // Unrecognised. Could be a README, could be a build input we have
            // not thought of — and we cannot tell the difference from here.
            None => return Plan::Workspace(format!("{path} belongs to no crate")),
        }
    }

    let mut out = seeds.clone();
    for seed in &seeds {
        if let Some(dependents) = reverse.get(seed) {
            out.extend(dependents.iter().cloned());
        }
    }
    // Their own job runs these, with the hardware they need.
    out.retain(|c| !OWN_SUITE.contains(&c.as_str()));
    if out.is_empty() {
        return Plan::Nothing;
    }
    Plan::Crates(out)
}

/// Invert a crate → its-workspace-dependencies map into crate → its dependents.
///
/// `cargo tree` already resolves transitively, so each crate's dependency list
/// is a closure and inverting it gives a closure too.
#[must_use]
pub(crate) fn invert(
    deps: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (krate, on) in deps {
        out.entry(krate.clone()).or_default();
        for dep in on {
            out.entry(dep.clone()).or_default().insert(krate.clone());
        }
    }
    out
}

/// Parse `git diff --name-only` output.
#[must_use]
pub(crate) fn parse_changed(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

// ── The edges: everything above is pure, everything below shells out. ────────

/// Workspace crate directories mapped to their package names.
///
/// Read from each `Cargo.toml` rather than assumed from the directory, because
/// a crate's folder and its package name are allowed to differ.
fn member_dirs(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for group in ["apps", "crates"] {
        let Ok(entries) = std::fs::read_dir(root.join(group)) else {
            continue;
        };
        for entry in entries.flatten() {
            let manifest = entry.path().join("Cargo.toml");
            let Ok(text) = std::fs::read_to_string(&manifest) else {
                continue; // apps/auth is TypeScript and has no manifest.
            };
            let Some(name) = text
                .lines()
                .find_map(|l| l.trim().strip_prefix("name = "))
                .map(|n| n.trim().trim_matches('"').to_owned())
            else {
                continue;
            };
            let dir = format!("{group}/{}/", entry.file_name().to_string_lossy());
            out.insert(dir, name);
        }
    }
    if out.is_empty() {
        return Err("found no workspace crates — is this the repo root?".into());
    }
    Ok(out)
}

/// Each crate's workspace dependencies, transitively, via `cargo tree`.
fn workspace_deps(
    root: &Path,
    members: &BTreeSet<String>,
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut out = BTreeMap::new();
    for krate in members {
        let got = crate::deps_of(root, krate)?;
        out.insert(
            krate.clone(),
            got.into_iter().filter(|d| members.contains(d)).collect(),
        );
    }
    Ok(out)
}

/// `git diff --name-only <base>...HEAD`, plus anything uncommitted.
///
/// The three-dot form diffs against the merge base, so a `main` that moved
/// ahead does not make every file on it look changed here.
fn changed_since(root: &Path, base: &str) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for args in [
        vec!["diff", "--name-only", &format!("{base}...HEAD")],
        // Uncommitted work, so running this locally reflects the tree in front
        // of you rather than the last commit.
        vec!["status", "--porcelain=v1", "--untracked-files=all"],
    ] {
        let out = Command::new("git")
            .current_dir(root)
            .args(&args)
            .output()
            .map_err(|e| format!("could not run git: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git {} failed: {}",
                args[0],
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        if args[0] == "status" {
            // `XY path`, and a rename is `XY old -> new`.
            paths.extend(text.lines().filter_map(|l| {
                let rest = l.get(3..)?.trim();
                Some(rest.rsplit(" -> ").next()?.to_owned())
            }));
        } else {
            paths.extend(parse_changed(&text));
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// `cargo xtask affected [--base <ref>]`
///
/// Prints the arguments for `cargo nextest run`, and the reasoning on stderr so
/// a CI log says what it decided and why.
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    let base = args
        .iter()
        .position(|a| a == "--base")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "origin/main".to_owned());

    let root = crate::repo_root();
    let plan = match build_plan(&root, &base) {
        Ok(p) => p,
        Err(e) => {
            // **Fail open.** A selector that cannot work out the answer must
            // run everything, not nothing.
            eprintln!("affected: {e} — running the whole workspace");
            println!("--workspace");
            return std::process::ExitCode::SUCCESS;
        }
    };
    match &plan {
        Plan::Workspace(why) => eprintln!("affected: whole workspace ({why})"),
        Plan::Crates(set) => eprintln!(
            "affected: {} crate(s): {}",
            set.len(),
            set.iter().cloned().collect::<Vec<_>>().join(" ")
        ),
        Plan::Nothing => eprintln!("affected: nothing — the change is covered by another job"),
    }
    println!("{}", plan.args().join(" "));
    std::process::ExitCode::SUCCESS
}

fn build_plan(root: &Path, base: &str) -> Result<Plan, String> {
    let dirs = member_dirs(root)?;
    let members: BTreeSet<String> = dirs.values().cloned().collect();
    let deps = workspace_deps(root, &members)?;
    let reverse = invert(&deps);
    let changed = changed_since(root, base)?;
    Ok(plan(&changed, &dirs, &reverse))
}

#[cfg(test)]
#[path = "affected_tests.rs"]
mod tests;
