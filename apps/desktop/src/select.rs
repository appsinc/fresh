//! What is selected, and how a press changes it.
//!
//! Split from `edit.rs` at the 800-line cap. The seam is real: everything here
//! answers *what is chosen*, and nothing here changes the document. A press
//! that inserts goes through `edit.rs`, because inserting is an edit that
//! happens to select afterwards.

use crate::State;

impl State {
    /// Select the nth *visible* layer row.
    ///
    /// **Visible, not absolute.** The rail draws folded subtrees away, so the
    /// index a row carries is its position in what is on screen; selecting by
    /// the full tree's index picks a different node the moment anything is
    /// folded.
    pub(crate) fn select_visible(&mut self, index: usize) {
        if let Some(row) = self.visible_rows().get(index) {
            self.doc.editor.selection_mut().select(row.node);
            self.field = 0;
        }
    }

    /// Start renaming the row at `index`, in place.
    pub(crate) fn rename_visible(&mut self, index: usize) {
        if let Some(row) = self.visible_rows().get(index) {
            let node = row.node;
            self.begin_rename(node);
        }
    }

    pub(crate) fn select_at_pointer(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        // Element-local points to canvas space: undo the zoom, then the pan.
        let canvas_x = x / self.view.zoom + self.view.pan[0];
        let canvas_y = y / self.view.zoom + self.view.pan[1];
        let Some(page) = self.active_page() else {
            return;
        };
        // A frame's label is the frame: clicking the name above the box
        // selects it, which is how a full-bleed frame stays selectable at
        // all. Before the hit test, because the label floats over whatever
        // artwork is behind it.
        let rects = crate::document_scene::rects(&self.doc.editor, page, self.active());
        if let Some(frame) = crate::chrome_scene::label_at(
            &self.doc.editor,
            page,
            &rects,
            self.view.zoom,
            canvas_x,
            canvas_y,
        ) {
            self.doc.editor.selection_mut().select(frame);
            self.field = 0;
            return;
        }
        match crate::document_scene::hit(&self.doc.editor, page, self.active(), canvas_x, canvas_y)
        {
            Some(node) => {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            // Clicking the empty canvas clears the selection, which is what
            // every editor does and what makes D-15 reachable by mouse.
            None => self.doc.editor.selection_mut().clear(),
        }
    }

    /// Add or remove the node under the pointer, for a shift-click.
    ///
    /// **Toggle, not add.** Shift-clicking something already chosen takes it
    /// back out, which is how every tool behaves and is the only way to drop
    /// one node from a selection without starting over.
    pub(crate) fn toggle_at_pointer(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        let (cx, cy) = self.to_canvas(x, y);
        let Some(page) = self.active_page() else {
            return;
        };
        if let Some(node) =
            crate::document_scene::hit(&self.doc.editor, page, self.active(), cx, cy)
        {
            self.doc.editor.selection_mut().toggle(node);
            self.field = 0;
        }
    }

    /// Select everything a marquee touches.
    ///
    /// **Intersecting, not containing.** Figma's default, and the useful one:
    /// requiring a node to be wholly inside means you cannot sweep a column of
    /// rows without starting outside the frame that holds them.
    pub(crate) fn select_in(&mut self, a: (f32, f32), b: (f32, f32)) {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        let Some(page) = crate::document::page(&self.doc.editor) else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let inset = crate::document_scene::INSET;
        let caught: Vec<crdt::NodeId> = client::layout::solve_with(
            &self.doc.editor,
            page,
            client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
            self.active(),
            &library,
            &theme,
        )
        .into_iter()
        // The page itself is the ground everything sits on; a marquee that
        // caught it would select the whole document on every sweep.
        .filter(|r| r.node != page)
        .filter(|r| {
            let (left, top) = (r.x + inset, r.y + inset);
            left < x1 && left + r.w > x0 && top < y1 && top + r.h > y0
        })
        .map(|r| r.node)
        .collect();
        // **Never an ancestor of something else it caught.** A sweep inside a
        // frame crosses the frame too -- it contains everything under the
        // pointer by definition -- so without this, dragging across two rows
        // selected the two rows *and* the artboard holding them, and the next
        // keystroke moved all three.
        let caught: Vec<crdt::NodeId> = caught
            .iter()
            .filter(|node| !caught.iter().any(|other| self.is_ancestor(**node, *other)))
            .copied()
            .collect();
        self.doc.editor.selection_mut().set(caught);
        self.field = 0;
    }

    /// Replace the selection with every node on the page sharing one trait
    /// with the key object: the context menu's Select same entries (0046).
    ///
    /// The scan is `client::select_same::matching`, the same definition the
    /// MCP tool answers with (D-020). An empty answer leaves the selection
    /// alone: losing what you had because nothing matched would turn a
    /// no-op into a surprise.
    pub(crate) fn select_same(&mut self, criterion: client::select_same::Criterion) {
        let Some(exemplar) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(page) = self.active_page() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let hits =
            client::select_same::matching(&self.doc.editor, page, exemplar, criterion, &theme);
        if hits.is_empty() {
            return;
        }
        self.doc.editor.selection_mut().set(hits);
        self.field = 0;
        self.edits += 1;
    }

    /// What a press on the canvas does, which is whatever the tool says.
    ///
    /// Takes the `Tx` because the Image tool's press opens a file dialog,
    /// which only a transaction can ask for.
    pub(crate) fn press_canvas(&mut self, tx: &mut rune::Tx) {
        // A press that reaches the canvas is a press outside the editor
        // overlay, so an in-place edit commits here, the way every editor
        // treats a click-away — a press on a ruler included.
        self.end_text_edit();
        // An armed eyedropper owns the next canvas press outright: sampling
        // must not also change the selection under the open picker.
        if self.sample_under_pointer() {
            return;
        }
        // Past those, a press in a ruler belongs to the rulers: it drags a
        // guide out (`begin_drag`), and must not select or insert through
        // the strip.
        if let Some((x, y)) = self.pointer
            && self.in_ruler(x, y)
        {
            return;
        }
        if self.creative.mode == crate::creative_state::EditorMode::Vector
            && self.vm.vector_tool == crate::vector_motion_state::VectorTool::Pen
            && let Some((x, y)) = self.pointer
        {
            let (cx, cy) = self.to_canvas(x, y);
            self.pen_plot_point(cx, cy);
            return;
        }
        if self.tool.inserts() {
            self.insert_here();
        } else if self.tool == crate::tools::Tool::Image {
            self.pick_image(tx);
        } else if self.tool == crate::tools::Tool::Comment {
            self.comment_here();
        } else {
            self.select_at_pointer();
        }
    }
}
