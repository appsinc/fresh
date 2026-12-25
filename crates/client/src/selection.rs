//! What is selected, and how a keyboard moves it.
//!
//! Selection is **not** part of the document. It is per-person and per-session:
//! two people editing the same file select different things, and neither
//! selection is a fact about the file. So it lives here and never becomes an op
//! — which also means it is never undone by a collaborator and never synced.
//!
//! Order is insertion order rather than document order. "The first thing I
//! picked" is what an alignment command means by *the key object*, and sorting
//! that away would silently change which node anchors an align.

use alloc::vec::Vec;

use crdt::NodeId;

/// The selected nodes, in the order they were chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    nodes: Vec<NodeId>,
}

impl Selection {
    #[must_use]
    pub const fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Replace the selection with exactly these nodes, de-duplicated.
    pub fn set(&mut self, nodes: impl IntoIterator<Item = NodeId>) {
        self.nodes.clear();
        for node in nodes {
            self.add(node);
        }
    }

    /// Select one node, replacing whatever was selected.
    pub fn select(&mut self, node: NodeId) {
        self.nodes.clear();
        self.nodes.push(node);
    }

    /// Add to the selection. A node already selected keeps its original
    /// position, so the key object does not change under a shift-click.
    pub fn add(&mut self, node: NodeId) {
        if !self.nodes.contains(&node) {
            self.nodes.push(node);
        }
    }

    /// Add if absent, remove if present — a modifier-click.
    pub fn toggle(&mut self, node: NodeId) {
        if let Some(at) = self.nodes.iter().position(|n| *n == node) {
            self.nodes.remove(at);
        } else {
            self.nodes.push(node);
        }
    }

    pub fn remove(&mut self, node: NodeId) {
        self.nodes.retain(|n| *n != node);
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    #[must_use]
    pub fn contains(&self, node: NodeId) -> bool {
        self.nodes.contains(&node)
    }

    #[must_use]
    pub fn nodes(&self) -> &[NodeId] {
        &self.nodes
    }

    /// The anchor for commands that need one — align, distribute, "match size".
    ///
    /// The *first* chosen, not the last. Figma anchors on the key object and so
    /// do we; picking the last would make an align move the thing the user was
    /// aiming at.
    #[must_use]
    pub fn key(&self) -> Option<NodeId> {
        self.nodes.first().copied()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Drop anything that is no longer in the document.
    ///
    /// Called after every edit, including edits that arrived from somebody else.
    /// A selection holding a removed node is a selection the inspector will try
    /// to read properties from, and a dangling id is how that becomes a blank
    /// panel nobody can explain.
    pub fn retain_live(&mut self, live: impl Fn(NodeId) -> bool) {
        self.nodes.retain(|node| live(*node));
    }

    /// Follow nodes that were re-created under new ids.
    ///
    /// Undoing a delete cannot restore the original node — a tombstone is
    /// permanent (D-035) — so the node comes back with a new id. Without this
    /// the user undoes a delete, sees the shape return, and finds nothing
    /// selected.
    pub fn remap(&mut self, mapping: &[(NodeId, NodeId)]) {
        for node in &mut self.nodes {
            if let Some((_, new)) = mapping.iter().find(|(old, _)| old == node) {
                *node = *new;
            }
        }
    }
}

impl FromIterator<NodeId> for Selection {
    fn from_iter<I: IntoIterator<Item = NodeId>>(iter: I) -> Self {
        let mut selection = Self::new();
        for node in iter {
            selection.add(node);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn selecting_replaces_and_adding_accumulates() {
        let mut selection = Selection::new();
        selection.select(1);
        assert_eq!(selection.nodes(), [1]);
        selection.add(2);
        assert_eq!(selection.nodes(), [1, 2]);
        selection.select(3);
        assert_eq!(selection.nodes(), [3], "select replaces");
    }

    #[test]
    fn the_key_object_is_the_first_chosen() {
        let mut selection = Selection::new();
        selection.select(5);
        selection.add(6);
        selection.add(7);
        // Align anchors on this. Taking the last would move the node the user
        // was aiming at, which is the opposite of what they asked for.
        assert_eq!(selection.key(), Some(5));
    }

    #[test]
    fn re_adding_does_not_move_the_key_object() {
        let mut selection = Selection::new();
        selection.select(5);
        selection.add(6);
        selection.add(5);
        assert_eq!(selection.nodes(), [5, 6], "no duplicate, no reorder");
        assert_eq!(selection.key(), Some(5));
    }

    #[test]
    fn toggling_adds_then_removes() {
        let mut selection = Selection::new();
        selection.toggle(1);
        assert!(selection.contains(1));
        selection.toggle(1);
        assert!(!selection.contains(1));
        assert!(selection.is_empty());
    }

    #[test]
    fn a_removed_node_is_dropped_rather_than_left_dangling() {
        let mut selection: Selection = [1, 2, 3].into_iter().collect();
        selection.retain_live(|node| node != 2);
        assert_eq!(selection.nodes(), [1, 3]);
    }

    #[test]
    fn a_re_created_node_is_followed_to_its_new_id() {
        // Undo of a delete cannot restore the id, so selection follows the
        // replacement. Without this the shape comes back unselected.
        let mut selection: Selection = [1, 2].into_iter().collect();
        selection.remap(&[(2, 99)]);
        assert_eq!(selection.nodes(), [1, 99]);
    }

    #[test]
    fn remapping_leaves_unrelated_nodes_alone() {
        let mut selection: Selection = [1, 2].into_iter().collect();
        selection.remap(&[(7, 8)]);
        assert_eq!(selection.nodes(), [1, 2]);
    }

    #[test]
    fn set_de_duplicates_and_keeps_first_appearance() {
        let mut selection = Selection::new();
        selection.set(vec![4, 5, 4, 6]);
        assert_eq!(selection.nodes(), [4, 5, 6]);
    }
}
