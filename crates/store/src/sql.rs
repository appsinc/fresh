//! Binding parameters without naming a prepared statement (D-091).
//!
//! # Why every query in this crate goes through here
//!
//! `Client::query` prepares the statement under a name from a **process-global
//! counter** — `s0`, `s1`, `s2` — and leaves it on the session. Behind a
//! connection pool that is a trap with two halves:
//!
//! 1. A fresh process, or a fresh Worker isolate, starts the counter again at
//!    `s0` and is handed a pooled session that already has `s0` on it.
//! 2. The name only exists on the session that prepared it, so a statement
//!    prepared in one round trip and executed in the next is a bet that the
//!    pool gave us the same session twice.
//!
//! Production lost roughly **a fifth of every database-backed request** to
//! this, reads and writes alike, reported as `unexpected message from server`
//! because `tokio_postgres` was waiting for `ParseComplete` when Postgres's
//! complaint arrived. A diagnostic deployed against the real pool read the
//! session back as `prepared=[s1,s2,s0]`, and the same diagnostic put the two
//! paths side by side over 80 calls at two concurrency widths:
//!
//! ```text
//! query_typed (unnamed)  80 ok   0 failed
//! query      (named s0)  41 ok  39 failed
//! ```
//!
//! The `_typed` family sends `Parse`/`Bind`/`Describe`/`Execute`/`Sync` for
//! the **unnamed** statement in one exchange. Nothing is named, so nothing
//! collides, and nothing has to survive into a second round trip. The cost is
//! that the parameter types are ours to state rather than Postgres's to infer
//! — which is what [`text`] and [`flag`] are for.

use tokio_postgres::types::{ToSql, Type};

/// One bound parameter: the value, and the type Postgres should read it as.
pub(crate) type Param<'a> = (&'a (dyn ToSql + Sync), Type);

/// A `text` parameter — every id, name, token and owner in this crate.
///
/// Works for `Option<&str>` too, which is how the owner predicates say "match
/// any workspace" without a second statement.
pub(crate) fn text(value: &(dyn ToSql + Sync)) -> Param<'_> {
    (value, Type::TEXT)
}

/// A `boolean` parameter.
pub(crate) fn flag(value: &(dyn ToSql + Sync)) -> Param<'_> {
    (value, Type::BOOL)
}

/// A `bigint` parameter — hours, counts, anything integral.
pub(crate) fn int8(value: &(dyn ToSql + Sync)) -> Param<'_> {
    (value, Type::INT8)
}
