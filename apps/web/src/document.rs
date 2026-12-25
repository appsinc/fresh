//! Opening a document.
//!
//! **A real frame, parsed by `crates/doc`, not a hand-written seed.**
//! `apps/desktop` seeds its editor from a table of layers because it was built
//! before the parser existed; this shell opens JSX, which is what the product
//! actually does and what `apps/site` already does on the server.
//!
//! Going through `Command` rather than building a `Document` directly is
//! deliberate: the editor's invariants — selection, history, the op log — are
//! only maintained on that path, and a document assembled behind its back would
//! be one `undo` away from disagreeing with itself.

use client::tree::{NAME, TAG};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::jsx::{Node, node::key};

/// The actor this shell edits as.
///
/// A placeholder until a document is opened over `crates/sync`, which takes its
/// actor from the connection and never from the client (D-062).
const ACTOR: u32 = 1;

/// The frame the shell opens with.
///
/// Bundled rather than fetched: this slice is "open a document and render it",
/// and a network dependency would make a rendering failure and a fetch failure
/// look the same. The sync client replaces this.
const FRAME: &str = include_str!("../assets/Home.jsx");

/// Parse the bundled frame into an editor.
#[must_use]
pub(crate) fn seeded() -> Editor {
    let mut editor = Editor::new(ACTOR);
    // A frame that will not parse is a bug in a file we ship, not a user error,
    // so the shell opens empty rather than pretending — and the layer count in
    // the caption makes that visible immediately.
    if let Ok(tree) = doc::jsx::parse_frame(FRAME, "Home") {
        let mut first = None;
        insert(&mut editor, ROOT, &tree.root, &mut first);
        if let Some(node) = first {
            editor.selection_mut().select(node);
        }
    }
    // Opening is setup, not something the user did: leaving it undoable would
    // let the first `undo` empty the document.
    editor.clear_history();
    editor
}

/// Insert one node and its children, depth first.
fn insert(editor: &mut Editor, parent: NodeId, node: &Node, first: &mut Option<NodeId>) {
    // Text is content, not a layer: a layer panel showing a row per word is a
    // panel nobody can read. Its content becomes the parent's name instead.
    if node.is_text() {
        return;
    }

    let props = vec![
        (NAME.to_string(), label(node)),
        (TAG.to_string(), node.tag().to_string()),
    ];

    let Ok(applied) = editor.run(Command::Insert {
        parent,
        place: Place::Last,
        props,
    }) else {
        return;
    };

    let Some(id) = applied.ops.iter().find_map(|op| match op {
        Op::InsertNode { node, .. } => Some(*node),
        _ => None,
    }) else {
        return;
    };

    if first.is_none() {
        *first = Some(id);
    }

    for child in node.children() {
        insert(editor, id, child, first);
    }
}

/// What a layer is called.
///
/// A node's own text child if it has one, because that is what a designer named
/// it in the file; otherwise the tag, which is what Figma shows for an unnamed
/// frame.
fn label(node: &Node) -> String {
    node.children()
        .iter()
        .find_map(|c| c.get(key::TEXT))
        .map_or_else(|| node.tag().to_string(), ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use client::tree;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// The frame we ship must parse. If it does not, the shell opens empty and
    /// the only symptom is a layer panel nobody notices is wrong.
    #[test]
    fn the_bundled_frame_parses() {
        assert!(
            doc::jsx::parse_frame(FRAME, "Home").is_ok(),
            "the frame this crate ships does not parse"
        );
    }

    #[test]
    fn opening_the_document_produces_a_layer_tree() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        assert!(rows.len() >= 6, "got {} rows", rows.len());
        assert!(rows.iter().any(|r| r.label == "Projects"));
        assert!(rows.iter().any(|r| r.label == "Storefront"));
    }

    /// Text is content, not a layer. A row per word is a panel nobody can read.
    #[test]
    fn text_nodes_do_not_become_layers() {
        let rows = tree::rows(&seeded());
        assert!(
            !rows.iter().any(|r| r.label == "#text"),
            "a text node became a layer: {rows:?}"
        );
    }

    /// A node's text names it; an unnamed one falls back to its tag.
    #[test]
    fn a_layer_is_named_by_its_text_or_its_tag() {
        let rows = tree::rows(&seeded());
        assert!(rows.iter().any(|r| r.label == "Checkout"), "named by text");
        assert!(rows.iter().any(|r| r.label == "div"), "or by tag");
    }

    #[test]
    fn the_document_opens_with_a_selection() {
        let rows = tree::rows(&seeded());
        assert_eq!(
            rows.iter().filter(|r| r.selected).count(),
            1,
            "exactly one row is selected on open"
        );
    }

    /// Opening is setup, not an edit. Leaving it on the undo stack would let
    /// the first `undo` empty the document a user had just opened.
    #[test]
    fn opening_is_not_undoable() {
        let mut editor = seeded();
        assert!(editor.undo().is_none(), "opening left history behind");
        assert!(!tree::rows(&editor).is_empty(), "and the document survived");
    }
}
