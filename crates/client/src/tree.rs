//! The layer tree, as rows.
//!
//! A flattened, depth-tagged view of the document for a panel to draw. It lives
//! here rather than in `apps/desktop` because `apps/web` draws the same tree
//! from the same document, and two copies of "what order are the layers in"
//! would drift the first time one of them learned about collapsing.
//!
//! This is a **view**: it reads the document and owns nothing. Changing what a
//! row shows is a command, never a mutation of a [`Row`].

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;

use crate::editor::{Editor, ROOT};

/// What a node is, for the one purpose of drawing it differently.
///
/// The artboard distinguishes exactly these three by icon and colour
/// (`0013-v1-screens.md`, D-16), so this is the design's distinction rather
/// than an invented taxonomy. Anything else is a [`Kind::Frame`] — a tree that
/// refused to draw an unknown node would be worse than one that draws it
/// plainly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Frame,
    Text,
    /// An instance of a component. Drawn in the accent colour.
    Instance,
}

impl Kind {
    /// The kind a node's `tag` means.
    ///
    /// **The JSX rule, which is already the document's** — `doc::jsx::Node::
    /// is_component` says a capitalised name resolves to a component and a
    /// lowercase one is a host element. `#text` is neither.
    ///
    /// This used to compare against the strings `"Frame"`, `"Text"` and
    /// `"Instance"`, which were an editor-only taxonomy invented in #26. The
    /// consequence was invisible until two shells existed: `apps/web` stores
    /// the real JSX tag, so **every layer in the browser read as a frame**,
    /// component instances included. One rule, taken from the format, is the
    /// only version of this that cannot drift.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag {
            doc::jsx::TEXT_TAG => Self::Text,
            _ if tag.chars().next().is_some_and(char::is_uppercase) => Self::Instance,
            _ => Self::Frame,
        }
    }
}

/// The property a node's display name lives under.
///
/// `prop:` because it is an authored property like any other — renaming a layer
/// is a `Set`, which is what makes it undoable for free.
pub const NAME: &str = "prop:name";
/// The property a node's kind lives under.
pub const TAG: &str = "tag";
/// The property marking a locked layer. `"true"` or absent — a lock is
/// document state (it syncs, it survives a restart), not an editor whim.
pub const LOCKED: &str = "prop:locked";

/// One row of the layer tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub node: NodeId,
    pub label: String,
    /// Indentation level. The root's children are depth 0.
    pub depth: u8,
    pub kind: Kind,
    pub selected: bool,
    /// Whether this node has children at all, so a panel knows to draw a
    /// disclosure control rather than a blank.
    pub expandable: bool,
    /// Whether the node's own class carries `hidden`.
    pub hidden: bool,
    /// Whether the node carries `prop:locked`.
    pub locked: bool,
}

/// The whole tree, flattened in document order.
///
/// Depth-first, because that is the order a layer panel reads in and the order
/// `children` already gives within a parent.
///
/// **Rooted at the document's first page when it has one** (D-100). A tree
/// rooted at the document would list every page's layers at once, which is
/// what a layer panel is for exactly not doing.
#[must_use]
pub fn rows(editor: &Editor) -> Vec<Row> {
    match crate::page::all(editor).first() {
        Some(page) => rows_of(editor, *page),
        None => rows_of_root(editor),
    }
}

/// The tree under one page.
#[must_use]
pub fn rows_of(editor: &Editor, page: NodeId) -> Vec<Row> {
    let mut out = Vec::new();
    for child in editor.children(page) {
        walk(editor, child, 0, &mut out);
    }
    out
}

/// The tree of a document that has not been through `page::ensure` yet.
fn rows_of_root(editor: &Editor) -> Vec<Row> {
    let mut out = Vec::new();
    for child in editor.children(ROOT) {
        // The theme is a node (`0036-variables-and-modes.md`) and it is not a
        // layer. A layer panel shows layers, so it is skipped here — which also
        // means a user can neither select nor delete it. That is correct for
        // the theme and would be a bug for anything else, which is why the
        // filter is one exact tag rather than a class of hidden nodes.
        // Reserved nodes are not layers: the theme (D-066) and component
        // definitions (`0038`). A layer panel shows layers, so neither can be
        // selected or deleted — correct for both, and a bug for anything else,
        // which is why this is an exact list rather than a class of hidden tags.
        if matches!(
            editor.document().get(child, TAG),
            Some(crate::theme::TAG_VALUE | crate::component::TAG_VALUE)
        ) {
            continue;
        }
        walk(editor, child, 0, &mut out);
    }
    out
}

fn walk(editor: &Editor, node: NodeId, depth: u8, out: &mut Vec<Row>) {
    let children = editor.children(node);
    out.push(Row {
        node,
        label: editor
            .document()
            .get(node, NAME)
            .unwrap_or("Layer")
            .to_string(),
        depth,
        kind: Kind::from_tag(editor.document().get(node, TAG).unwrap_or_default()),
        selected: editor.selection().contains(node),
        expandable: !children.is_empty(),
        // The node's *own* class, not the resolved list: the eye reflects
        // what this layer says, and a parent's `hidden` already removes the
        // whole subtree from the rail's canvas twin.
        hidden: editor
            .document()
            .get(node, crate::layout::CLASS)
            .is_some_and(|class| class.split_whitespace().any(|part| part == "hidden")),
        locked: editor.document().get(node, LOCKED) == Some("true"),
    });
    // Saturating, so a pathological document indents flat rather than wrapping
    // to zero and drawing a child at the root.
    let next = depth.saturating_add(1);
    for child in children {
        walk(editor, child, next, out);
    }
}

/// The node a selection move should land on.
///
/// Movement is through the *flattened* tree rather than through siblings,
/// because that is what the arrow keys mean in a layer panel: down goes to the
/// next visible row, which is often a child.
#[must_use]
pub fn step(rows: &[Row], from: Option<NodeId>, delta: isize) -> Option<NodeId> {
    if rows.is_empty() {
        return None;
    }
    let current = from.and_then(|node| rows.iter().position(|row| row.node == node));
    let next = match current {
        Some(at) => {
            let moved = at as isize + delta;
            // Clamp rather than wrap. A layer panel that jumps from the last
            // layer to the first on one keypress loses the user's place, and
            // the top and bottom of a tree are meaningful positions.
            moved.clamp(0, rows.len() as isize - 1) as usize
        }
        // Nothing selected: enter from whichever end the key implies.
        None if delta >= 0 => 0,
        None => rows.len() - 1,
    };
    rows.get(next).map(|row| row.node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, Place};
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// Build `parent > child` and return both ids.
    fn seed() -> (Editor, Vec<NodeId>) {
        let mut editor = Editor::new(1);
        let mut ids = Vec::new();
        // Real JSX tags, because that is what the document stores: a
        // lowercase host element, or a capitalised component name.
        let add = |editor: &mut Editor, parent: NodeId, name: &str, tag: &str| {
            let applied = editor
                .run(Command::Insert {
                    parent,
                    place: Place::Last,
                    props: vec![
                        (NAME.to_string(), name.to_string()),
                        (TAG.to_string(), tag.to_string()),
                    ],
                })
                .expect("insert");
            applied
                .ops
                .iter()
                .find_map(|op| match op {
                    crdt::Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
                .expect("an insert")
        };
        let page = add(&mut editor, ROOT, "Checkout page", "div");
        let header = add(&mut editor, page, "Header", "header");
        let logo = add(&mut editor, header, "Logo", doc::jsx::TEXT_TAG);
        let button = add(&mut editor, page, "Button", "Button");
        ids.extend([page, header, logo, button]);
        (editor, ids)
    }

    #[test]
    fn rows_are_depth_first_in_document_order() {
        let (editor, ids) = seed();
        let rows = rows(&editor);
        assert_eq!(
            rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["Checkout page", "Header", "Logo", "Button"]
        );
        assert_eq!(
            rows.iter().map(|r| r.depth).collect::<Vec<_>>(),
            [0, 1, 2, 1]
        );
        assert_eq!(rows[0].node, ids[0]);
    }

    #[test]
    fn a_row_carries_the_kind_the_artboard_draws() {
        let (editor, _) = seed();
        let rows = rows(&editor);
        assert_eq!(rows[0].kind, Kind::Frame);
        assert_eq!(rows[2].kind, Kind::Text);
        assert_eq!(rows[3].kind, Kind::Instance);
    }

    #[test]
    fn an_unfamiliar_host_element_draws_as_a_frame_rather_than_refusing() {
        let mut editor = Editor::new(1);
        editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![(TAG.to_string(), "marquee".to_string())],
            })
            .expect("insert");
        assert_eq!(rows(&editor)[0].kind, Kind::Frame);
    }

    #[test]
    fn a_capitalised_tag_is_an_instance_even_with_no_component_behind_it() {
        // The JSX rule is about the *name*, not about resolution. A swap can
        // name a component that is not there, and the row has to keep saying
        // what the node is rather than quietly demoting it to a frame.
        let mut editor = Editor::new(1);
        editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![(TAG.to_string(), "Missing".to_string())],
            })
            .expect("insert");
        assert_eq!(rows(&editor)[0].kind, Kind::Instance);
    }

    #[test]
    fn a_node_with_no_name_still_draws() {
        let mut editor = Editor::new(1);
        editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![],
            })
            .expect("insert");
        // A blank row is unclickable and unexplainable; a placeholder is not.
        assert_eq!(rows(&editor)[0].label, "Layer");
    }

    #[test]
    fn expandable_marks_only_nodes_with_children() {
        let (editor, _) = seed();
        let rows = rows(&editor);
        assert!(rows[0].expandable, "Checkout page has children");
        assert!(!rows[2].expandable, "Logo does not");
    }

    #[test]
    fn selection_is_reflected_on_the_row() {
        let (mut editor, ids) = seed();
        editor.selection_mut().select(ids[3]);
        let rows = rows(&editor);
        assert!(rows[3].selected);
        assert_eq!(rows.iter().filter(|r| r.selected).count(), 1);
    }

    #[test]
    fn stepping_moves_through_the_flattened_tree() {
        let (editor, ids) = seed();
        let rows = rows(&editor);
        // Down from the page goes to its *child*, which is what a layer panel
        // does and what sibling-only movement would get wrong.
        assert_eq!(step(&rows, Some(ids[0]), 1), Some(ids[1]));
        assert_eq!(step(&rows, Some(ids[1]), 1), Some(ids[2]));
        assert_eq!(step(&rows, Some(ids[2]), -1), Some(ids[1]));
    }

    #[test]
    fn stepping_clamps_at_both_ends() {
        let (editor, ids) = seed();
        let rows = rows(&editor);
        // Not wrapping: the top and bottom of a tree are places, and jumping
        // between them on one keypress loses where you were.
        assert_eq!(step(&rows, Some(ids[0]), -1), Some(ids[0]));
        let last = rows.last().unwrap().node;
        assert_eq!(step(&rows, Some(last), 1), Some(last));
    }

    #[test]
    fn stepping_with_nothing_selected_enters_from_the_right_end() {
        let (editor, _) = seed();
        let rows = rows(&editor);
        assert_eq!(step(&rows, None, 1), Some(rows[0].node));
        assert_eq!(step(&rows, None, -1), Some(rows.last().unwrap().node));
    }

    #[test]
    fn stepping_an_empty_tree_is_none() {
        let editor = Editor::new(1);
        assert_eq!(step(&rows(&editor), None, 1), None);
    }

    #[test]
    fn a_node_that_vanished_is_entered_from_the_start() {
        let (editor, _) = seed();
        let rows = rows(&editor);
        // A stale id — the node was removed by somebody else between frames.
        assert_eq!(step(&rows, Some(999_999), 1), Some(rows[0].node));
    }
}
