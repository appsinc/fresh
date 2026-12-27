//! What the selector must never get wrong.
//!
//! A test selector has an asymmetric failure mode: running too much costs
//! minutes, running too little reports a green check on code nobody compiled.
//! Every test here is written from that side — the question is not "does it
//! narrow?" but "can it narrow past something that matters?".

use super::{Plan, invert, owner_of, parse_changed, plan};
use std::collections::{BTreeMap, BTreeSet};

fn dirs() -> BTreeMap<String, String> {
    [
        ("crates/doc/", "doc"),
        ("crates/canvas/", "canvas"),
        ("crates/ui/", "ui"),
        ("crates/client/", "client"),
        ("crates/mcp/", "mcp"),
        ("crates/crdt/", "crdt"),
        ("apps/desktop/", "desktop"),
        ("apps/web/", "web"),
        ("apps/site/", "site"),
    ]
    .into_iter()
    .map(|(d, n)| (d.to_owned(), n.to_owned()))
    .collect()
}

/// The real shape of this workspace, as `cargo tree` reports it.
fn graph() -> BTreeMap<String, BTreeSet<String>> {
    let set = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>();
    [
        ("doc", set(&[])),
        ("crdt", set(&[])),
        ("canvas", set(&[])),
        ("ui", set(&[])),
        ("client", set(&["crdt", "doc"])),
        ("mcp", set(&["crdt", "doc"])),
        ("site", set(&["doc"])),
        ("web", set(&["client", "crdt", "doc", "ui"])),
        (
            "desktop",
            set(&["canvas", "client", "crdt", "doc", "mcp", "ui"]),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

fn crates(p: &Plan) -> BTreeSet<String> {
    match p {
        Plan::Crates(c) => c.clone(),
        Plan::Workspace(why) => panic!("expected a narrowed plan, got the workspace: {why}"),
    }
}

/// **The direction. Getting this backwards is the whole risk.**
///
/// A change to `doc` does not mean "test `doc`". `client`, `mcp`, `site`,
/// `web` and `desktop` all compile against it, and their behaviour is what
/// changed underneath them. Selecting forward instead of backward would report
/// green with every one of them unbuilt.
#[test]
fn a_change_selects_everything_that_depends_on_it() {
    let got = crates(&plan(
        &["crates/doc/src/class.rs".into()],
        &dirs(),
        &invert(&graph()),
    ));
    for dependent in ["doc", "client", "mcp", "site", "web", "desktop"] {
        assert!(
            got.contains(dependent),
            "{dependent} must be tested: {got:?}"
        );
    }
    // ...and nothing that cannot see the change.
    assert!(
        !got.contains("canvas"),
        "canvas does not depend on doc: {got:?}"
    );
}

/// A leaf nobody depends on narrows all the way down.
///
/// This is where the saving is: `apps/desktop` is depended on by nothing, so a
/// change there compiles its own tree and no one else's.
#[test]
fn a_leaf_selects_only_itself() {
    let got = crates(&plan(
        &["apps/desktop/src/main.rs".into()],
        &dirs(),
        &invert(&graph()),
    ));
    assert_eq!(got, BTreeSet::from(["desktop".to_owned()]), "{got:?}");
}

/// Several changes union, rather than the last one winning.
#[test]
fn changes_in_two_crates_select_both_closures() {
    let got = crates(&plan(
        &[
            "crates/canvas/src/lib.rs".into(),
            "crates/ui/src/lib.rs".into(),
        ],
        &dirs(),
        &invert(&graph()),
    ));
    assert!(got.contains("canvas") && got.contains("ui"));
    assert!(got.contains("desktop"), "depends on both: {got:?}");
    assert!(got.contains("web"), "depends on ui: {got:?}");
    assert!(!got.contains("site"), "site sees neither: {got:?}");
}

/// **Every global path runs everything.**
///
/// A toolchain bump, a lockfile, the recipes CI invokes — each changes how the
/// whole workspace builds, and none belongs to a crate.
#[test]
fn a_global_change_runs_the_whole_workspace() {
    for path in [
        "Cargo.lock",
        "Cargo.toml",
        "rust-toolchain.toml",
        "justfile",
        ".github/workflows/ci.yml",
        ".github/actions/setup/action.yml",
        "docker/compose.yml",
        "assets/App/Fresh.icns",
        "xtask/src/affected.rs",
    ] {
        assert!(
            matches!(
                plan(&[path.into()], &dirs(), &invert(&graph())),
                Plan::Workspace(_)
            ),
            "{path} must select the whole workspace"
        );
    }
}

/// **An unrecognised path fails open.**
///
/// We cannot tell a README from a build input we have not thought of, and the
/// safe answer to "I do not know" is everything.
#[test]
fn an_unknown_path_fails_open() {
    for path in ["README.md", "some/new/place.rs", "apps/auth/src/index.ts"] {
        assert!(
            matches!(
                plan(&[path.into()], &dirs(), &invert(&graph())),
                Plan::Workspace(_)
            ),
            "{path} must fail open"
        );
    }
}

/// One global path among many crate paths still runs everything.
///
/// The check has to be "does any path demand the workspace", not "does the
/// first one".
#[test]
fn a_global_change_wins_over_narrow_ones() {
    let got = plan(
        &[
            "crates/canvas/src/lib.rs".into(),
            "Cargo.lock".into(),
            "crates/doc/src/lib.rs".into(),
        ],
        &dirs(),
        &invert(&graph()),
    );
    assert!(matches!(got, Plan::Workspace(_)), "{got:?}");
}

/// An empty diff is not a licence to run nothing.
#[test]
fn an_empty_diff_runs_everything() {
    assert!(matches!(
        plan(&[], &dirs(), &invert(&graph())),
        Plan::Workspace(_)
    ));
}

/// The longest directory wins, so a nested crate is not claimed by a shorter one.
#[test]
fn the_owner_is_the_longest_matching_directory() {
    let dirs: BTreeMap<String, String> = [("crates/", "outer"), ("crates/doc/", "doc")]
        .into_iter()
        .map(|(d, n)| (d.to_owned(), n.to_owned()))
        .collect();
    assert_eq!(owner_of("crates/doc/src/lib.rs", &dirs), Some("doc"));
    assert_eq!(owner_of("crates/other/x.rs", &dirs), Some("outer"));
    assert_eq!(owner_of("apps/web/x.rs", &dirs), None);
}

/// The plan becomes the arguments nextest is actually given.
#[test]
fn the_plan_turns_into_nextest_arguments() {
    assert_eq!(
        Plan::Workspace("x".into()).args(),
        vec!["--workspace".to_owned()]
    );
    let args = Plan::Crates(BTreeSet::from(["doc".to_owned(), "web".to_owned()])).args();
    assert_eq!(args, vec!["-p", "doc", "-p", "web"]);
}

/// `git diff --name-only` output, including the blank last line.
#[test]
fn the_diff_output_parses() {
    assert_eq!(
        parse_changed("crates/doc/src/lib.rs\napps/web/src/main.rs\n\n"),
        vec!["crates/doc/src/lib.rs", "apps/web/src/main.rs"]
    );
    assert!(parse_changed("").is_empty());
}

/// **Inversion is a closure, not one hop.**
///
/// `cargo tree` resolves transitively, so `desktop` lists `doc` directly even
/// though it reaches it through `client`. Inverting that keeps the closure —
/// and if it ever did not, a change to `doc` would miss `desktop`.
#[test]
fn inversion_keeps_the_transitive_closure() {
    let rev = invert(&graph());
    let on_doc = rev.get("doc").expect("doc has dependents");
    assert!(on_doc.contains("desktop"), "{on_doc:?}");
    assert!(on_doc.contains("web"), "{on_doc:?}");
    // A crate nothing depends on has an entry, and it is empty.
    assert_eq!(rev.get("desktop"), Some(&BTreeSet::new()));
}
