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
