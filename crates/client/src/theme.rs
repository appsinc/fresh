//! The document's theme, as a node.
//!
//! `0036-variables-and-modes.md` is normative. The decision this file embodies
//! is that **the theme lives in the CRDT**, as a reserved node whose properties
//! are the variables — so editing one is a [`crate::Command`] like every other
//! edit, and undo, sync and MCP stay one path rather than three.
//!
//! It also gets the merge semantics right for nothing: LWW-per-property (D-035)
//! is exactly what a token table wants. Two designers editing different
//! variables never conflict, and two editing the same one resolve by stamp like
//! any other property.
//!
//! `theme.css` is still the serialised form. The node is the runtime model and
//! the file is what gets written at commit time — the same split the tree
//! already has with JSX (`0008-collaboration.md`: CRDT the tree, not the text).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;
use doc::theme::{Namespace, Theme};

use crate::command::{Command, Place};
use crate::editor::{Editor, ROOT};
use crate::tree::TAG;

/// The tag marking the theme node. Not an element name, so it cannot collide —
/// the convention `0004-jsx-subset.md` set with `#text` and `#frag`.
pub const TAG_VALUE: &str = Theme::NODE_TAG;

/// The theme node, if the document has one.
///
/// A document without one is normal: an empty document, or one from before the
/// theme existed. Callers get an empty [`Theme`], which resolves no tokens —
/// visibly wrong rather than quietly substituting our own values, which would
/// make a user's document look like our design system.
#[must_use]
pub fn node(editor: &Editor) -> Option<NodeId> {
    editor
        .children(ROOT)
        .into_iter()
        .find(|node| editor.document().get(*node, TAG) == Some(TAG_VALUE))
}

/// The document's theme.
#[must_use]
pub fn of(editor: &Editor) -> Theme {
    let Some(node) = node(editor) else {
        return Theme::default();
    };
    let props = editor.document().properties(node);
    Theme::from_node(
        props
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    )
}

/// The command that creates a theme node carrying `tokens`.
///
/// Returns the command rather than running it, like every other edit in this
/// crate: the caller owns the editor and the undo stack, and a helper that ran
/// commands behind their back would be a second way in.
#[must_use]
pub fn create(tokens: &[(Namespace, &str, &str)]) -> Command {
    let mut props = Vec::with_capacity(tokens.len() + 1);
    props.push((TAG.to_string(), TAG_VALUE.to_string()));
    for (ns, token, value) in tokens {
        props.push((Theme::property(*ns, token), (*value).to_string()));
    }
    Command::Insert {
        parent: ROOT,
        // First, so it is stable: the theme is not a layer and its position
        // among layers is meaningless, but a position that moved would make
        // every document diff noisier than the edit that caused it.
        place: Place::First,
        props,
    }
}

/// The command that sets one variable.
///
/// A `Command::Set` and nothing more — the four ops stay four (D-035), and a
/// variable edit is undoable, syncs and is visible to MCP for free.
///
/// `None` when the document has no theme node to edit, so a caller can disable
/// the control rather than silently doing nothing.
#[must_use]
pub fn set(editor: &Editor, ns: Namespace, token: &str, value: &str) -> Option<Command> {
    Some(Command::Set {
        node: node(editor)?,
        key: Theme::property(ns, token),
        value: value.to_string(),
    })
}

/// The `theme.css` this document would write.
#[must_use]
pub fn to_css(editor: &Editor) -> String {
    of(editor).to_css()
}

/// The command that removes one variable.
///
/// **A `Set` to the empty string.** The CRDT's four ops carry no property
/// removal (D-035), and `doc::Theme::declare` already skips an empty value,
/// so "set to nothing" and "absent" are one state. That also makes removal
/// merge like any other write: two designers deleting and recolouring the
/// same token resolve by stamp rather than by op type.
#[must_use]
pub fn remove(editor: &Editor, ns: Namespace, token: &str) -> Option<Command> {
    Some(Command::Set {
        node: node(editor)?,
        key: Theme::property(ns, token),
        value: String::new(),
    })
}

/// The commands that rename a variable, keeping its value **and its users**.
///
/// Every class and component source that referenced the old name follows it.
/// An earlier version moved only the theme entry, reasoning that rewriting
/// layers was a mass edit nobody asked for; one hand-driven rename showed
/// what that means in practice: the renamed token's fill vanished from the
/// canvas, because in this format the *name is the reference*. Figma never
/// detaches a usage on rename (references there are ids), and that is the
/// parity bar: a rename is one logical change, however many properties
/// carry it.
#[must_use]
pub fn rename(editor: &Editor, ns: Namespace, from: &str, to: &str) -> Option<Vec<Command>> {
    let theme_node = node(editor)?;
    let value = of(editor).get(ns, from)?.to_string();
    if to.is_empty() || to == from {
        return None;
    }
    let mut commands = vec![
        Command::Set {
            node: theme_node,
            key: Theme::property(ns, to),
            value,
        },
        Command::Set {
            node: theme_node,
            key: Theme::property(ns, from),
            value: String::new(),
        },
    ];
    for node in editor.document().nodes() {
        if let Some(class) = editor.document().get(node, crate::layout::CLASS) {
            let moved = doc::theme::follow_class(class, ns, from, to);
            if moved != class {
                commands.push(Command::Set {
                    node,
                    key: crate::layout::CLASS.to_string(),
                    value: moved,
                });
            }
        }
        if let Some(source) = editor.document().get(node, crate::component::SOURCE) {
            let moved = doc::theme::follow_words(source, ns, from, to);
            if moved != source {
                commands.push(Command::Set {
                    node,
                    key: crate::component::SOURCE.to_string(),
                    value: moved,
                });
            }
        }
    }
    Some(commands)
}
