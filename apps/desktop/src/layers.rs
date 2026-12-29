//! Renaming, deleting and duplicating: the edits every tool has.
//!
//! Split from `edit.rs` at the 800-line cap. What these share is that none of
//! them is about the canvas: they are the operations a layer tree offers
//! whether or not anything is drawn, and every one goes through the command
//! set so that undo re-creates rather than restores (D-035).

use crate::State;

impl State {
    /// Rename the selected layer.
    pub(crate) fn rename_selection(&mut self, name: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let name = name.trim();
        // An empty name would make a row in the rail with nothing in it, and
        // nothing to click on to put the name back.
        if name.is_empty() {
            return;
        }
        let command = client::Command::Set {
            node,
            key: client::tree::NAME.to_string(),
            value: name.to_owned(),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Delete everything selected.
    ///
    /// **Permanent, and undoable.** A tombstone cannot be lifted (D-035), so
    /// undo re-creates rather than restores; that is why this goes through the
    /// command set rather than touching the document.
    pub(crate) fn delete_selection(&mut self) {
        let nodes: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        if nodes.is_empty() {
            return;
        }
        // The page is the ground everything sits on; deleting it leaves a file
        // with nothing to draw into and no way to make one.
        let page = crate::document::page(&self.doc.editor);
        let nodes: Vec<crdt::NodeId> = nodes.into_iter().filter(|n| Some(*n) != page).collect();
        if nodes.is_empty() {
            return;
        }
        if let Ok(applied) = self.doc.run(client::Command::Remove { nodes }) {
            self.agent.record(&applied.ops);
            self.edits += 1;
            self.doc.editor.selection_mut().clear();
            self.field = 0;
        }
    }

    /// Duplicate the selection, placing each copy after its original.
    ///
    /// **A deep copy, because a shallow one is not a duplicate.** Copying one
    /// node and leaving its children behind produces an empty box where the
    /// person expected the thing they were looking at.
    pub(crate) fn duplicate_selection(&mut self) {
        let nodes: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        let mut made = Vec::new();
        for node in nodes {
            let Some(parent) = self.parent_of(node) else {
                continue;
            };
            if let Some(copy) = self.copy_into(node, parent, client::Place::After(node)) {
                made.push(copy);
            }
        }
        if !made.is_empty() {
            self.doc.editor.selection_mut().set(made);
            self.field = 0;
        }
    }

    /// Copy a subtree under a parent, returning the new root.
    fn copy_into(
        &mut self,
        node: crdt::NodeId,
        parent: crdt::NodeId,
        place: client::Place,
    ) -> Option<crdt::NodeId> {
        let props = self.doc.editor.document().properties(node);
        let applied = self
            .doc
            .run(client::Command::Insert {
                parent,
                place,
                props,
            })
            .ok()?;
        self.agent.record(&applied.ops);
        self.edits += 1;
        let copy = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })?;
        for child in self.doc.editor.children(node) {
            self.copy_into(child, copy, client::Place::Last);
        }
        Some(copy)
    }
}
