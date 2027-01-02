//! `z-*` paint order for absolute nodes (0042's stacking slice).
//!
//! Split from `document_scene.rs` at the 800-line cap: one function, one
//! concern, the order the flatten paints in.

use client::Editor;
use crdt::NodeId;
use doc::resolve::Active;

/// Paint order with `z-*` honoured: each rect sorts by the path of
/// `(z, sibling index)` pairs from the page down, lexicographically.
///
/// **Why a path and not a number.** A lifted node lifts its whole subtree,
/// and a parent's key is a prefix of its children's, so a stable sort keeps
/// every parent before its own content and moves subtrees as one piece.
/// `z` counts only on an absolutely positioned node, like CSS; what this
/// deliberately does not model is the rest of CSS's stacking-context rules
/// (opacity, transforms and friends creating contexts of their own).
pub(crate) fn stacked(
    editor: &Editor,
    solved: Vec<client::layout::Rect>,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::theme::Theme,
) -> Vec<client::layout::Rect> {
    // z only exists on absolute nodes, and absolute nodes are rare: skip the
    // whole walk when the page uses none.
    let mut lift: std::collections::HashMap<NodeId, i32> = std::collections::HashMap::new();
    for rect in &solved {
        let layout = client::layout::layout_of_with(
            editor,
            rect.node,
            client::layout::parent_axis(editor, rect.node, theme),
            rect.active,
            library,
            theme,
        );
        if layout.absolute
            && let Some(z) = client::paint::z_index_with(editor, rect.node, active, library, theme)
        {
            lift.insert(rect.node, z);
        }
    }
    if lift.is_empty() {
        return solved;
    }
    let key = |node: NodeId| -> Vec<(i32, usize)> {
        let mut path = Vec::new();
        let mut at = node;
        while let Some((parent, _)) = editor.document().placement(at) {
            let index = editor.children(parent).iter().position(|c| *c == at);
            path.push((lift.get(&at).copied().unwrap_or(0), index.unwrap_or(0)));
            at = parent;
        }
        path.reverse();
        path
    };
    let mut keyed: Vec<(Vec<(i32, usize)>, client::layout::Rect)> = solved
        .into_iter()
        .map(|rect| (key(rect.node), rect))
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    keyed.into_iter().map(|(_, rect)| rect).collect()
}
