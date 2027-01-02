//! The application: state, commands, selection, history, screens.
//!
//! `apps/desktop` and `apps/web` are thin shells around this and must not fork
//! it. Behaviour that exists in one shell and not the other is a prop, never a
//! second copy.
//!
//! No platform code — paths, environment and network go through `platform`.
//! This is what makes Windows and Linux a rollout step rather than a port (D-026).
//!
//! Local-first: sign-in is a capability unlock, not a door. The desktop editor
//! works fully signed out (D-01 offers *Work offline*, D-05 *Local only*). The
//! browser editor is the one surface where sign-in is mandatory, because there is
//! no local file story in a tab at v1.
//!
//! # The editing loop
//!
//! [`Editor`] owns the document and is the only way to change it: every mutation
//! is a [`Command`] that is checked and lowered to [`crdt::Op`]s. The document
//! is private and there is no mutable accessor, so "all edits go through
//! commands" is a property of the type rather than a rule to remember. MCP, the
//! UI and sync therefore cannot diverge — there is one path.
//!
//! Two things about this are consequences of decisions already made, not choices
//! taken here:
//!
//! **Undo is presence-aware** (`0008-collaboration.md`). Ops that arrive from
//! another actor go through [`Editor::receive`], which applies and records
//! nothing. Our stack cannot contain a collaborator's op because nothing on that
//! path touches it.
//!
//! **A deleted node never comes back.** A tombstone is permanent (D-035), so
//! undoing a delete re-creates the subtree under *fresh ids* and reports the
//! mapping. Selection follows it. Anything else holding an id must too.

#![forbid(unsafe_code)]

extern crate alloc;

pub mod autolayout;
pub mod blur;
pub mod command;
pub mod component;
pub mod creative;
pub mod editor;
pub mod gradient;
pub mod history;
pub mod image;
pub mod importing;
pub mod layout;
pub mod live;
pub mod page;
pub mod paint;
pub mod proto;
pub mod radius;
pub mod select_same;
pub mod selection;
pub mod selection_colours;
pub mod shadow;
pub mod svg;
pub mod theme;
pub mod tokens_export;
pub mod tree;
pub mod vector_motion;

pub use command::{Command, NodeRef, Place, Refusal};
pub use editor::{Applied, Editor, ROOT};
pub use history::{Entry, History};
pub use layout::{Rect, Space};
pub use live::Live;
pub use selection::Selection;
pub use tree::{Kind, Row};
