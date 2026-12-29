//! Guardrails on the CI configuration itself.
//!
//! Both rules here exist because the thing they check **fails silently in one
//! direction**: the shell or the toolchain is perfectly happy, the exit code is
//! the one the author intended, and the damage shows up somewhere that names
//! neither the file nor the flag that caused it.

use std::path::Path;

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
pub(crate) fn discards_its_own_output(text: &str) -> Vec<(usize, String)> {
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

pub(crate) fn check_diagnostics_reach_stderr(root: &Path) -> Result<(), Vec<String>> {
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

/// **A linker flag applied to a target that cannot take it.**
///
/// mold is worth ~2 minutes on the native jobs, but putting it in `RUSTFLAGS`
/// applies it to *every* target — including `wasm32-unknown-unknown`, whose
/// linker is `rust-lld`:
///
/// ```text
/// rust-lld: error: unknown argument: -fuse-ld=mold
/// ```
///
/// What made that expensive to read is that it only broke the two wasm jobs
/// while every native job went green, so it presented as a wasm problem rather
/// than as the linker change three jobs upstream. The flag belongs in
/// `CARGO_TARGET_<TRIPLE>_RUSTFLAGS`, which Cargo applies only when building
/// for that triple — the host included, when no `--target` is passed.
fn global_rustflags(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.trim();
            // The comments above the fix name the variable on purpose; a rule
            // that fails on its own documentation is a rule people delete.
            !t.starts_with('#')
                && t.contains("RUSTFLAGS=")
                && !t.contains("CARGO_TARGET_")
                // `RUSTFLAGS` with no value clears it, which is deliberate.
                && !t.contains("RUSTFLAGS=\"\"")
        })
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .collect()
}

pub(crate) fn check_rustflags_scoped(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let dir = root.join(".github");
    for path in yaml_under(&dir) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = path.strip_prefix(root).unwrap_or(&path).display();
        for (line, text) in global_rustflags(&text) {
            problems.push(format!(
                "{rel}:{line}: a global RUSTFLAGS reaches every target, and \
                 wasm32's rust-lld rejects linker flags. Scope it: \
                 CARGO_TARGET_<TRIPLE>_RUSTFLAGS\n          {text}"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// **The lowest major of each action that runs on Node 24.**
///
/// Node 20 reached end of life, and GitHub now forces those actions onto Node
/// 24 anyway while annotating every run with a deprecation warning — so the
/// old pin is not merely dated, it is already running on a runtime it was not
/// built for. These are minimums, not pins: a newer major is fine, a older one
/// is the warning coming back.
///
/// Recorded because the failure is a paste. `actions/checkout@v4` is the line
/// in every example on the internet and in every model's memory, and it reads
/// as correct right up until a run annotates it.
const NODE24_MAJOR: &[(&str, u32)] = &[
    ("actions/checkout", 5),
    ("actions/cache", 5),
    ("actions/upload-artifact", 6),
    ("actions/download-artifact", 7),
    ("dorny/paths-filter", 4),
    ("softprops/action-gh-release", 3),
    ("Swatinem/rust-cache", 2),
    ("oven-sh/setup-bun", 2),
];

/// Every `uses:` in a workflow, as (action, major), skipping local and SHA pins.
fn actions_used(text: &str) -> Vec<(String, u32)> {
    text.lines()
        .filter_map(|l| {
            let t = l.trim();
            let spec = t
                .strip_prefix("- uses:")
                .or(t.strip_prefix("uses:"))?
                .trim();
            let (name, version) = spec.split_once('@')?;
            // `./.github/actions/...` is ours, and a SHA pin has no major to read.
            let major = version.trim().strip_prefix('v')?;
            let major = major.split('.').next()?.parse().ok()?;
            Some((name.trim().to_owned(), major))
        })
        .collect()
}

pub(crate) fn check_actions_on_node24(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let mut seen = 0usize;
    for path in yaml_under(&root.join(".github")) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (name, major) in actions_used(&text) {
            let Some((_, min)) = NODE24_MAJOR.iter().find(|(n, _)| *n == name) else {
                continue;
            };
            seen += 1;
            if major < *min {
                problems.push(format!(
                    "{rel}: {name}@v{major} targets Node 20 — GitHub forces it onto \
                     Node 24 and annotates every run. Use v{min} or newer."
                ));
            }
        }
    }
    // A rename or a reindent that made this match nothing would pass silently.
    if seen == 0 {
        problems.push("no known actions found under .github — did the layout change?".into());
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// **A suite excluded from `just test` must still be run by something.**
///
/// `goldens` is excluded because it needs a real GPU adapter and only its own
/// job installs one. That exclusion is correct and is also exactly how
/// coverage disappears: drop the job, or rename its recipe, and the tests stop
/// running everywhere at once — with every gate still green, because nothing
/// is left to fail.
fn orphaned_suites(ci: &str, justfile: &str) -> Vec<String> {
    let mut out = Vec::new();
    // **The same list the selector uses.** A second copy here would drift, and
    // the drift is silent in the worst direction: the selector keeps a crate
    // out of `just test` while this check no longer knows to look for its job.
    for &suite in crate::affected::OWN_SUITE {
        let recipe = format!("just {suite}");
        if !ci.contains(&recipe) {
            out.push(format!(
                "`{suite}` is excluded from `just test` but no CI job runs `{recipe}`"
            ));
        }
        if !justfile.contains(&format!("\n{suite}:")) {
            out.push(format!(
                "`{suite}` is excluded from `just test` but has no recipe"
            ));
        }
        if !justfile.contains(&format!("--exclude {suite}")) {
            out.push(format!(
                "`{suite}` has its own job but `just test` no longer excludes it — \
                 its tests will run twice, and fail in the job without a GPU"
            ));
        }
    }
    out
}

/// Integration suites `just test-live` does not name.
///
/// `cargo test --test <name>` is an allow-list. A new file in
/// `apps/api/tests/` therefore runs **nowhere**, and the run still prints `ok`
/// — just with fewer tests in it. Splitting `live.rs` dropped eight tests that
/// way, and the only tell was the count, which nothing was checking.
fn unnamed_integration_suites(root: &Path, justfile: &str) -> Vec<String> {
    let manifest = std::fs::read_to_string(root.join("apps/api/Cargo.toml")).unwrap_or_default();
    let dir = root.join("apps/api/tests");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return vec![format!("{} is unreadable", dir.display())];
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        if !justfile.contains(&format!("--test {name}")) {
            out.push(format!(
                "apps/api/tests/{name}.rs is never run — `just test-live` names its \
                 suites with `--test`, so add `--test {name}` or the file is dead"
            ));
        }
        // And the other direction. These suites need `wrangler dev`, which
        // `just test` has no business starting, so each needs `test = false`
        // to stay out of `cargo test --workspace`. Without it the suite passes
        // on a laptop that happens to have `just dev-up` running and fails in
        // CI's container — which is how `manage.rs` reached Linux broken.
        if !manifest.contains(&format!("name = \"{name}\"")) {
            out.push(format!(
                "apps/api/tests/{name}.rs has no [[test]] entry with `test = false` \
                 in apps/api/Cargo.toml, so `just test` runs it without a live stack"
            ));
        }
    }
    out
}

pub(crate) fn check_no_orphaned_suites(root: &Path) -> Result<(), Vec<String>> {
    let ci = std::fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .map_err(|e| vec![format!("ci.yml: {e}")])?;
    let justfile = std::fs::read_to_string(root.join("justfile"))
        .map_err(|e| vec![format!("justfile: {e}")])?;
    let mut problems = orphaned_suites(&ci, &justfile);
    problems.extend(unnamed_integration_suites(root, &justfile));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Every `.yml`/`.yaml` under a directory, recursively, in a stable order.
fn yaml_under(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(yaml_under(&path));
        } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// A CI job, reduced to the three things this module needs to judge it.
struct Job {
    name: String,
    cache: Option<String>,
    saves: bool,
    runs: Vec<String>,
}

/// Parse `ci.yml` by indentation: two spaces names a job, deeper is its body.
///
/// A real YAML parse would be better and is not worth a dependency in xtask for
/// three fields. The shape is checked rather than assumed — `jobs_of` returning
/// nothing fails the test that calls it.
fn jobs_of(text: &str) -> Vec<Job> {
    let mut jobs: Vec<Job> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        let indent = trimmed.len() - trimmed.trim_start().len();
        let body = trimmed.trim();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if indent == 2 && body.ends_with(':') && !body.contains(' ') {
            jobs.push(Job {
                name: body.trim_end_matches(':').to_owned(),
                cache: None,
                saves: true,
                runs: Vec::new(),
            });
        } else if let Some(job) = jobs.last_mut() {
            if let Some(key) = body.strip_prefix("cache: ") {
                job.cache = Some(key.trim().to_owned());
            } else if body.starts_with("save: ") {
                job.saves = !body.contains("false");
            } else if let Some(cmd) = body.strip_prefix("- run: ").or(body.strip_prefix("run: ")) {
                job.runs.push(cmd.trim().to_owned());
            }
        }
    }
    jobs
}

/// **A job that compiles nothing must not write a shared cache key.**
///
/// `fmt` runs `cargo fmt --check`, which builds nothing. It shared the
/// `native` key with four jobs that do build, and because it finishes first it
/// found no cache, ran for 32s, and saved 534 MB of bare registry index. Cache
/// keys are immutable, so every build job afterwards restored that, printed
/// "Cache hit", and compiled all 317 crates from `proc-macro2` — 52 of them
/// Rune's.
///
/// The symptom is the worst kind: the cache reports a hit, the job succeeds,
/// and the only evidence is six minutes that a warm run should not have spent.
fn non_building_savers(text: &str) -> Vec<String> {
    let jobs = jobs_of(text);
    let mut shared: std::collections::BTreeMap<&str, usize> = Default::default();
    for job in &jobs {
        if let Some(key) = job.cache.as_deref() {
            *shared.entry(key).or_default() += 1;
        }
    }
    jobs.iter()
        .filter(|j| {
            let Some(key) = j.cache.as_deref() else {
                return false;
            };
            // Only a key more than one job uses can be poisoned for someone else.
            shared.get(key).copied().unwrap_or(0) > 1
                && j.saves
                // A job builds unless every step it runs is a format check.
                && !j.runs.is_empty()
                && j.runs.iter().all(|r| r.contains("fmt"))
        })
        .map(|j| j.name.clone())
        .collect()
}

/// **Two jobs must not share a cache key.**
///
/// Cache keys are immutable, so a shared key is owned by whichever job
/// finishes first — and that job is, by definition, the one that built the
/// least. `fmt` claimed `native` with a bare registry index; once that was
/// fixed `live` claimed it at five minutes with almost none of the native tree
/// in it. `lint`, `test` and `goldens` each restored it, printed "Cache hit",
/// and compiled 317 crates from `proc-macro2` anyway.
///
/// The symptom is silence: the cache reports a hit and the job succeeds. Only
/// the clock says anything is wrong, and a slow CI job never looks like a bug.
fn shared_cache_keys(text: &str) -> Vec<String> {
    let mut by_key: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for job in jobs_of(text) {
        if let Some(key) = job.cache {
            by_key.entry(key).or_default().push(job.name);
        }
    }
    by_key
        .into_iter()
        .filter(|(_, jobs)| jobs.len() > 1)
        .map(|(key, jobs)| format!("`{key}` is claimed by {}", jobs.join(", ")))
        .collect()
}

pub(crate) fn check_cache_savers_build(root: &Path) -> Result<(), Vec<String>> {
    let path = root.join(".github/workflows/ci.yml");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return Err(vec![format!(".github/workflows/ci.yml: {e}")]),
    };
    let mut problems: Vec<String> = non_building_savers(&text)
        .into_iter()
        .map(|job| {
            format!(
                "ci.yml: job `{job}` compiles nothing but may write a shared cache key. \
                 It finishes first, claims the key with an empty cache, and every job \
                 that does build then restores it and reports a hit. Set save: \"false\"."
            )
        })
        .collect();
    problems.extend(shared_cache_keys(&text).into_iter().map(|clash| {
        format!(
            "ci.yml: {clash}. A shared key is owned by whichever job finishes first — \
             the one that built the least — and keys are immutable, so every other job \
             restores its cache, reports a hit, and rebuilds anyway. Give each job its \
             own key."
        )
    }));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

#[cfg(test)]
#[path = "ci_tests.rs"]
mod tests;
