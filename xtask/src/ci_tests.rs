//! What the CI configuration has to keep being true.
//!
//! Each rule here was written after the mistake it describes reached a run,
//! and both mistakes share a shape: the tool accepted the input, the exit code
//! was the intended one, and the symptom appeared somewhere that named neither
//! the file nor the flag responsible.

use super::{discards_its_own_output, global_rustflags};
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits one level below the root")
}

/// **The exact line that cost three CI runs.**
///
/// `dev-up` ended with `tail -40 target/auth.log 2>/dev/null >&2 || true`.
/// Redirections apply left to right: stderr goes to /dev/null, then `>&2`
/// points stdout at where stderr now goes. Every `live` failure said "the
/// stack did not come up" and printed nothing after it.
#[test]
fn the_swallowed_log_is_caught() {
    let found = discards_its_own_output("    tail -40 target/auth.log 2>/dev/null >&2 || true");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 1, "reports the line number");
}

/// The correct order, and the comment describing the bug, both pass.
///
/// Without the comment exemption this guardrail fails on the note that
/// explains it, which is the kind of rule people delete rather than fix.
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
    let text = std::fs::read_to_string(root().join("justfile")).expect("readable");
    let found = discards_its_own_output(&text);
    assert!(
        found.is_empty(),
        "a diagnostic discards its output: {found:?}"
    );
}

/// **The exact line that broke both wasm jobs.**
///
/// A global `RUSTFLAGS` reaches `wasm32-unknown-unknown`, which links with
/// `rust-lld` and rejects `-fuse-ld=mold` outright — while every native job
/// stays green, so it reads as a wasm fault rather than a linker one.
#[test]
fn a_global_rustflags_is_caught() {
    let found =
        global_rustflags(r#"run: echo "RUSTFLAGS=-C link-arg=-fuse-ld=mold" >> "$GITHUB_ENV""#);
    assert_eq!(found.len(), 1, "{found:?}");
}

/// The target-scoped form, and clearing it, are both fine.
#[test]
fn the_scoped_form_passes() {
    for ok in [
        r#"echo "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS=-C link-arg=-fuse-ld=mold""#,
        r#"  # **Scoped to the host triple, not global `RUSTFLAGS`.** A global one"#,
        r#"env: { RUSTFLAGS="" }"#,
    ] {
        assert!(global_rustflags(ok).is_empty(), "flagged: {ok}");
    }
}

/// **Every workflow and action in the repo is scoped.**
///
/// The sweep is the point: the flag was set in one composite action that seven
/// jobs share, so checking the job that failed would have found nothing.
#[test]
fn the_ci_configuration_scopes_its_rustflags() {
    let mut checked = 0;
    for path in super::yaml_under(&root().join(".github")) {
        let text = std::fs::read_to_string(&path).expect("readable");
        let found = global_rustflags(&text);
        assert!(found.is_empty(), "{}: {found:?}", path.display());
        checked += 1;
    }
    // A sweep that walked nothing passes vacuously, and a renamed directory is
    // exactly how that happens.
    assert!(
        checked >= 2,
        "only {checked} yaml files found under .github"
    );
}

/// **The job layout that cost six minutes of every warm run.**
///
/// `fmt` shared the `native` key with four building jobs and saved an empty
/// cache under it. Reconstructed here from the shape, not the file, so the
/// test still describes the bug after the file is fixed.
#[test]
fn a_non_building_saver_is_caught() {
    let poisoned = r#"
  fmt:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just fmt-check
  lint:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just lint
"#;
    assert_eq!(super::non_building_savers(poisoned), vec!["fmt".to_owned()]);
}

/// Three shapes that are fine, and must not be flagged.
#[test]
fn building_and_opted_out_jobs_pass() {
    // fmt, but opted out of saving.
    let fixed = r#"
  fmt:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
          save: "false"
      - run: just fmt-check
  lint:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just lint
"#;
    assert!(super::non_building_savers(fixed).is_empty());

    // fmt on a key nobody else uses cannot poison anything.
    let private = r#"
  fmt:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: fmt-only
      - run: just fmt-check
  lint:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just lint
"#;
    assert!(super::non_building_savers(private).is_empty());
}

/// **The repo's own ci.yml.** This is the regression.
///
/// The parse is asserted as well as the result: a selector that silently
/// matched nothing would pass this vacuously, which is how a guardrail stops
/// guarding without anyone noticing.
#[test]
fn the_workflow_lets_only_building_jobs_save() {
    let text = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("readable");
    let jobs = super::jobs_of(&text);
    assert!(
        jobs.len() >= 7,
        "the parse found only {} jobs — did the layout change?",
        jobs.len()
    );
    assert!(
        jobs.iter().any(|j| j.name == "fmt"),
        "fmt is the job this rule exists for and the parse missed it"
    );
    let found = super::non_building_savers(&text);
    assert!(
        found.is_empty(),
        "these poison a shared cache key: {found:?}"
    );
}

/// Every job in `ci.yml` is accounted for, with its cache key and runs.
///
/// Printed rather than asserted job-by-job: the parse is indentation-based, so
/// the risk is not a wrong answer but a silently partial one, and the counts
/// are what make that visible.
#[test]
fn the_parse_sees_every_job() {
    let text = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("readable");
    let jobs = super::jobs_of(&text);
    let names: Vec<&str> = jobs.iter().map(|j| j.name.as_str()).collect();
    for expected in [
        "changes", "fmt", "lint", "test", "wasm", "auth", "goldens", "live", "ci",
    ] {
        assert!(
            names.contains(&expected),
            "the parse missed `{expected}`: {names:?}"
        );
    }
    // Every job that asks for a cache must run something, or the key it claims
    // is one nothing filled.
    for job in jobs.iter().filter(|j| j.cache.is_some()) {
        assert!(
            !job.runs.is_empty(),
            "`{}` takes a cache but the parse found no run steps for it",
            job.name
        );
    }
}

/// **No two jobs share a cache key.**
///
/// This is the rule that makes the poisoning structurally impossible rather
/// than merely guarded against: with per-job keys, a job that builds little
/// can only ever starve itself.
#[test]
fn every_job_owns_its_cache_key() {
    let text = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("readable");
    let clashes = super::shared_cache_keys(&text);
    assert!(clashes.is_empty(), "{clashes:?}");

    // The check must be looking at real keys, not an empty parse.
    let keys: Vec<String> = super::jobs_of(&text)
        .into_iter()
        .filter_map(|j| j.cache)
        .collect();
    assert!(
        keys.len() >= 5,
        "only {} cached jobs found: {keys:?}",
        keys.len()
    );
}

/// Two jobs on one key is caught.
#[test]
fn a_shared_cache_key_is_caught() {
    let shared = "
  lint:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just lint
  test:
    steps:
      - uses: ./.github/actions/setup
        with:
          cache: native
      - run: just test
";
    let found = super::shared_cache_keys(shared);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("lint") && found[0].contains("test"),
        "{found:?}"
    );
}

/// **The paste that brings the deprecation back.**
///
/// `actions/checkout@v4` is the line in every example on the internet and in
/// every model's memory. It reads as current and is not.
#[test]
fn a_node20_action_pin_is_caught() {
    let used = super::actions_used("      - uses: actions/checkout@v4\n");
    assert_eq!(used, vec![("actions/checkout".to_owned(), 4)]);
}

/// The parser reads every spelling a workflow actually uses, and skips the
/// ones that have no major to compare.
#[test]
fn the_uses_parser_reads_what_workflows_write() {
    let text = "
      - uses: actions/checkout@v7
        with: { fetch-depth: 0 }
      - uses: ./.github/actions/setup
      - uses: some/action@3f1c0a9d2b
      - uses: oven-sh/setup-bun@v2.2.0
";
    let used = super::actions_used(text);
    assert!(
        used.contains(&("actions/checkout".to_owned(), 7)),
        "{used:?}"
    );
    // A minor-pinned tag still yields its major.
    assert!(
        used.contains(&("oven-sh/setup-bun".to_owned(), 2)),
        "{used:?}"
    );
    // A local action and a SHA pin have no major and must not be invented.
    assert_eq!(used.len(), 2, "{used:?}");
}

/// **Every action in this repo is on a Node 24 major.**
///
/// Asserts the sweep found something: a renamed directory would otherwise make
/// this pass by walking nothing, which is how a guardrail quietly stops
/// guarding.
#[test]
fn the_repo_pins_only_node24_actions() {
    let mut checked = 0;
    for path in super::yaml_under(&root().join(".github")) {
        let text = std::fs::read_to_string(&path).expect("readable");
        for (name, major) in super::actions_used(&text) {
            if let Some((_, min)) = super::NODE24_MAJOR.iter().find(|(n, _)| *n == name) {
                assert!(
                    major >= *min,
                    "{}: {name}@v{major} is below the Node 24 major v{min}",
                    path.display()
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 10, "only {checked} known action uses found");
}

/// **An excluded suite that nothing runs is coverage silently gone.**
#[test]
fn an_orphaned_suite_is_caught() {
    let good_just = "\ntest:\n    cargo nextest run --workspace --exclude goldens\n\ngoldens:\n    cargo test -p goldens\n";
    let good_ci = "      - run: just goldens\n";
    assert!(super::orphaned_suites(good_ci, good_just).is_empty());

    // The job was deleted — nothing runs the suite at all.
    assert!(!super::orphaned_suites("", good_just).is_empty());
    // The exclusion was dropped — it runs twice, and fails without a GPU.
    let no_exclude =
        "\ntest:\n    cargo nextest run --workspace\n\ngoldens:\n    cargo test -p goldens\n";
    assert!(!super::orphaned_suites(good_ci, no_exclude).is_empty());
}

/// The repo itself is wired correctly.
#[test]
fn the_excluded_suites_still_run_somewhere() {
    let ci = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("readable");
    let justfile = std::fs::read_to_string(root().join("justfile")).expect("readable");
    let found = super::orphaned_suites(&ci, &justfile);
    assert!(found.is_empty(), "{found:?}");
}
