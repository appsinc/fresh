//! What a click or a tool does to the document.
//!
//! Split from `main.rs` at the 800-line cap, and the seam is a real one:
//! everything here changes the document or the view, and `main.rs` is the
//! shell that owns the state they change. Each of these is the single place a
//! given action lives, so the toolbar, the keyboard and an agent over MCP
//! cannot disagree about what "insert a frame" means.

use crate::State;

impl State {
    /// The variants in force for the document.
    /// Select whatever is under the pointer on the canvas.
    ///
    /// **The pointer position comes from the last move, not from the press.**
    /// Rune's press handler carries no coordinates, and a click is always
    /// preceded by a move over the same element, so the two agree. A press with
    /// no move before it (a synthetic one in a test) selects nothing rather
    /// than selecting whatever was last hovered, which is why the field is
    /// cleared when the pointer leaves.
    /// Choose a tool. Refuses the ones that do not work yet.
    ///
    /// Refusing in one place rather than at each call site is what keeps the
    /// toolbar, the keyboard and any future command palette agreeing about
    /// which tools are real.
    pub(crate) fn choose_tool(&mut self, tool: crate::tools::Tool) {
        if tool.available() {
            self.tool = tool;
        }
    }

    /// What a press on the canvas does, which is whatever the tool says.
    pub(crate) fn press_canvas(&mut self) {
        if self.tool.inserts() {
            self.insert_here();
        } else {
            self.select_at_pointer();
        }
    }

    /// Create the first frame, at one of D-21's sizes.
    ///
    /// A size rather than a drag, because the empty state is reached before
    /// anybody has drawn anything and a drag on a blank canvas has no
    /// reference to size against.
    pub(crate) fn insert_frame(&mut self, w: f32, h: f32) {
        // **A new file has no `@theme`, so it has no colours.** Every `bg-*`
        // resolves through the document's own variables, and a frame created
        // before the theme exists came out `000000` at 0% -- an invisible
        // rectangle you can select and cannot see. The first frame brings the
        // document's defaults with it.
        if client::theme::of(&self.doc.editor).tokens().is_empty() {
            if let Ok(applied) = self
                .doc
                .run(client::theme::create(crate::document::NEW_FILE_TOKENS))
            {
                self.agent.record(&applied.ops);
            }
        }
        let parent = crate::document::page(&self.doc.editor).unwrap_or(client::ROOT);
        let props = vec![
            (client::tree::NAME.to_string(), "Frame".to_owned()),
            (client::tree::TAG.to_string(), "div".to_owned()),
            (
                client::layout::CLASS.to_string(),
                // Arbitrary lengths, which `0004-tailwind-subset.md` accepts
                // because a static one is a deterministic lookup (D-022).
                format!(
                    "flex flex-col w-[{}px] h-[{}px] bg-page",
                    w as i64, h as i64
                ),
            ),
        ];
        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            if let Some(node) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            self.agent.record(&applied.ops);
            self.edits += 1;
            self.fit_to(w, h);
        }
    }

    /// Zoom and pan so a `w` x `h` frame sits centred in the canvas slot.
    ///
    /// **Because a 1440-wide frame does not fit a 936-wide slot.** Created at
    /// 100% you see its top-left corner and nothing else, which reads as the
    /// frame having been put somewhere wrong rather than as the viewport being
    /// too small for it.
    fn fit_to(&mut self, w: f32, h: f32) {
        let (sw, sh) = self.canvas_slot;
        let inset = crate::document_scene::INSET;
        // A margin so the frame does not touch the slot's edges, and a cap at
        // 100%: zooming *in* on a small frame is not fitting, it is magnifying.
        let zoom = ((sw - inset * 2.0) / w)
            .min((sh - inset * 2.0) / h)
            .min(1.0);
        let zoom = if zoom.is_finite() && zoom > 0.01 {
            zoom
        } else {
            1.0
        };
        self.view.zoom = zoom;
        // The frame is laid out at `inset` from the page origin, so centring it
        // means panning to where its centre sits minus half the slot.
        self.view.pan = [
            inset + w / 2.0 - sw / (2.0 * zoom),
            inset + h / 2.0 - sh / (2.0 * zoom),
        ];
    }

    /// Insert the current tool's node, and select it.
    ///
    /// **Into the selection when it can hold children, otherwise beside it.**
    /// A new frame dropped at the page root whenever anything was selected
    /// would be technically correct and useless: the thing you had selected is
    /// almost always the thing you meant to add to.
    pub(crate) fn insert_here(&mut self) {
        let Some((name, tag, class)) = self.tool.seed() else {
            return;
        };
        // **An empty document has no page, and that is where every file
        // starts.** This used to return here, which meant the one state every
        // real file opens in was the one state where no tool could create
        // anything: pick Text on a new file, click the canvas, nothing. The
        // root is always there, so a document with nothing in it inserts into
        // it and the result becomes the page.
        let fallback = crate::document::page(&self.doc.editor).unwrap_or(client::ROOT);
        let parent = self
            .doc
            .editor
            .selection()
            .key()
            .filter(|node| {
                // A text layer takes no children, so inserting into one would
                // make a tree the subset cannot serialise.
                client::tree::Kind::from_tag(
                    self.doc
                        .editor
                        .document()
                        .get(*node, client::tree::TAG)
                        .unwrap_or_default(),
                ) == client::tree::Kind::Frame
            })
            .unwrap_or(fallback);
        let mut props = vec![
            (client::tree::NAME.to_string(), name.to_string()),
            (client::tree::TAG.to_string(), tag.to_string()),
            (client::layout::CLASS.to_string(), class.to_string()),
        ];
        if let Some(text) = self.tool.placeholder() {
            props.push((doc::jsx::node::key::TEXT.to_string(), text.to_string()));
        }
        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            if let Some(node) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            // Back to Select, like every editor: a tool that stayed armed
            // would put a second frame inside the first on the next click.
            self.tool = crate::tools::Tool::Select;
        }
    }

    pub(crate) fn select_at_pointer(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        // Element-local points to canvas space: undo the zoom, then the pan.
        let canvas_x = x / self.view.zoom + self.view.pan[0];
        let canvas_y = y / self.view.zoom + self.view.pan[1];
        match crate::document_scene::hit(&self.doc.editor, self.active(), canvas_x, canvas_y) {
            Some(node) => {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            // Clicking the empty canvas clears the selection, which is what
            // every editor does and what makes D-15 reachable by mouse.
            None => self.doc.editor.selection_mut().clear(),
        }
    }

    /// Select the nth row of the layers tree.
    ///
    /// By index rather than by [`crdt::NodeId`] because the panel is drawn
    /// from `tree::rows` and the handler has to close over something `'static`
    /// and because the index is what the row *is*, so a click cannot select
    /// a node that is not on screen.
    pub(crate) fn select_nth(&mut self, index: usize) {
        let rows = client::tree::rows(&self.doc.editor);
        if let Some(row) = rows.get(index) {
            self.doc.editor.selection_mut().select(row.node);
            // The inspector's focused field belongs to the old selection; a
            // new node has its own rows and keeping the index would land the
            // caret on whatever happened to sit at that position.
            self.field = 0;
        }
    }
}
