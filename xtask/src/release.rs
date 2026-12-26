//! What the next version is, and what changed to make it that.
//!
//! **Conventional Commits in, semver and a changelog out.** `AGENTS.md` has
//! required Conventional Commits since round one; this is the first thing that
//! reads them back. A convention nothing consumes is a style guide, and a style
//! guide decays.
//!
//! No dependencies, because `xtask` has none on purpose — it shells out to
//! tools that already know the answers, and `git log` is one of them. A release
//! tool that needs a cold `cargo install` before it can tell you the version is
//! a release tool people route around.
//!
//! # How a version is chosen
//!
//! The bump comes from the commits since the last tag, under the **0.x rule
//! that Rust projects actually use**: before 1.0 a breaking change takes the
//! minor and everything else takes the patch, because a 0.x major is already
//! saying "no stability promise" and burning minors on features reaches 0.40
//! before the product has a second screen.
//!
//! | | before 1.0 | from 1.0 |
//! |---|---|---|
//! | `feat!:` or `BREAKING CHANGE:` | minor | major |
//! | `feat:` | patch | minor |
//! | `fix:`, `perf:` | patch | patch |
//! | everything else | nothing | nothing |
//!
//! A run with no releasable commits reports no version. That is what makes the
//! pipeline safe to arm on every push to `main`: a `docs:`-only merge produces
//! no release rather than an empty one.

use std::fmt::Write as _;
use std::process::Command;

/// A semantic version, with an optional `-pre.N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Version {
    pub(crate) major: u64,
    pub(crate) minor: u64,
    pub(crate) patch: u64,
    /// `Some(n)` renders as `-pre.n`.
    pub(crate) pre: Option<u64>,
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(n) = self.pre {
            write!(f, "-pre.{n}")?;
        }
        Ok(())
    }
}

impl Version {
    /// Parse `1.2.3`, `v1.2.3` or `v1.2.3-pre.4`. Returns `None` for anything else,
    /// so a stray tag like `nightly` cannot be mistaken for a release.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim().strip_prefix('v').unwrap_or(text.trim());
        let (core, pre) = match text.split_once("-pre.") {
            Some((core, n)) => (core, Some(n.parse().ok()?)),
            // A prerelease we do not recognise is not a release.
            None if text.contains('-') => return None,
            None => (text, None),
        };
        let mut parts = core.split('.');
        let v = Self {
            major: parts.next()?.parse().ok()?,
            minor: parts.next()?.parse().ok()?,
            patch: parts.next()?.parse().ok()?,
            pre,
        };
        parts.next().is_none().then_some(v)
    }

    /// The version without its prerelease counter.
    const fn base(self) -> Self {
        Self { pre: None, ..self }
    }
}

/// How much a set of commits moves the version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Bump {
    /// Nothing releasable. `docs:`, `chore:`, `style:`, `test:`, `ci:`.
    None,
    Patch,
    Minor,
    Major,
}

/// One parsed Conventional Commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) kind: String,
    pub(crate) scope: Option<String>,
    pub(crate) breaking: bool,
    pub(crate) subject: String,
}

impl Change {
    /// Parse `type(scope)!: subject`, with `BREAKING CHANGE:` anywhere in the body.
    ///
    /// Returns `None` for a commit that is not conventional at all — a merge
    /// commit, or one written before the rule was enforced. Those are carried
    /// as "other" rather than failing the run: a release tool that refuses to
    /// work because somebody once wrote `wip` is a release tool that gets
    /// bypassed on the day it matters.
    pub(crate) fn parse(message: &str) -> Option<Self> {
        // **Trimmed first, and that is not tidiness.** `git log --format=%B%x00`
        // appends a newline after each record, so every commit *after the
        // first* arrives with a leading blank line. Without this, `lines().next()`
        // is `""` and 156 of 157 commits silently fail to parse — a changelog
        // with one entry in it and a version bump computed from one commit.
        let message = message.trim_start();
        let mut lines = message.lines();
        let header = lines.next()?.trim();
        let (prefix, subject) = header.split_once(": ")?;
        if subject.trim().is_empty() {
            return None;
        }

        let (prefix, mut breaking) = match prefix.strip_suffix('!') {
            Some(p) => (p, true),
            None => (prefix, false),
        };
        let (kind, scope) = match prefix.split_once('(') {
            Some((k, rest)) => (k, Some(rest.strip_suffix(')')?.to_owned())),
            None => (prefix, None),
        };
        if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_lowercase()) {
            return None;
        }

        // A footer wins over the header: `BREAKING CHANGE:` is the spelling the
        // Conventional Commits spec requires, and `BREAKING-CHANGE:` is its
        // documented synonym.
        breaking |= message.contains("BREAKING CHANGE:") || message.contains("BREAKING-CHANGE:");

        Some(Self {
            kind: kind.to_owned(),
            scope,
            breaking,
            subject: subject.trim().to_owned(),
        })
    }

    /// What this one commit alone would do to the version.
    fn bump(&self) -> Bump {
        if self.breaking {
            return Bump::Major;
        }
        match self.kind.as_str() {
            "feat" => Bump::Minor,
            "fix" | "perf" | "revert" => Bump::Patch,
            _ => Bump::None,
        }
    }

    /// The changelog section this belongs under, or `None` to leave it out.
    fn section(&self) -> Option<&'static str> {
        match self.kind.as_str() {
            "feat" => Some("Added"),
            "fix" => Some("Fixed"),
            "perf" => Some("Performance"),
            "revert" => Some("Reverted"),
            "refactor" => Some("Changed"),
            _ => None,
        }
    }
}

/// Apply `bump` to `from`, under the 0.x rule described in the module header.
pub(crate) fn next_version(from: Version, bump: Bump) -> Option<Version> {
    let from = from.base();
    let pre_one_point_oh = from.major == 0;
    let effective = match (bump, pre_one_point_oh) {
        (Bump::None, _) => return None,
        // Before 1.0, breaking takes the minor and a feature takes the patch.
        (Bump::Major, true) => Bump::Minor,
        (Bump::Minor, true) => Bump::Patch,
        (b, _) => b,
    };
    Some(match effective {
        Bump::Major => Version {
            major: from.major + 1,
            minor: 0,
            patch: 0,
            pre: None,
        },
        Bump::Minor => Version {
            minor: from.minor + 1,
            patch: 0,
            ..from
        },
        Bump::Patch => Version {
            patch: from.patch + 1,
            ..from
        },
        Bump::None => unreachable!("returned above"),
    })
}

/// Attach the `-pre.N` counter, given what the previous tag was.
///
/// **Why the counter is keyed on the base version.** A chain of prereleases is
/// only meaningful while they are candidates for the *same* release: once the
/// base moves, the count starts again. Without that, `-pre.17` says nothing
/// except how long the repository has existed.
pub(crate) fn with_prerelease(next: Version, previous: Option<Version>) -> Version {
    let n = match previous {
        Some(p) if p.base() == next.base() => p.pre.unwrap_or(0) + 1,
        _ => 1,
    };
    Version {
        pre: Some(n),
        ..next
    }
}

/// The changelog section for one release, in Keep a Changelog shape.
pub(crate) fn changelog(version: Version, date: &str, changes: &[Change]) -> String {
    let mut out = String::new();
    writeln!(out, "## {version} — {date}\n").unwrap();

    let breaking: Vec<_> = changes.iter().filter(|c| c.breaking).collect();
    if !breaking.is_empty() {
        writeln!(out, "### Breaking\n").unwrap();
        for c in breaking {
            writeln!(out, "{}", bullet(c)).unwrap();
        }
        out.push('\n');
    }

    for section in ["Added", "Fixed", "Performance", "Changed", "Reverted"] {
        let mut rows = changes
            .iter()
            .filter(|c| !c.breaking && c.section() == Some(section))
            .peekable();
        if rows.peek().is_none() {
            continue;
        }
        writeln!(out, "### {section}\n").unwrap();
        for c in rows {
            writeln!(out, "{}", bullet(c)).unwrap();
        }
        out.push('\n');
    }
    out
}

fn bullet(c: &Change) -> String {
    match &c.scope {
        Some(s) => format!("- **{s}** — {}", c.subject),
        None => format!("- {}", c.subject),
    }
}

/// Every commit between `from` (exclusive) and `HEAD`.
///
/// `%x00` as the record separator, not a newline: a commit body contains
/// newlines, and splitting on them merges one commit's footer into the next
/// one's header. `BREAKING CHANGE:` lives in the body, so that mistake would
/// silently drop major bumps.
pub(crate) fn commits_since(from: Option<&str>) -> Result<Vec<Change>, String> {
    let range = from.map_or_else(|| "HEAD".to_owned(), |t| format!("{t}..HEAD"));
    let out = Command::new("git")
        .args(["log", "--no-merges", "--format=%B%x00", &range])
        .output()
        .map_err(|e| format!("could not run git log: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git log failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(parse_log(&String::from_utf8_lossy(&out.stdout)))
}

/// Split `git log --format=%B%x00` output into commits.
///
/// Pure, so the record shape can be asserted without a repository — which is
/// what the newline-after-every-record bug needed and did not have.
pub(crate) fn parse_log(stdout: &str) -> Vec<Change> {
    stdout
        .split('\0')
        .filter(|m| !m.trim().is_empty())
        .filter_map(Change::parse)
        .collect()
}

/// The newest release tag, by version order rather than by date.
///
/// **Not `git describe --tags --abbrev=0`**, which answers "most recent by
/// commit" and would pick a patch tag cut from a maintenance branch over the
/// higher version on `main`.
pub(crate) fn latest_tag() -> Result<Option<(String, Version)>, String> {
    let out = Command::new("git")
        .args(["tag", "--list", "v*"])
        .output()
        .map_err(|e| format!("could not run git tag: {e}"))?;
    let mut tags: Vec<(String, Version)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|t| Version::parse(t).map(|v| (t.trim().to_owned(), v)))
        .collect();
    tags.sort_by_key(|(_, v)| (v.major, v.minor, v.patch, v.pre.unwrap_or(u64::MAX)));
    Ok(tags.pop())
}

/// The combined bump for a set of commits.
pub(crate) fn overall_bump(changes: &[Change]) -> Bump {
    changes.iter().map(Change::bump).max().unwrap_or(Bump::None)
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;

// ---------------------------------------------------------------------------
// The command.
// ---------------------------------------------------------------------------

/// The version `[workspace.package]` declares today.
fn manifest_version() -> Result<Version, String> {
    let manifest = crate::repo_root().join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest)
        .map_err(|e| format!("could not read {}: {e}", manifest.display()))?;
    let (_, rest) = text
        .split_once("[workspace.package]")
        .ok_or("Cargo.toml has no [workspace.package]")?;
    rest.lines()
        .find_map(|l| l.trim().strip_prefix("version = "))
        .and_then(|v| Version::parse(v.trim().trim_matches('"')))
        .ok_or_else(|| "[workspace.package] has no parsable version".to_owned())
}

/// What a release run decided, in the shape CI consumes.
#[derive(Clone)]
struct Decision {
    version: Version,
    notes: String,
    previous: Option<String>,
}

/// Work out the next release, or explain why there isn't one.
fn decide(pre: bool) -> Result<Option<Decision>, String> {
    let latest = latest_tag()?;
    let (previous_tag, previous) = match &latest {
        Some((t, v)) => (Some(t.clone()), Some(*v)),
        None => (None, None),
    };

    let changes = commits_since(previous_tag.as_deref())?;
    let bump = overall_bump(&changes);

    // **With no tags, the first release is the version the manifest already
    // declares.** Bumping from 0.0.0 would ship `0.0.1` out of a repository
    // whose Cargo.toml has said `0.1.0` since the first commit, which reads as
    // the tool ignoring the project.
    let Some(next) = (match previous {
        Some(p) => next_version(p, bump),
        None if bump == Bump::None => None,
        None => Some(manifest_version()?),
    }) else {
        return Ok(None);
    };
    let version = if pre {
        with_prerelease(next, previous)
    } else {
        next
    };

    let date = Command::new("git")
        .args(["log", "-1", "--format=%cs"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unreleased".to_owned());

    Ok(Some(Decision {
        notes: changelog(version, &date, &changes),
        version,
        previous: previous_tag,
    }))
}

/// `cargo xtask release <plan|prepare> [--pre]`.
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;

    let sub = args.first().map(String::as_str).unwrap_or("plan");
    // An explicit version pins what a later job writes to what an earlier job
    // decided. Without it `plan` and `publish` each recompute from the commit
    // log, and a merge landing between them produces a tag that disagrees with
    // the version inside the bundle that was already built.
    let pinned = args
        .iter()
        .position(|a| a == "--version")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| Version::parse(v));
    // Before 1.0 every build is a prerelease, which is what `--pre` writes into
    // the version string. `--stable` is the deliberate override that cuts a
    // real one.
    let pre = !args.iter().any(|a| a == "--stable");

    let decision = match pinned.map_or_else(
        || decide(pre),
        |v| {
            decide(pre).map(|d| {
                d.map(|d| Decision {
                    version: v,
                    // Re-render the notes under the pinned version so the
                    // heading and the tag cannot disagree either.
                    notes: d.notes.replacen(&d.version.to_string(), &v.to_string(), 1),
                    ..d
                })
            })
        },
    ) {
        Ok(Some(d)) => d,
        Ok(None) => {
            // Not a failure. A `docs:`-only merge releasing nothing is the
            // behaviour that makes this safe to arm on every push.
            println!(
                "no releasable commits since {}",
                match latest_tag() {
                    Ok(Some((t, _))) => t,
                    _ => "the start of the repository".to_owned(),
                }
            );
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    match sub {
        "plan" => {
            // Keyed lines, because a workflow reads this with `grep`/`cut` and
            // a human reads it in a log. Both want the same thing.
            println!("version={}", decision.version);
            println!("tag=v{}", decision.version);
            println!("previous={}", decision.previous.unwrap_or_default());
            println!("prerelease={}", decision.version.major == 0);
            println!("--- notes ---");
            print!("{}", decision.notes);
            ExitCode::SUCCESS
        }
        "prepare" => match prepare(&decision) {
            Ok(()) => {
                println!("prepared v{}", decision.version);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        other => {
            eprintln!("unknown release command: {other}\ntry: plan, prepare");
            ExitCode::FAILURE
        }
    }
}

/// Write the version into the workspace manifest and prepend the changelog.
fn prepare(d: &Decision) -> Result<(), String> {
    let root = crate::repo_root();

    let manifest = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest)
        .map_err(|e| format!("could not read {}: {e}", manifest.display()))?;
    // The one `version = ` inside `[workspace.package]`, not the first in the
    // file: `[workspace.dependencies]` is full of them.
    let (head, rest) = text
        .split_once("[workspace.package]")
        .ok_or("Cargo.toml has no [workspace.package]")?;
    let line = rest
        .lines()
        .find(|l| l.trim_start().starts_with("version = "))
        .ok_or("[workspace.package] has no version")?;
    let bumped = rest.replacen(line, &format!("version = \"{}\"", d.version), 1);
    std::fs::write(&manifest, format!("{head}[workspace.package]{bumped}"))
        .map_err(|e| format!("could not write {}: {e}", manifest.display()))?;

    let changelog_path = root.join("CHANGELOG.md");
    let existing = std::fs::read_to_string(&changelog_path).unwrap_or_else(|_| {
        "# Changelog\n\nEvery released version, newest first. Generated by \
         `cargo xtask release` from Conventional Commits — edit the commits, \
         not this file.\n"
            .to_owned()
    });
    let (header, body) = existing
        .split_once("\n\n")
        .map_or((existing.as_str(), ""), |(h, b)| (h, b));
    std::fs::write(
        &changelog_path,
        format!("{header}\n\n{}\n{body}", d.notes.trim_end()),
    )
    .map_err(|e| format!("could not write {}: {e}", changelog_path.display()))?;
    Ok(())
}
