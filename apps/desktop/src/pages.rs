//! Pages: the level of the tree the rail and the canvas are rooted at.
//!
//! Split from `edit.rs` at the 800-line cap, and the seam is a real one: D-100
//! made a page a node under the root, and everything here is about *which*
//! page is being shown. What stays behind is what an edit does to the layers
//! inside one.

use crate::State;

impl State {
    /// The layer rows that are actually visible, with a collapsed subtree
    /// hidden.
    ///
    /// **Hidden by ancestry, not by depth.** Skipping while the next row is
    /// deeper looks right and breaks the moment two collapsed siblings sit
    /// next to each other.
    /// Give the document a page if it has none, and put its layers inside it.
    ///
    /// **Run on every tick, and free when there is nothing to do.** D-100's
    /// migration is carried in the client rather than in a format version:
    /// there is nothing to version, because the shape is a tree either way.
    ///
    /// Returns whether anything changed, so the caller can redraw.
    pub(crate) fn migrate_pages(&mut self) -> bool {
        let commands = client::page::ensure(&self.doc.editor);
        let Some(create) = commands.first().cloned() else {
            return false;
        };
        let Ok(applied) = self.doc.run(create) else {
            return false;
        };
        self.agent.record(&applied.ops);
        let Some(page) = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        }) else {
            return false;
        };
        for command in client::page::moves_into(page, commands[1..].to_vec()) {
            if let Ok(applied) = self.doc.run(command) {
                self.agent.record(&applied.ops);
            }
        }
        self.page = Some(page);
        self.edits += 1;
        true
    }

    /// Which page the rail and the canvas are showing.
    ///
    /// The one that was chosen, as long as it is still there; otherwise the
    /// document's first. A page that was deleted by a collaborator must not
    /// leave this shell pointing at a tombstone.
    #[must_use]
    pub(crate) fn active_page(&self) -> Option<crdt::NodeId> {
        let pages = client::page::all(&self.doc.editor);
        self.page
            .filter(|page| pages.contains(page))
            .or_else(|| pages.first().copied())
    }

    /// The pages list the rail draws.
    #[must_use]
    pub(crate) fn page_rows(&self) -> Vec<crate::screens::editor::PageRow> {
        let active = self.active_page();
        client::page::all(&self.doc.editor)
            .into_iter()
            .map(|node| crate::screens::editor::PageRow {
                node,
                name: client::page::name_of(&self.doc.editor, node),
                active: Some(node) == active,
            })
            .collect()
    }

    /// Show a page.
    pub(crate) fn choose_page(&mut self, page: crdt::NodeId) {
        if self.page == Some(page) {
            return;
        }
        self.page = Some(page);
        // A selection inside the page being left means an inspector showing a
        // node nobody can see.
        self.doc.editor.selection_mut().clear();
        self.edits += 1;
    }

    /// Add a page, and show it.
    pub(crate) fn new_page(&mut self) {
        let name = format!("Page {}", client::page::all(&self.doc.editor).len() + 1);
        let Ok(applied) = self.doc.run(client::page::create(&name)) else {
            return;
        };
        self.agent.record(&applied.ops);
        if let Some(page) = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        }) {
            self.page = Some(page);
            self.doc.editor.selection_mut().clear();
        }
        self.edits += 1;
    }
}
