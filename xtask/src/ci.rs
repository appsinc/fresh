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

#[cfg(test)]
#[path = "ci_tests.rs"]
mod tests;
