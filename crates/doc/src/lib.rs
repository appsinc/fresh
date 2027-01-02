//! The document format: a declarative-only JSX subset and a constrained,
//! enumerable Tailwind subset. Parse, validate, serialise.
//!
//! The two subsets have their own specs and those are normative:
//! `docs/specs/0004-tailwind-subset.md` and `docs/specs/0004-jsx-subset.md`.
//! Where this crate disagrees with them, the spec is right and the code is a bug.
//!
//! Three things are implemented. The **class string**: parse, validate,
//! canonicalise, serialise, with classes outside the subset preserved inert
//! rather than dropped (D-055). The **JSX front end** over `oxc_parser`: source
//! to a node tree and back. And **component expansion**: instances resolved
//! against a library, props bound, slots filled, class conflicts settled by
//! `tailwind-merge` semantics.
//!
//! Expansion is a *view*. The CRDT owns the authored tree and
//! [`jsx::expand`] cannot reach it — which keeps a round trip a round trip.
//!
//! Compiles to native, browser wasm and Workers wasm. Keep it that way: no
//! filesystem, no `tokio`, no ambient I/O, no threads. I/O is injected by the
//! caller. `cargo xtask check` enforces this.

#![forbid(unsafe_code)]

extern crate alloc;

pub mod a11y;
pub mod assets;
pub mod autolayout;
pub mod bare;
pub mod chrome;
pub mod class;
pub mod colour_use;
pub mod conflict;
pub mod error;
pub mod family;
pub mod grid;
pub mod jsx;
pub mod layout;
pub mod proto;
pub mod resolve;
pub mod scope;
pub mod select_same;
pub mod stems;
pub mod theme;

pub use class::{Class, ClassList, Report, Variant, VariantKind, parse as parse_classes};
pub use conflict::{Group, merge as merge_classes};
pub use error::Reject;
pub use family::Section;
pub use layout::{Align, Axis, Dim, Justify, Layout, Sizing, Wrap};
pub use resolve::{Active, resolve, resolved_list};
pub use theme::{Namespace, Theme};
