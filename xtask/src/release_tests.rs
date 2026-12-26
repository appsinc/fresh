//! What the release maths has to keep being true.
//!
//! These exist because the cost of getting them wrong is asymmetric: a version
//! that is too low collides with a published tag, and a version that is too
//! high can never be taken back. Neither is visible in a diff.

use super::{Bump, Change, Version, changelog, next_version, overall_bump, with_prerelease};

fn v(s: &str) -> Version {
    Version::parse(s).expect("parses")
}

#[test]
fn versions_round_trip_and_reject_what_is_not_one() {
    assert_eq!(v("1.2.3").to_string(), "1.2.3");
    assert_eq!(v("v1.2.3").to_string(), "1.2.3");
    assert_eq!(v("v0.4.0-pre.7").to_string(), "0.4.0-pre.7");

    // A tag that is not a release must not be read as one, or `latest_tag`
    // picks it up and the next version is computed from nonsense.
    for not in ["nightly", "v1.2", "1.2.3.4", "v1.2.3-rc.1", "", "vX.Y.Z"] {
        assert!(Version::parse(not).is_none(), "{not} is not a version");
    }
}

/// **The 0.x rule, which is the one most likely to be "corrected" later.**
///
/// Before 1.0 a breaking change takes the minor and a feature takes the patch.
/// Burning a minor on every feature reaches 0.40 before the product has a
/// second screen, and a 0.x major already says "no stability promise".
#[test]
fn before_one_point_oh_breaking_takes_the_minor() {
    assert_eq!(next_version(v("0.1.0"), Bump::Major), Some(v("0.2.0")));
    assert_eq!(next_version(v("0.1.0"), Bump::Minor), Some(v("0.1.1")));
    assert_eq!(next_version(v("0.1.0"), Bump::Patch), Some(v("0.1.1")));
}

#[test]
fn from_one_point_oh_it_is_ordinary_semver() {
    assert_eq!(next_version(v("1.4.2"), Bump::Major), Some(v("2.0.0")));
    assert_eq!(next_version(v("1.4.2"), Bump::Minor), Some(v("1.5.0")));
    assert_eq!(next_version(v("1.4.2"), Bump::Patch), Some(v("1.4.3")));
}

/// A release with nothing releasable in it is not a release.
///
/// This is what makes the pipeline safe to run on every push to `main`: a
/// `docs:`-only merge has to produce no version at all, not an empty one.
#[test]
fn nothing_releasable_produces_no_version() {
    assert_eq!(next_version(v("0.1.0"), Bump::None), None);

    let housekeeping = [
        "docs(agents): record the rule",
        "chore: bump a pin",
        "style: run the formatter",
        "test: cover the gap",
        "ci: cache the toolchain",
    ];
    let changes: Vec<_> = housekeeping
        .iter()
        .filter_map(|m| Change::parse(m))
        .collect();
    assert_eq!(changes.len(), 5, "all five parse as conventional commits");
    assert_eq!(
        overall_bump(&changes),
        Bump::None,
        "and none of them release"
    );
}

/// The bump is the strongest single commit, not the last one.
#[test]
fn the_strongest_commit_decides() {
    let changes: Vec<_> = [
        "fix(auth): send an origin on every request",
        "feat(splash): the mark draws itself",
        "docs: write it down",
    ]
    .iter()
    .filter_map(|m| Change::parse(m))
    .collect();
    assert_eq!(overall_bump(&changes), Bump::Minor);

    // And a breaking commit anywhere in the range wins, wherever it sits.
    let with_break: Vec<_> = [
        "feat(splash): the mark draws itself",
        "refactor(ui)!: on-accent moves into the palette",
        "fix(auth): send an origin",
    ]
    .iter()
    .filter_map(|m| Change::parse(m))
    .collect();
    assert_eq!(overall_bump(&with_break), Bump::Major);
}

/// `BREAKING CHANGE:` lives in the body, which is why commits are split on NUL.
///
/// Splitting `git log` on newlines merges one commit's footer into the next
/// one's header, and the footer is exactly where this marker is. That mistake
/// drops major bumps silently.
#[test]
fn a_breaking_footer_counts_even_without_the_bang() {
    let msg = "feat(tokens): the brand accent is emerald\n\n\
               Measured per theme.\n\n\
               BREAKING CHANGE: `fixed::ON_ACCENT` is gone; callers read `p.on_accent`.";
    let c = Change::parse(msg).expect("parses");
    assert!(c.breaking, "the footer makes it breaking");
    assert_eq!(c.kind, "feat");
    assert_eq!(c.scope.as_deref(), Some("tokens"));
    assert_eq!(overall_bump(&[c]), Bump::Major);
}

#[test]
fn headers_parse_the_way_the_spec_says() {
    let c = Change::parse("feat(splash): the Fresh mark draws itself at launch").unwrap();
    assert_eq!(c.kind, "feat");
    assert_eq!(c.scope.as_deref(), Some("splash"));
    assert!(!c.breaking);
    assert_eq!(c.subject, "the Fresh mark draws itself at launch");

    let bang = Change::parse("refactor(ui)!: on-accent moves into the palette").unwrap();
    assert!(bang.breaking);
    assert_eq!(bang.kind, "refactor");

    let bare = Change::parse("fix: a thing").unwrap();
    assert_eq!(bare.scope, None);
}

/// A commit nobody wrote conventionally must not stop a release.
///
/// A tool that refuses to work because somebody once wrote `wip` is a tool that
/// gets bypassed on the day it matters. These are skipped, not fatal.
#[test]
fn unconventional_commits_are_skipped_rather_than_fatal() {
    for not in [
        "wip",
        "Merge branch 'main'",
        "FIX: shouting",
        "feat:",
        "feat no colon",
    ] {
        assert!(Change::parse(not).is_none(), "{not:?} is not conventional");
    }
}

/// **The prerelease counter is keyed on the base version.**
///
/// A chain of prereleases is only meaningful while they are candidates for the
/// same release. Once the base moves the count starts again — otherwise
/// `-pre.17` says nothing except how long the repository has existed.
#[test]
fn the_prerelease_counter_restarts_when_the_base_moves() {
    // First ever release.
    assert_eq!(with_prerelease(v("0.1.1"), None).to_string(), "0.1.1-pre.1");

    // Same base again: the counter advances.
    let again = with_prerelease(v("0.1.1"), Some(v("0.1.1-pre.1")));
    assert_eq!(again.to_string(), "0.1.1-pre.2");

    // The base moved: back to one.
    let moved = with_prerelease(v("0.2.0"), Some(v("0.1.1-pre.9")));
    assert_eq!(moved.to_string(), "0.2.0-pre.1");

    // Coming from a full release of the same base, the next prerelease is 1.
    let after_full = with_prerelease(v("0.3.0"), Some(v("0.3.0")));
    assert_eq!(after_full.to_string(), "0.3.0-pre.1");
}

/// Tags sort by version, not by date.
///
/// `git describe --abbrev=0` answers "most recent by commit", which would pick
/// a patch tag cut from a maintenance branch over the higher version on `main`.
#[test]
fn versions_order_numerically_not_lexically() {
    let mut vs = [v("0.10.0"), v("0.9.0"), v("0.10.0-pre.2"), v("1.0.0")];
    vs.sort_by_key(|v| (v.major, v.minor, v.patch, v.pre.unwrap_or(u64::MAX)));
    let rendered: Vec<_> = vs.iter().map(ToString::to_string).collect();
    assert_eq!(rendered, ["0.9.0", "0.10.0-pre.2", "0.10.0", "1.0.0"]);
}

/// The changelog groups by meaning, and a breaking change is called out first.
#[test]
fn the_changelog_leads_with_what_breaks() {
    let changes: Vec<_> = [
        "feat(splash): the mark draws itself",
        "fix(auth): send an origin on every request",
        "refactor(ui)!: on-accent moves into the palette",
        "docs: write it down",
        "chore: bump a pin",
    ]
    .iter()
    .filter_map(|m| Change::parse(m))
    .collect();

    let out = changelog(v("0.2.0-pre.1"), "2026-12-26", &changes);
    assert!(out.starts_with("## 0.2.0-pre.1 — 2026-12-26"));

    let breaking_at = out.find("### Breaking").expect("a breaking section");
    let added_at = out.find("### Added").expect("an added section");
    assert!(breaking_at < added_at, "breaking changes come first");

    assert!(out.contains("- **ui** — on-accent moves into the palette"));
    assert!(out.contains("- **splash** — the mark draws itself"));
    assert!(out.contains("### Fixed"));

    // Housekeeping is released-with but not written down: a changelog listing
    // every formatter run is a changelog nobody reads.
    assert!(!out.contains("write it down"), "docs stay out");
    assert!(!out.contains("bump a pin"), "chores stay out");
}

/// A release with only fixes has no "Added" heading hanging empty.
#[test]
fn empty_sections_are_omitted() {
    let changes = vec![Change::parse("fix(site): the gate button").unwrap()];
    let out = changelog(v("0.1.1"), "2026-12-26", &changes);
    assert!(out.contains("### Fixed"));
    assert!(!out.contains("### Added"));
    assert!(!out.contains("### Breaking"));
}
