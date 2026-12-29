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

impl State {
    /// Wrap the selection in a new frame.
    ///
    /// **The group goes where the first member was**, and takes the others in
    /// document order. Appending it at the end instead moves the whole group
    /// to the bottom of its parent, which is a reorder nobody asked for.
    pub(crate) fn group_selection(&mut self) {
        let mut nodes: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        if nodes.len() < 2 {
            return;
        }
        // Only siblings can be grouped: a group spanning two parents would
        // have to move nodes out of frames they were deliberately put in.
        let Some(parent) = self.parent_of(nodes[0]) else {
            return;
        };
        if nodes.iter().any(|n| self.parent_of(*n) != Some(parent)) {
            return;
        }
        let order = self.doc.editor.children(parent);
        nodes.sort_by_key(|n| order.iter().position(|c| c == n).unwrap_or(usize::MAX));

        let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Before(nodes[0]),
            props: vec![
                (client::tree::NAME.to_string(), "Group".to_owned()),
                (client::tree::TAG.to_string(), "div".to_owned()),
                (
                    client::layout::CLASS.to_string(),
                    "flex flex-col".to_owned(),
                ),
            ],
        }) else {
            return;
        };
        self.agent.record(&applied.ops);
        self.edits += 1;
        let Some(group) = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        }) else {
            return;
        };

        for node in nodes {
            if let Ok(applied) = self.doc.run(client::Command::Move {
                node,
                parent: group,
                place: client::Place::Last,
            }) {
                self.agent.record(&applied.ops);
                self.edits += 1;
            }
        }
        self.doc.editor.selection_mut().select(group);
        self.field = 0;
    }

    /// Unwrap a group, leaving its children where it was.
    pub(crate) fn ungroup_selection(&mut self) {
        let Some(group) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(parent) = self.parent_of(group) else {
            return;
        };
        let children = self.doc.editor.children(group);
        if children.is_empty() {
            return;
        }
        // **Before the group, in order**, so the children end up where the
        // group was rather than at the end of its parent.
        for child in &children {
            if let Ok(applied) = self.doc.run(client::Command::Move {
                node: *child,
                parent,
                place: client::Place::Before(group),
            }) {
                self.agent.record(&applied.ops);
                self.edits += 1;
            }
        }
        if let Ok(applied) = self.doc.run(client::Command::Remove { nodes: vec![group] }) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
        self.doc.editor.selection_mut().set(children);
        self.field = 0;
    }
}

impl State {
    /// Put the selection on the clipboard.
    ///
    /// **The subtree, serialised as properties and children**, rather than a
    /// node id: an id is only meaningful in the document it came from, and
    /// pasting into another file has to carry the thing itself.
    pub(crate) fn copy_selection(&mut self) {
        let nodes: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        self.clipboard = nodes.iter().map(|n| self.capture(*n)).collect();
    }

    /// Read a subtree out of the document.
    fn capture(&self, node: crdt::NodeId) -> Clipped {
        Clipped {
            props: self.doc.editor.document().properties(node),
            children: self
                .doc
                .editor
                .children(node)
                .into_iter()
                .map(|child| self.capture(child))
                .collect(),
        }
    }

    /// Paste the clipboard into the selection, or beside it.
    pub(crate) fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let parent = self
            .doc
            .editor
            .selection()
            .key()
            .and_then(|node| {
                // Into a frame, beside anything else: the same rule a drag
                // follows, so the two cannot mean different things.
                if self.can_hold_children(node) {
                    Some(node)
                } else {
                    self.parent_of(node)
                }
            })
            .or_else(|| crate::document::page(&self.doc.editor))
            .unwrap_or(client::ROOT);

        let clipped = core::mem::take(&mut self.clipboard);
        let mut made = Vec::new();
        for item in &clipped {
            if let Some(node) = self.paste_into(item, parent) {
                made.push(node);
            }
        }
        self.clipboard = clipped;
        if !made.is_empty() {
            self.doc.editor.selection_mut().set(made);
            self.field = 0;
        }
    }

    fn paste_into(&mut self, item: &Clipped, parent: crdt::NodeId) -> Option<crdt::NodeId> {
        let applied = self
            .doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props: item.props.clone(),
            })
            .ok()?;
        self.agent.record(&applied.ops);
        self.edits += 1;
        let node = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })?;
        for child in &item.children {
            self.paste_into(child, node);
        }
        Some(node)
    }
}

/// A subtree on the clipboard.
///
/// **Values, not ids.** An id means nothing in another document, and the
/// clipboard has to survive closing the file it was filled from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Clipped {
    pub props: Vec<(String, String)>,
    pub children: Vec<Clipped>,
}

impl State {
    /// Start renaming a layer where its name is drawn.
    ///
    /// **Selected, not just filled**, like every other rename in this app: a
    /// caret parked at the end turns "type the new name" into
    /// `Old nameNew name`, which is what happened the first time anybody drove
    /// the dashboard's.
    pub(crate) fn begin_rename(&mut self, node: crdt::NodeId) {
        let name = self
            .doc
            .editor
            .document()
            .get(node, client::tree::NAME)
            .unwrap_or_default()
            .to_owned();
        let end = name.len();
        self.rename_field.text = name;
        self.rename_field.set_selection(0, end);
        self.rename_field.focused = true;
        // Focus is a `Tx` request, not a flag: see `picker::open_picker`.
        self.focus_field = Some("rename");
        self.doc.editor.selection_mut().select(node);
        self.renaming = Some(node);
    }

    /// Keep what was typed.
    pub(crate) fn commit_rename(&mut self) {
        let Some(node) = self.renaming.take() else {
            return;
        };
        self.focus_field = None;
        self.rename_field.focused = false;
        // One path for the write, shared with MCP's `rename_node` and with
        // whatever else grows a rename: an empty name is refused there, which
        // is where it should be refused.
        let name = self.rename_field.text.clone();
        self.doc.editor.selection_mut().select(node);
        self.rename_selection(&name);
    }

    /// Stop renaming and change nothing.
    pub(crate) fn cancel_rename(&mut self) {
        self.renaming = None;
        self.focus_field = None;
        self.rename_field.focused = false;
        self.rename_field.text.clear();
    }
}
