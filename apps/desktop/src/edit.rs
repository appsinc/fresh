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
        if client::theme::of(&self.doc.editor).tokens().is_empty()
            && let Ok(applied) = self
                .doc
                .run(client::theme::create(crate::document::NEW_FILE_TOKENS))
        {
            self.agent.record(&applied.ops);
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
}

impl State {
    /// Move one inspector field by one notch.
    ///
    /// **The same path the `[` and `]` keys take**, lifted out of the key
    /// handler so a click and a keystroke cannot mean different things. On a
    /// number this is a step; on an enumeration it is the next member. Both
    /// are "the control moved one notch", which is what both inputs mean.
    pub(crate) fn step_layout(&mut self, field: crate::inspector::Field, forward: bool) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let Some(change) = field.step(&self.doc.editor, node, forward, &theme) else {
            return;
        };
        let command = client::layout::change(&self.doc.editor, node, change, &theme);
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
        // Clicking a field is also how you choose it, so the keyboard carries
        // on from wherever the pointer left off.
        self.focus_layout(field);
    }

    /// Put the inspector's keyboard focus on a field.
    fn focus_layout(&mut self, field: crate::inspector::Field) {
        let rows = crate::inspector::focus_rows(&self.doc.editor);
        if let Some(at) = rows
            .iter()
            .position(|f| matches!(f, crate::inspector::Focus::Layout(f) if *f == field))
        {
            self.field = at;
        }
    }

    /// Move one variant axis of the selected instance by one notch.
    pub(crate) fn step_variant(&mut self, axis: &str, forward: bool) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let library = client::component::library(&self.doc.editor);
        let Some(tree) = client::component::component_of(&self.doc.editor, node, &library) else {
            return;
        };
        let Some(found) = client::component::axes(&self.doc.editor, node, tree)
            .into_iter()
            .find(|a| a.name == axis)
        else {
            return;
        };
        let next = crate::inspector::cycle_value(&found.values, &found.selected, forward);
        let Some(command) =
            client::component::set_variant(&self.doc.editor, node, &library, axis, &next)
        else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Cycle one of the document's colour variables to its next value.
    ///
    /// The same edit the `V` key makes, but on the token you clicked rather
    /// than on whichever one the document calls its brand.
    pub(crate) fn cycle_token(&mut self, token: &str) {
        let theme = crate::document::theme(&self.doc.editor);
        let next = crate::document::next_value(&theme, token, self.active());
        let Some(command) =
            client::theme::set(&self.doc.editor, doc::theme::Namespace::Color, token, &next)
        else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Show or hide the left rail.
    pub(crate) const fn toggle_rail(&mut self) {
        self.rail_open = !self.rail_open;
    }
}

impl State {
    /// Zoom about a point in the slot, so what is under the pointer stays put.
    ///
    /// **About the pointer, not the centre.** Zooming about the centre moves
    /// whatever you were looking at off under your own cursor, which is the
    /// difference between a viewport you can aim and one you have to chase.
    pub(crate) fn zoom_at(&mut self, ticks: f32, x: f32, y: f32) {
        const MIN: f32 = 0.02;
        const MAX: f32 = 64.0;
        // The canvas point currently under the pointer.
        let before = (
            self.view.pan[0] + x / self.view.zoom,
            self.view.pan[1] + y / self.view.zoom,
        );
        // A multiplicative step, so each tick feels the same at every scale.
        let next = (self.view.zoom * 1.1_f32.powf(ticks)).clamp(MIN, MAX);
        self.view.zoom = next;
        // Put that same point back under the pointer.
        self.view.pan = [before.0 - x / next, before.1 - y / next];
    }

    /// Fit everything on the page in the view.
    pub(crate) fn zoom_to_fit(&mut self) {
        let Some(page) = crate::document::page(&self.doc.editor) else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let rects = client::layout::solve_with(
            &self.doc.editor,
            page,
            client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
            self.active(),
            &library,
            &theme,
        );
        let Some(first) = rects.first() else { return };
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for r in &rects {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.x + r.w);
            y1 = y1.max(r.y + r.h);
        }
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fit_to(w, h);
    }

    /// Zoom to 100%, keeping the slot's centre where it is.
    pub(crate) fn zoom_reset(&mut self) {
        let (sw, sh) = self.canvas_slot;
        self.zoom_at(
            (1.0_f32 / self.view.zoom).ln() / 1.1_f32.ln(),
            sw / 2.0,
            sh / 2.0,
        );
    }
}

impl State {
    /// Find an open file by id, across whichever shelf is showing.
    ///
    /// **All three lists, because a card can be in any of them.** Searching
    /// only the workspace's files meant a double press on a search result or
    /// an archived card found nothing and silently did nothing, which is the
    /// same dead control one layer down.
    pub(crate) fn file_by_id(&self, id: &str) -> Option<crate::api::FileRow> {
        self.workspace
            .files
            .iter()
            .chain(self.archive.iter())
            .chain(self.found.iter().flat_map(|(_, rows)| rows.iter()))
            .find(|f| f.id == id)
            .cloned()
    }
}

impl State {
    /// Close the open file and go back to the dashboard.
    ///
    /// **The tab's own close control.** It was drawn from the artboard and
    /// did nothing, so the only way out of a file was the Dashboard tab beside
    /// it, which does not close anything.
    pub(crate) fn close_file(&mut self) {
        self.file = None;
        self.live = false;
        self.place = crate::Place::Dashboard;
        // A document nobody is looking at should not keep a socket open, and
        // the agent should not be answering about a file that is not open.
        self.doc = client::Live::new(
            client::Editor::new(sync::LOCAL_ACTOR),
            sync::NativeSocket::offline(),
            "offline",
        );
        self.agent.reset(&[]);
        self.edits += 1;
    }

    /// Fold or unfold a layer in the tree.
    pub(crate) fn toggle_layer(&mut self, node: crdt::NodeId) {
        if !self.collapsed.remove(&node) {
            self.collapsed.insert(node);
        }
    }

    /// Fold or unfold one of the rail's sections.
    pub(crate) fn toggle_section(&mut self, section: crate::Section) {
        if !self.folded.remove(&section) {
            self.folded.insert(section);
        }
    }

    /// The layer rows that are actually visible, with a collapsed subtree
    /// hidden.
    ///
    /// **Hidden by ancestry, not by depth.** Skipping while the next row is
    /// deeper looks right and breaks the moment two collapsed siblings sit
    /// next to each other.
    pub(crate) fn visible_rows(&self) -> Vec<client::tree::Row> {
        let all = client::tree::rows(&self.doc.editor);
        let mut out: Vec<client::tree::Row> = Vec::with_capacity(all.len());
        // The depth at which everything below is hidden, if any.
        let mut hide_below: Option<u8> = None;
        for row in all {
            if let Some(depth) = hide_below {
                if row.depth > depth {
                    continue;
                }
                hide_below = None;
            }
            let collapsed = self.collapsed.contains(&row.node);
            out.push(row.clone());
            if collapsed && row.expandable {
                hide_below = Some(row.depth);
            }
        }
        out
    }
}

impl State {
    /// Move the selection's fill to the document's next colour variable.
    ///
    /// **Through the variables, not through raw hexes.** A fill that named a
    /// literal colour would be a value with nothing behind it: the document's
    /// `@theme` is what the canvas resolves against, and a fill outside it
    /// cannot follow a theme change.
    pub(crate) fn cycle_fill(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let names = theme.names(doc::theme::Namespace::Color);
        if names.is_empty() {
            return;
        }
        let library = client::component::library(&self.doc.editor);
        let classes =
            client::layout::classes_with(&self.doc.editor, node, self.active(), &library, &theme);
        let current = classes
            .accepted()
            .iter()
            .filter_map(|class| class.utility.strip_prefix("bg-"))
            .next_back();
        let at = current
            .and_then(|token| names.iter().position(|n| *n == token))
            .map_or(0, |at| (at + 1) % names.len());
        let next = format!("bg-{}", names[at]);

        // **Built from the *resolved* classes, not the node's own.** An
        // instance usually has no class of its own: its layout comes from its
        // component. Writing an override from the node's own string therefore
        // wrote a class that was only the fill, and the override replaced the
        // component's layout with nothing. Caught by a test asserting the
        // layout classes survived, which on an instance they did not.
        let kept: Vec<String> = classes
            .accepted()
            .iter()
            .map(|class| class.utility.clone())
            .filter(|c| !c.starts_with("bg-"))
            .collect();
        let mut class = kept.join(" ");
        if !class.is_empty() {
            class.push(' ');
        }
        class.push_str(&next);

        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: class,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

impl State {
    /// The selected node's box in canvas space, if there is one.
    pub(crate) fn selection_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let node = self.doc.editor.selection().key()?;
        let page = crate::document::page(&self.doc.editor)?;
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let inset = crate::document_scene::INSET;
        client::layout::solve_with(
            &self.doc.editor,
            page,
            client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
            self.active(),
            &library,
            &theme,
        )
        .into_iter()
        .find(|r| r.node == node)
        .map(|r| (r.x + inset, r.y + inset, r.w, r.h))
    }

    /// Start a drag: decide whether it resizes, pans, or does nothing.
    ///
    /// **Decided once, at the press.** Deciding per move would let a drag
    /// change its mind halfway because the pointer wandered off the handle it
    /// started on, which is the classic way a resize turns into a pan.
    /// Decide what a drag is, from the point it started at.
    ///
    /// **The press point comes from the drag event, not from the last pointer
    /// move.** `on_drag_start` carries no coordinates, so deciding there meant
    /// reading whatever `self.pointer` happened to hold: a press that arrives
    /// without a move over the element first -- which is every synthetic drag
    /// and some real ones -- decided against a stale position and silently
    /// refused to resize. The real app did nothing while the tests passed.
    pub(crate) fn begin_drag(&mut self, start_x: f32, start_y: f32) {
        self.drag = if self.tool == crate::tools::Tool::Hand {
            Some(Drag::Pan {
                from: self.view.pan,
            })
        } else {
            let (cx, cy) = self.to_canvas(start_x, start_y);
            // **The reach is a screen distance, so divide by the zoom.** In
            // canvas units a handle shrinks as you zoom out: at 58% the target
            // was four points across, which is smaller than anyone hits on the
            // first try.
            let reach = crate::document_scene::HANDLE / self.view.zoom.max(0.01);
            let grip = self.selection_rect().and_then(|rect| {
                crate::document_scene::grip_at(cx, cy, rect, reach)
                    .map(|grip| Drag::Resize { grip, rect })
            });
            // A handle resizes; anything else over a node moves it. The order
            // matters: a handle sits on its node's edge, so testing the node
            // first would mean the handles could never be grabbed.
            grip.or_else(|| {
                crate::document_scene::hit(&self.doc.editor, self.active(), cx, cy)
                    .map(|node| Drag::Move { node })
            })
            // Nothing under the press: sweep a marquee from it.
            .or(Some(Drag::Marquee { from: (cx, cy) }))
        };
    }

    /// A point in the canvas slot, in canvas space.
    pub(crate) fn to_canvas(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x / self.view.zoom + self.view.pan[0],
            y / self.view.zoom + self.view.pan[1],
        )
    }

    /// Carry a drag forward.
    ///
    /// **`dx` is travel since the press, not since the last event.** Rune says
    /// so and it matters: applying it as an increment compounds, and a drag of
    /// 160 points resized a frame from 1440 to 369 because four move events
    /// each applied a growing total to an already-changed box. Everything here
    /// measures from what was true at the press, so every event is idempotent
    /// and the last one alone would give the same answer.
    pub(crate) fn drag_by(&mut self, dx: f32, dy: f32) {
        match self.drag {
            Some(Drag::Pan { from }) => {
                self.view.pan = [from[0] - dx / self.view.zoom, from[1] - dy / self.view.zoom];
            }
            Some(Drag::Marquee { from }) => {
                let Some((px, py)) = self.pointer else { return };
                let to = self.to_canvas(px, py);
                self.select_in(from, to);
            }
            Some(Drag::Move { node }) => {
                // Moving follows the pointer rather than the delta: where it
                // lands is what matters, and the totals make this idempotent
                // for free.
                let Some((px, py)) = self.pointer else { return };
                let (cx, cy) = self.to_canvas(px, py);
                self.doc.editor.selection_mut().select(node);
                self.move_selection_to(cx, cy);
            }
            Some(Drag::Resize { grip, rect }) => {
                // The deltas arrive in slot points; the document is in canvas
                // units, so a drag at 50% zoom moves the edge twice as far as
                // the finger.
                let (dx, dy) = (dx / self.view.zoom, dy / self.view.zoom);
                let w = f32::from(grip.x).mul_add(dx, rect.2).max(MIN_SIDE);
                let h = f32::from(grip.y).mul_add(dy, rect.3).max(MIN_SIDE);
                self.resize_selection((grip.x != 0).then_some(w), (grip.y != 0).then_some(h));
            }
            None => {}
        }
    }

    /// Finish a drag.
    pub(crate) const fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Set the selection's width and height, in the class string that is its
    /// layout.
    ///
    /// **Arbitrary lengths, which the subset accepts** because a static one is
    /// a deterministic lookup (D-022). Writing a pixel value anywhere else
    /// would be a size the serialised JSX does not carry.
    pub(crate) fn resize_selection(&mut self, w: Option<f32>, h: Option<f32>) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        let mut kept: Vec<String> = current
            .split_whitespace()
            .filter(|c| {
                let sized = |p: &str| c.starts_with(p) && c.ends_with("px]");
                !(w.is_some() && sized("w-[") || h.is_some() && sized("h-["))
            })
            .map(ToOwned::to_owned)
            .collect();
        if let Some(w) = w {
            kept.push(format!("w-[{}px]", w.round() as i64));
        }
        if let Some(h) = h {
            kept.push(format!("h-[{}px]", h.round() as i64));
        }
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: kept.join(" "),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

/// The smallest a node can be dragged to.
///
/// **Not zero.** A node dragged to nothing cannot be grabbed again, so the
/// only way back is undo, and a person who has already let go of the mouse
/// does not know that yet.
const MIN_SIDE: f32 = 8.0;

/// What a drag on the canvas is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Drag {
    /// Reordering or reparenting a node, which is what moving is inside an
    /// auto-layout parent (D-033).
    Move { node: crdt::NodeId },
    /// Sweeping a selection rectangle from a point on empty canvas.
    Marquee { from: (f32, f32) },
    Pan {
        /// The view's pan when the drag began, for the same reason `Resize`
        /// keeps its rectangle: the deltas are totals.
        from: [f32; 2],
    },
    Resize {
        grip: crate::document_scene::Grip,
        /// The box when the drag began, so each step measures from a fresh
        /// rectangle rather than compounding rounding.
        rect: (f32, f32, f32, f32),
    },
}

impl State {
    /// Move the selection to wherever the pointer has dragged it.
    ///
    /// **Inside an auto-layout parent there is no free position**, so moving a
    /// node *is* reordering it, or reparenting it into the frame under the
    /// pointer. D-033 makes every frame auto layout, so a drag that wrote x
    /// and y would be a drag whose result the next layout pass discards.
    pub(crate) fn move_selection_to(&mut self, x: f32, y: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(target) =
            crate::document_scene::hit_excluding(&self.doc.editor, self.active(), x, y, node)
        else {
            return;
        };

        // The frame the pointer is over, or the one holding whatever it is
        // over: a node is dropped *into* a frame and *beside* anything else.
        let (parent, place) = if self.can_hold_children(target) {
            (target, client::Place::Last)
        } else {
            let Some(parent) = self.parent_of(target) else {
                return;
            };
            (parent, client::Place::Before(target))
        };
        if parent == node || self.is_ancestor(node, parent) {
            // Dropping a frame into itself or its own child would make a
            // cycle; the command refuses it, but refusing here keeps the
            // undo stack clean of a step that did nothing.
            return;
        }

        let command = client::Command::Move {
            node,
            parent,
            place,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Whether a node takes children.
    pub(crate) fn can_hold_children(&self, node: crdt::NodeId) -> bool {
        client::tree::Kind::from_tag(
            self.doc
                .editor
                .document()
                .get(node, client::tree::TAG)
                .unwrap_or_default(),
        ) == client::tree::Kind::Frame
    }

    /// The node whose child this is.
    pub(crate) fn parent_of(&self, node: crdt::NodeId) -> Option<crdt::NodeId> {
        client::tree::rows(&self.doc.editor)
            .iter()
            .map(|row| row.node)
            .chain(core::iter::once(client::ROOT))
            .find(|candidate| self.doc.editor.children(*candidate).contains(&node))
    }

    /// Whether `ancestor` is above `node` in the tree.
    fn is_ancestor(&self, ancestor: crdt::NodeId, mut node: crdt::NodeId) -> bool {
        while let Some(parent) = self.parent_of(node) {
            if parent == ancestor {
                return true;
            }
            node = parent;
        }
        false
    }
}

impl State {}

impl State {
    /// Step back one edit.
    ///
    /// **Undo is ops too.** A tombstone cannot be lifted (D-035), so undo
    /// re-creates; an agent that did not see those ops would read a document
    /// the designer has already moved past.
    pub(crate) fn undo(&mut self) {
        if let Some(applied) = self.doc.undo() {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Step forward again.
    pub(crate) fn redo(&mut self) {
        if let Some(applied) = self.doc.redo() {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

impl State {
    /// Turn a plain frame into an auto-layout one.
    ///
    /// **The Auto layout section's own `+`.** This used to be the `a` key, a
    /// shim standing in for a control that was drawn and dimmed; the control
    /// is the right home for it, and `a` went back to being a letter.
    /// `0010-roadmap.md` calls this the most-used command in Figma's
    /// equivalent, so it is not a minor one to lose.
    pub(crate) fn add_auto_layout(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        // Silent when the frame already is one, so it cannot push a no-op onto
        // the undo stack.
        let Some(command) = client::layout::to_auto_layout(&self.doc.editor, node, &theme) else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}
