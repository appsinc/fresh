//! The two rules a connection pool made expensive (D-091).
//!
//! Both are about `crates/store` talking to Postgres through Hyperdrive, and
//! both exist because a green test suite and a green deploy said nothing was
//! wrong while roughly a fifth of production's requests failed.

use std::path::Path;

/// **A Hyperdrive connection serves exactly one query** (D-091).
///
/// Measured against production on 2026-12-27: four `SELECT $1::int` statements
/// on one connection gave `q1: ok`, `q2: ERR connection closed`, while two
/// fresh connections both answered. Every route in `apps/api` that read a row
/// to check ownership and then wrote it was returning 500 — rename, move,
/// delete, restore, both folder mutations, filing a new file into a project,
/// and the half of `POST /start` that creates. `folder` sat empty in
/// production for a day because of it.
///
/// **No test can catch this.** `wrangler dev` reaches Docker Postgres directly
/// with no Hyperdrive in the path, so the live suite passes either way — the
/// same blind spot that let D-075 through. A guard on the source is the only
/// thing that runs before a deploy.
///
/// The rule it enforces: **one `store::` call per handler**. Not "one per
/// connection" — that was the first version of this rule and it was wrong.
/// Taking a second connection makes the *second* query work and leaves the
/// first connection abandoned mid-conversation; Hyperdrive pools it, and the
/// next request to borrow it dies on `unexpected message from server`. The
/// failure lands on somebody else's request, which is why it reads as random.
///
/// So an ownership check belongs **inside** the statement that writes, as a
/// predicate. That is faster, it closes the time-of-check gap, and it is the
/// only shape that does not poison the pool.
/// Every query in `crates/store` binds to the **unnamed** prepared statement.
///
/// `Client::query` names the statement from a process-global counter and
/// leaves it on the session, which behind a pool means a fresh isolate asks
/// for a name the pool's session already has. It cost production about a fifth
/// of its database-backed requests (D-091).
///
/// `crates/store/tests/session.rs` catches it in the four modules it exercises.
/// This catches it in the fifth that somebody adds next, because a named
/// statement passes every test a single connection can run.
pub(crate) fn check_unnamed_statements(root: &Path) -> Result<(), Vec<String>> {
    // `.query_typed(` and friends all contain `_typed(`, so matching on the
    // bare names below cannot hit them.
    const NAMED: [&str; 4] = [".query(", ".query_one(", ".query_opt(", ".execute("];
    let mut problems = Vec::new();
    let dir = root.join("crates/store/src");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Err(vec![format!("{} is unreadable", dir.display())]);
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for call in NAMED {
                if line.contains(call) {
                    problems.push(format!(
                        "{}:{} uses {call} — use the _typed form, which binds to the \
                         unnamed statement (D-091)",
                        path.display(),
                        number + 1
                    ));
                }
            }
        }
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

pub(crate) fn check_one_query_per_connection(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    let dir = root.join("apps/api/src");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Err(vec![format!("{} is unreadable", dir.display())]);
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };

        let mut function = String::from("<top level>");
        let mut since_connection = 0usize;
        // An opt-out covers the block it heads, not just its own line: the
        // shape it exists for is a `match` whose arms are alternatives, and
        // those arms are on the lines *after* the comment.
        let mut suppressed = false;
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            // A new function body resets the count, and so does taking a
            // connection — `ready` hands one out, `conn` hands out another.
            if trimmed.starts_with("pub(crate) async fn ") || trimmed.starts_with("async fn ") {
                function = trimmed
                    .split("fn ")
                    .nth(1)
                    .and_then(|rest| rest.split('(').next())
                    .unwrap_or("?")
                    .to_owned();
                since_connection = 0;
                suppressed = false;
                continue;
            }
            if trimmed.contains("one-connection-ok") {
                suppressed = true;
                continue;
            }
            if suppressed {
                // The block ends at its closing `};` or a blank line.
                if trimmed == "};" || trimmed.is_empty() {
                    suppressed = false;
                }
                continue;
            }
            if trimmed.contains("ready(") || trimmed.contains("conn(&ctx)") {
                since_connection = 0;
                continue;
            }
            // A *call*, not a type: `store::rename_file(` counts and
            // `&store::Folder` does not. Without this every `folder_json`
            // helper looked like a second query.
            if is_store_call(trimmed) {
                since_connection += 1;
                if since_connection > 1 {
                    problems.push(format!(
                        "{}:{} `{function}` runs a second query — fold the check into \
                         the statement instead. A Hyperdrive connection serves one \
                         query, and the second connection a second query needs is \
                         abandoned mid-conversation and poisons the pool for whoever \
                         borrows it next: measured at 9 failures in 20 (D-091)",
                        path.display(),
                        number + 1,
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Whether a line calls a `store::` function, as opposed to naming a type.
///
/// `store::rename_file(` is a query; `&store::Folder` is a parameter. Rust's
/// convention does the work — a lowercase first letter after the path is a
/// function.
fn is_store_call(line: &str) -> bool {
    line.split("store::").skip(1).any(|rest| {
        rest.chars().next().is_some_and(char::is_lowercase)
            && rest
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .is_some_and(|name| rest[name.len()..].starts_with('('))
    })
}

/// **Every text input has somewhere for the text to go.**
///
/// `ui::control::input` builds a `rune::text_input`. Without `.on_edit(..)`
/// bound to it, Rune has no sink for the keystrokes: the field draws, takes
/// focus, shows a caret, and silently discards everything typed into it.
/// Nothing errors and nothing warns.
///
/// This has now shipped twice. The first time the handler was attached to the
/// wrapper row instead of the input, which compiles and does nothing; the
/// second time the invite field had no handler at all and the `c` in a typed
/// address reached a global shortcut instead. Both were found by a person
/// trying to type, which is the worst way to find them.
///
/// So: a call to `input(` must have `.on_edit(` within the same expression.
/// Crude, and it catches the only shape this bug has ever taken.
pub(crate) fn check_inputs_are_bound(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for dir in ["crates/app/src", "apps/desktop/src"] {
        for path in crate::rs_files(&root.join(dir)) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let lines: Vec<&str> = text.lines().collect();
            for (number, line) in lines.iter().enumerate() {
                // The definition itself, and the gallery's static mock, are not
                // calls to it.
                if !line.contains("input(")
                    || line.contains("fn input")
                    || line.contains("field_static")
                {
                    continue;
                }
                // The builder chain runs until the call is closed; ten lines is
                // past the longest one in the app and short enough that an
                // unrelated `on_edit` further down cannot satisfy it.
                let window = lines[number..lines.len().min(number + 10)].join("\n");
                if !window.contains(".on_edit(") {
                    problems.push(format!(
                        "{}:{} builds a text input with no `.on_edit(..)` — it will draw a \
                         caret and discard every keystroke",
                        path.display(),
                        number + 1,
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// **No em-dash reaches a person** (D-097).
///
/// Checked on string literals rather than on comments: what a reader sees is
/// the product's voice, and the dash is a tell. Comments are ours and are not
/// shipped, so the rule is written down for them and enforced here.
///
/// Deliberately crude — any `—` inside a pair of quotes on a line. A false
/// positive is a sentence to rewrite, which is the outcome either way.
pub(crate) fn check_no_em_dash(root: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for dir in [
        "crates/app/src",
        "apps/desktop/src",
        "crates/ui/src",
        "crates/client/src",
    ] {
        for path in crate::rs_files(&root.join(dir)) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") || !line.contains('—') {
                    continue;
                }
                // Inside quotes, or inside a continued string literal — both
                // of which end up in front of somebody.
                if line.contains('"') || trimmed.starts_with(|c: char| c.is_alphanumeric()) {
                    problems.push(format!(
                        "{}:{} has an em-dash in text a person reads — use a colon, a \
                         semicolon or a full stop",
                        path.display(),
                        number + 1,
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// **`render` comes from `@react-email/render`, never from the components
/// package** (D-099).
///
/// `@react-email/render` declares a `workerd` export condition and ships an
/// edge build. `@react-email/components` re-exports the same function with no
/// such condition, so a Workers bundle takes its browser build and `render`
/// arrives as something that is not a function. Production answered
/// `TypeError: render2 is not a function` for every email it ever tried to
/// send — invitations, address verification, password resets — and the only
/// visible symptom was mail that never arrived.
///
/// **No test can catch this.** `vitest` runs in Node, where the browser build
/// works; `apps/api`'s live suite runs against `workerd` but cannot
/// authenticate to this app. The import is the thing that differs, so the
/// import is what is checked.
pub(crate) fn check_email_render_import(root: &Path) -> Result<(), Vec<String>> {
    let dir = root.join("apps/auth/src/email");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Err(vec![format!("{} is unreadable", dir.display())]);
    };

    let mut problems = Vec::new();
    let mut checked = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "tsx" && e != "ts") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            if !line.contains("render") || !line.trim_start().starts_with("import") {
                continue;
            }
            checked += 1;
            if line.contains("@react-email/components") {
                problems.push(format!(
                    "{}:{} imports `render` from `@react-email/components`, which has no \
                     `workerd` build — use `@react-email/render` or no email will send",
                    path.display(),
                    number + 1,
                ));
            }
        }
    }

    // **The absence of a violation is not the same as having looked.** If the
    // import disappears entirely — renamed file, restructured module — this
    // check would pass forever while guarding nothing.
    if checked == 0 && problems.is_empty() {
        problems.push(format!(
            "{} imports `render` nowhere; this guard is no longer looking at anything",
            dir.display(),
        ));
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}
