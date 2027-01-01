//! Pages: the level of the tree a layer panel is rooted at.
//!
//! `D-100` is normative. A page is a node under the root tagged `#page`,
//! beside the `#theme` node (0036) and by the same convention
//! `0004-jsx-subset.md` set with `#text` and `#frag`: a reserved tag cannot
//! collide with an element name. Its children are the layers.
//!
//! **Each page writes its own JSX file.** A JSX module has one default export,
//! so several pages in one module is either several roots, which nothing in a
//! codebase reads as one thing, or a wrapper component that exists only
//! because we put it there. One page to one component file is a shape a
//! developer already has a name for.
//!
//! # The migration
//!
//! A document written before D-100 holds its layers directly under the root.
//! [`ensure`] lifts them into a page, as a command like any other: undoable,
//! synced, and visible to MCP. It is **not** a format version, because there
//! is nothing to version: the shape is a tree either way, and a reader that
//! sees no page simply has not been through here yet.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;

use crate::command::{Command, Place};
use crate::editor::{Editor, ROOT};
use crate::tree::{NAME, TAG};

/// The tag marking a page node.
pub const TAG_VALUE: &str = "#page";

/// What a page is called when nothing named it.
pub const UNTITLED: &str = "Page 1";

/// How a page lays its artboards out.
///
/// **A row that does not stretch them.** A page is a canvas, not a frame: its
/// children are artboards with sizes of their own, and `items-start` is what
/// stops the cross axis from resizing them to match each other. The gap is
/// what D-16 draws between `Desktop · 1440` and `Mobile · 390`.
pub const LAYOUT: &str = "flex flex-row items-start gap-[64px]";

/// Every page in the document, in order.
#[must_use]
pub fn all(editor: &Editor) -> Vec<NodeId> {
    editor
        .children(ROOT)
        .into_iter()
        .filter(|node| editor.document().get(*node, TAG) == Some(TAG_VALUE))
        .collect()
}

/// A page's name.
#[must_use]
pub fn name_of(editor: &Editor, page: NodeId) -> String {
    editor
        .document()
        .get(page, NAME)
        .unwrap_or(UNTITLED)
        .to_string()
}

/// The command that creates a page.
///
/// Returned rather than run, like every other command in this crate: the
/// caller owns the editor and the undo stack.
#[must_use]
pub fn create(name: &str) -> Command {
    Command::Insert {
        parent: ROOT,
        place: Place::Last,
        props: vec![
            (TAG.to_string(), TAG_VALUE.to_string()),
            (NAME.to_string(), name.to_string()),
            (crate::layout::CLASS.to_string(), LAYOUT.to_string()),
        ],
    }
}

/// The command that renames one.
#[must_use]
pub fn rename(page: NodeId, name: &str) -> Command {
    Command::Set {
        node: page,
        key: NAME.to_string(),
        value: name.to_string(),
    }
}

/// What a document needs to become one with pages in it.
///
/// **The migration, as commands.** A document written before D-100 holds its
/// layers directly under the root; each of them moves into a page. An empty
/// document gets a page with nothing in it, because a file you cannot draw on
/// is not a file.
///
/// Returns an empty list when the document already has a page, so calling this
/// on every open is free and idempotent.
#[must_use]
pub fn ensure(editor: &Editor) -> Vec<Command> {
    if !all(editor).is_empty() {
        return Vec::new();
    }
    let orphans: Vec<NodeId> = editor
        .children(ROOT)
        .into_iter()
        .filter(|node| {
            !matches!(
                editor.document().get(*node, TAG),
                Some(crate::theme::TAG_VALUE | crate::component::TAG_VALUE)
            )
        })
        .collect();

    let mut out = vec![create(UNTITLED)];
    // The page's id is not known until the insert runs, so the caller runs
    // these in order and the moves name the page by position. `moves_into`
    // does that half, once the id exists.
    out.extend(orphans.into_iter().map(|node| Command::Move {
        node,
        // Filled in by `moves_into`: `ROOT` here is a placeholder the caller
        // never runs.
        parent: ROOT,
        place: Place::Last,
    }));
    out
}

/// [`ensure`]'s moves, pointed at the page that was just created.
///
/// **Two steps because an id does not exist until its insert runs.** Keeping
/// the shape honest rather than inventing a compound command: the CRDT's four
/// ops are four (D-035), and a command that created *and* moved would be a
/// fifth with no merge semantics of its own.
#[must_use]
pub fn moves_into(page: NodeId, commands: Vec<Command>) -> Vec<Command> {
    commands
        .into_iter()
        .map(|command| match command {
            Command::Move { node, place, .. } => Command::Move {
                node,
                parent: page,
                place,
            },
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{TAG_VALUE, UNTITLED, all, create, ensure, moves_into, name_of, rename};
    use crate::command::{Command, Place};
    use crate::editor::{Editor, ROOT};
    use crate::tree::{NAME, TAG};
    use alloc::string::ToString;
    use alloc::vec;

    fn editor() -> Editor {
        Editor::new(1)
    }

    fn run(editor: &mut Editor, command: Command) -> Option<crdt::NodeId> {
        let applied = editor.run(command).expect("the command applies");
        applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
    }

    /// A page is a node, and `all` finds it by its reserved tag.
    #[test]
    fn a_page_is_a_node_under_the_root() {
        let mut editor = editor();
        let page = run(&mut editor, create("Desktop")).expect("a page");
        assert_eq!(all(&editor), vec![page]);
        assert_eq!(name_of(&editor, page), "Desktop");
        assert_eq!(editor.document().get(page, TAG), Some(TAG_VALUE));

        run(&mut editor, rename(page, "Mobile"));
        assert_eq!(name_of(&editor, page), "Mobile");
    }

    /// A document written before D-100 keeps its layers, inside a page.
    ///
    /// **The migration is the part that has to be right.** A file whose layers
    /// vanished because the model changed under it is the worst thing a design
    /// tool can do, so this asserts the layers are still there and still in
    /// order rather than only that a page appeared.
    #[test]
    fn an_older_document_has_its_layers_lifted_into_a_page() {
        let mut editor = editor();
        // A theme, and two layers directly under the root: the old shape.
        let theme = run(
            &mut editor,
            Command::Insert {
                parent: ROOT,
                place: Place::First,
                props: vec![(TAG.to_string(), crate::theme::TAG_VALUE.to_string())],
            },
        )
        .expect("a theme");
        let mut layer = |name: &str| {
            run(
                &mut editor,
                Command::Insert {
                    parent: ROOT,
                    place: Place::Last,
                    props: vec![
                        (TAG.to_string(), "div".to_string()),
                        (NAME.to_string(), name.to_string()),
                    ],
                },
            )
            .expect("a layer")
        };
        let first = layer("Checkout page");
        let second = layer("Styleguide");

        let commands = ensure(&editor);
        assert_eq!(commands.len(), 3, "one page, and a move for each layer");
        let page = run(&mut editor, commands[0].clone()).expect("the page");
        for command in moves_into(page, commands[1..].to_vec()) {
            editor.run(command).expect("the move applies");
        }

        assert_eq!(all(&editor), vec![page]);
        assert_eq!(
            editor.children(page),
            vec![first, second],
            "both layers, in the order they were in",
        );
        assert!(
            editor.children(ROOT).contains(&theme),
            "and the theme stayed where it belongs",
        );
        assert_eq!(name_of(&editor, page), UNTITLED);
    }

    /// Running it twice changes nothing, so every open can call it.
    #[test]
    fn ensure_is_idempotent() {
        let mut editor = editor();
        let commands = ensure(&editor);
        let page = run(&mut editor, commands[0].clone()).expect("a page");
        assert_eq!(ensure(&editor), vec![], "nothing left to do");
        assert_eq!(all(&editor), vec![page]);
    }

    /// An empty document still gets a page: a file you cannot draw on is not
    /// a file.
    #[test]
    fn an_empty_document_gets_a_page_with_nothing_in_it() {
        let editor = editor();
        let commands = ensure(&editor);
        assert_eq!(commands.len(), 1);
        assert!(matches!(commands[0], Command::Insert { parent: ROOT, .. }));
    }
}
