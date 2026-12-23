//! The document format: a declarative-only JSX subset and a constrained,
//! enumerable Tailwind subset. Parse, validate, serialise.
//!
//! Compiles to native, browser wasm and Workers wasm. Keep it that way:
//! no filesystem, no `tokio`, no ambient I/O, no threads. I/O is injected
//! by the caller. `cargo xtask check` enforces this.
//!
//! Blocked on the two subset specs before the grammar is written:
//! `docs/todos/02-up-next/0004-jsx-subset.md` and `0004-tailwind-subset.md`.

#![forbid(unsafe_code)]
