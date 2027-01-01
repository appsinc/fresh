//! The JSX front end: source text to node tree and back.
//!
//! `docs/specs/0004-jsx-subset.md` is normative. Where this disagrees with it,
//! the spec is right and this is a bug.
//!
//! We accept a **subset** of what `oxc_parser` parses and never extend its
//! grammar (D-019). Everything outside the subset is refused with the code the
//! spec names, because an error reading only "unsupported" sends the reader to
//! compiler source — which these specs exist to prevent.

pub mod cva;
mod declare;
pub mod expand;
pub mod frame;
pub mod ids;
pub mod node;
pub mod parse;
pub mod print;
pub mod props;
pub mod svg;

pub use cva::{Binding, Compound, Cva};
pub use expand::{Expansion, Library, expand};
pub use frame::{Frame, load_document, load_frame};
pub use ids::{Ids, Reconciliation};
pub use node::{Node, TEXT_TAG, Tree};
pub use parse::{Failure, Rule, parse_frame};
pub use print::{print_element, print_frame};
pub use props::{Prop, PropType, Props, quote, unquote};
