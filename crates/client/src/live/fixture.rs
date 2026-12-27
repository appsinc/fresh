//! A document for the tests beside it.
//!
//! **Built through `Command`, not assembled behind the editor's back.** The
//! invariants these tests depend on — selection, history, the op log — are
//! maintained on that path and nowhere else, so a hand-made `Document` would
//! be one `undo` away from disagreeing with itself.
//!
//! Deliberately small and deliberately *ours*: the shells each open a real
//! frame of their own, and a test that depended on one of those would fail the
//! day somebody redrew it.

use alloc::string::ToString;

use crate::tree::{NAME, TAG};
use crate::{Command, Editor, Place, ROOT};

/// The actor these tests edit as. A real document takes its actor from the
/// connection and never from the client (D-062).
const ACTOR: u32 = 1;

/// Three layers in a frame, with the first selected.
pub(super) fn seeded() -> Editor {
    let mut editor = Editor::new(ACTOR);
    let mut first = None;

    for name in ["Header", "Body", "Footer"] {
        let props = vec![
            (NAME.to_string(), name.to_string()),
            (TAG.to_string(), "div".to_string()),
        ];
        if let Ok(applied) = editor.run(Command::Insert {
            parent: ROOT,
            place: Place::Last,
            props,
        }) && first.is_none()
        {
            first = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            });
        }
    }

    if let Some(node) = first {
        editor.selection_mut().select(node);
    }
    // Opening is setup, not something the user did: leaving it undoable would
    // let the first `undo` empty the document.
    editor.clear_history();
    editor
}
