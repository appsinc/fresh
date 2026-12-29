//! The edits every tool has: rename, delete, duplicate, group, copy, paste.
//!
//! Split from `canvas_tests.rs` at the 800-line cap. None of these is about
//! the canvas: they are what a layer tree offers whether or not anything is
//! drawn, which is the same seam `layers.rs` is split on.

use super::*;

/// Renaming a layer writes its name, and refuses an empty one.
#[test]
fn renaming_a_layer_writes_its_name() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");

    s.rename_selection("  Pay button  ");
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Pay button"),
        "trimmed, so a stray space is not part of the name",
    );

    s.rename_selection("   ");
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Pay button"),
        "an empty name would leave a row with nothing to click to fix it",
    );
}

/// Delete removes the selection, and never the page.
///
/// **The page is the ground everything sits on.** Deleting it leaves a file
/// with nothing to draw into and no way to make one, which is a door that
/// locks behind you.
#[test]
fn delete_removes_the_selection_but_never_the_page() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let before = client::tree::rows(&s.doc.editor).len();
    let page = crate::document::page(&s.doc.editor).expect("a page");

    let leaf = client::tree::rows(&s.doc.editor)
        .into_iter()
        .rev()
        .find(|r| !r.expandable)
        .expect("a leaf");
    s.doc.editor.selection_mut().select(leaf.node);
    s.delete_selection();
    assert_eq!(client::tree::rows(&s.doc.editor).len(), before - 1);
    assert!(
        s.doc.editor.selection().is_empty(),
        "and nothing is selected"
    );

    s.doc.editor.selection_mut().select(page);
    let standing = client::tree::rows(&s.doc.editor).len();
    s.delete_selection();
    assert_eq!(
        client::tree::rows(&s.doc.editor).len(),
        standing,
        "the page survives being asked to delete itself",
    );
}

/// Duplicate copies the whole subtree, not just its root.
///
/// **A shallow copy is not a duplicate.** Copying one node and leaving its
/// children produces an empty box where the person expected the thing they
/// were looking at.
#[test]
fn duplicate_copies_the_whole_subtree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node).len();
    let before = client::tree::rows(&s.doc.editor).len();

    s.doc.editor.selection_mut().select(parent.node);
    s.duplicate_selection();

    let after = client::tree::rows(&s.doc.editor).len();
    assert_eq!(
        after - before,
        kids + 1,
        "the copy brought its children: {kids} of them plus the root",
    );
    let copy = s
        .doc
        .editor
        .selection()
        .key()
        .expect("the copy is selected");
    assert_ne!(copy, parent.node, "and it is a new node, not the original");
    assert_eq!(
        s.doc.editor.children(copy).len(),
        kids,
        "with the same children",
    );
}

/// Grouping wraps siblings in a frame, where the first of them was.
///
/// **Where matters.** Appending the group at the end instead moves the whole
/// group to the bottom of its parent, which is a reorder nobody asked for.
#[test]
fn grouping_wraps_siblings_in_place() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node);
    assert!(kids.len() >= 2, "the fixture has siblings to group");
    let (first, second) = (kids[0], kids[1]);
    let was_at = s
        .doc
        .editor
        .children(parent.node)
        .iter()
        .position(|n| *n == first)
        .expect("a position");

    s.doc.editor.selection_mut().set(vec![second, first]);
    s.group_selection();

    let group = s.doc.editor.selection().key().expect("the group");
    assert_eq!(
        s.doc.editor.children(group),
        vec![first, second],
        "both moved in, in document order rather than selection order",
    );
    assert_eq!(
        s.doc
            .editor
            .children(parent.node)
            .iter()
            .position(|n| *n == group),
        Some(was_at),
        "and the group sits where the first of them was",
    );
}

/// Ungrouping leaves the children where the group was.
#[test]
fn ungrouping_leaves_the_children_in_place() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node);
    let (first, second) = (kids[0], kids[1]);
    let before = s.doc.editor.children(parent.node);

    s.doc.editor.selection_mut().set(vec![first, second]);
    s.group_selection();
    s.ungroup_selection();

    assert_eq!(
        s.doc.editor.children(parent.node),
        before,
        "group then ungroup is where you started",
    );
}

/// Grouping across two parents is refused.
///
/// **A group spanning parents would move nodes out of frames they were
/// deliberately put in**, which is a bigger edit than the one asked for.
#[test]
fn grouping_refuses_nodes_from_different_parents() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let rows = client::tree::rows(&s.doc.editor);
    let deep = rows
        .iter()
        .find(|r| r.depth >= 2)
        .expect("a deep node")
        .node;
    let shallow = rows
        .iter()
        .find(|r| r.depth == 1)
        .expect("a shallow node")
        .node;
    let before = client::tree::rows(&s.doc.editor).len();

    s.doc.editor.selection_mut().set(vec![deep, shallow]);
    s.group_selection();

    assert_eq!(
        client::tree::rows(&s.doc.editor).len(),
        before,
        "no group was made",
    );
}

/// Copy and paste carry the subtree, not a reference to it.
///
/// **Values, not ids.** An id means nothing in another document, and the
/// clipboard has to survive closing the file it was filled from.
#[test]
fn paste_recreates_the_copied_subtree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let source = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(source.node).len();
    let name = s
        .doc
        .editor
        .document()
        .get(source.node, client::tree::NAME)
        .unwrap_or_default()
        .to_owned();

    s.doc.editor.selection_mut().select(source.node);
    s.copy_selection();

    // Paste into a different frame, to prove it is a copy rather than a move.
    let elsewhere = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.node != source.node && r.depth > 0)
        .expect("another frame");
    s.doc.editor.selection_mut().select(elsewhere.node);
    s.paste();

    let pasted = s.doc.editor.selection().key().expect("the pasted node");
    assert_ne!(pasted, source.node, "a new node, not the original");
    assert_eq!(
        s.doc.editor.children(pasted).len(),
        kids,
        "with the children it was copied with",
    );
    assert_eq!(
        s.doc.editor.document().get(pasted, client::tree::NAME),
        Some(name.as_str()),
        "and its properties",
    );
    assert!(
        s.doc.editor.children(elsewhere.node).contains(&pasted),
        "landing where it was pasted",
    );
    assert!(
        client::tree::rows(&s.doc.editor)
            .iter()
            .any(|r| r.node == source.node),
        "and the original is still there: this is a copy, not a move",
    );
}

/// Pasting twice makes two copies, so the clipboard is not consumed.
#[test]
fn the_clipboard_survives_being_pasted() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.copy_selection();

    let before = client::tree::rows(&s.doc.editor).len();
    s.doc.editor.selection_mut().select(node);
    s.paste();
    let once = client::tree::rows(&s.doc.editor).len();
    s.paste();
    let twice = client::tree::rows(&s.doc.editor).len();

    assert!(once > before, "the first paste landed");
    assert_eq!(
        twice - once,
        once - before,
        "and the second landed the same amount, so copying once is enough",
    );
}
