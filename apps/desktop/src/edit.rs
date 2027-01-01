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
        // **The page being shown**, not the document's first: drawing on the
        // second page must not quietly add to the first.
        let parent = self
            .active_page()
            .or_else(|| crate::document::page(&self.doc.editor))
            .unwrap_or(client::ROOT);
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
    pub(crate) fn fit_to(&mut self, w: f32, h: f32) {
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
        let Some((name, tag, class)) = self.tool.seed(self.shape) else {
            return;
        };
        let mut props = vec![
            (client::tree::NAME.to_string(), name.to_string()),
            (client::tree::TAG.to_string(), tag.to_string()),
            (client::layout::CLASS.to_string(), class.to_string()),
        ];
        if let Some(text) = self.tool.placeholder() {
            props.push((doc::jsx::node::key::TEXT.to_string(), text.to_string()));
        }
        if let Some(node) = self.insert_with_props(props) {
            // D-18: the Text tool types immediately. The placeholder
            // seeds the node (so a walk-away leaves something visible),
            // and the editor opens with it selected, so the first
            // keystroke replaces it the way typing over a selection
            // always does.
            if tag == doc::jsx::TEXT_TAG {
                self.begin_text_edit(node);
            }
        }
    }

    /// Insert one node where a tool inserts, with the parent rule above.
    /// Selects what it made, disarms back to Select, and records the ops
    /// the way every other mutation does.
    ///
    /// Shared by [`Self::insert_here`] and the Image tool (0045), whose
    /// class is computed from the placed bytes rather than being a `seed`
    /// literal, so the two cannot disagree about where a new node lands.
    pub(crate) fn insert_with_props(
        &mut self,
        props: Vec<(String, String)>,
    ) -> Option<crdt::NodeId> {
        // **An empty document has no page, and that is where every file
        // starts.** This used to return here, which meant the one state every
        // real file opens in was the one state where no tool could create
        // anything: pick Text on a new file, click the canvas, nothing. The
        // root is always there, so a document with nothing in it inserts into
        // it and the result becomes the page.
        let fallback = self
            .active_page()
            .or_else(|| crate::document::page(&self.doc.editor))
            .unwrap_or(client::ROOT);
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
        let applied = self
            .doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props,
            })
            .ok()?;
        let made = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        });
        if let Some(node) = made {
            self.doc.editor.selection_mut().select(node);
            self.field = 0;
        }
        // The agent sees a tool's insert like any other edit, and the bump
        // is what runs the asset scan an image insert relies on.
        self.agent.record(&applied.ops);
        self.edits += 1;
        // Back to Select, like every editor: a tool that stayed armed
        // would put a second frame inside the first on the next click.
        self.tool = crate::tools::Tool::Select;
        made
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

    pub(crate) fn visible_rows(&self) -> Vec<client::tree::Row> {
        let all = match self.active_page() {
            Some(page) => client::tree::rows_of(&self.doc.editor, page),
            None => client::tree::rows(&self.doc.editor),
        };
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

impl State {}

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
        // Kept because `on_drag`'s deltas are totals from the press, and a
        // move needs the press point to add them to.
        self.drag_start = (start_x, start_y);
        self.drag = if self.tool == crate::tools::Tool::Hand {
            Some(Drag::Pan {
                from: self.view.pan,
            })
        } else if self.in_ruler(start_x, start_y) {
            // A press in a ruler drags a guide out of it, and must win over
            // everything else: the artwork under the strip is not pressable
            // through it.
            self.guide_drag_at(start_x, start_y)
        } else {
            let (cx, cy) = self.to_canvas(start_x, start_y);
            // **The reach is a screen distance, so divide by the zoom.** In
            // canvas units a handle shrinks as you zoom out: at 58% the target
            // was four points across, which is smaller than anyone hits on the
            // first try.
            let reach = crate::document_scene::HANDLE / self.view.zoom.max(0.01);
            // The box the handles are actually drawn on: centred where the
            // composed rotation put it, tested in its own unrotated frame.
            let spun = self.selection_spin();
            let grip = spun.and_then(|sel| {
                let (w, h) = sel.size;
                let rect = (
                    sel.spin.centre[0] - w / 2.0,
                    sel.spin.centre[1] - h / 2.0,
                    w,
                    h,
                );
                crate::document_scene::grip_at(cx, cy, rect, sel.spin.angle, reach).map(|grip| {
                    // With the Scale tool armed, a corner grip scales the
                    // selection instead of resizing one box (0046). Edge
                    // grips keep resizing: one axis has no proportion.
                    if self.tool == crate::tools::Tool::Scale && grip.x != 0 && grip.y != 0 {
                        Drag::Scale {
                            rect,
                            grip,
                            factor: 1.0,
                        }
                    } else {
                        Drag::Resize {
                            grip,
                            rect,
                            angle: sel.spin.angle,
                        }
                    }
                })
            });
            // A handle resizes; the band just outside a corner rotates; and
            // anything else over a node moves it. The order matters twice: a
            // handle sits on its node's edge, so testing the node first would
            // mean the handles could never be grabbed, and the rotate band
            // starts where the grip's reach ends.
            let page = self.active_page();
            grip.or_else(|| self.rotation_drag_at(cx, cy, reach))
                // An existing guide is grabbable between the handles and the
                // artwork: chrome over content, like the ring it draws with.
                .or_else(|| self.guide_drag_at(start_x, start_y))
                // A frame's label is the frame, for a press: dragging it
                // moves the frame, exactly as clicking it selects it.
                .or_else(|| {
                    let page = page?;
                    let rects = crate::document_scene::rects(&self.doc.editor, page, self.active());
                    crate::chrome_scene::label_at(
                        &self.doc.editor,
                        page,
                        &rects,
                        self.view.zoom,
                        cx,
                        cy,
                    )
                    .map(|node| Drag::Move { node, at: (cx, cy) })
                })
                .or_else(|| {
                    page.and_then(|page| {
                        crate::document_scene::hit(&self.doc.editor, page, self.active(), cx, cy)
                    })
                    .map(|node| Drag::Move { node, at: (cx, cy) })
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
                // A hand on the canvas outranks a follow (D-48).
                self.break_follow();
                self.view.pan = [from[0] - dx / self.view.zoom, from[1] - dy / self.view.zoom];
            }
            Some(Drag::Marquee { from }) => {
                let Some((px, py)) = self.pointer else { return };
                let to = self.to_canvas(px, py);
                self.select_in(from, to);
            }
            Some(Drag::Move { node, .. }) => {
                // **Where it would land, not where it lands.** The document is
                // left alone until the drag ends; this only moves the line the
                // canvas draws.
                let (sx, sy) = self.drag_start;
                let at = self.to_canvas(sx + dx, sy + dy);
                self.drag = Some(Drag::Move { node, at });
                self.doc.editor.selection_mut().select(node);
            }
            Some(Drag::Resize { grip, rect, angle }) => {
                // The deltas arrive in slot points; the document is in canvas
                // units, so a drag at 50% zoom moves the edge twice as far as
                // the finger.
                let (dx, dy) = (dx / self.view.zoom, dy / self.view.zoom);
                // A turned node's handles move along its own axes, so the
                // pointer's travel is read in the node's frame; otherwise
                // dragging a rotated corner grows the box sideways.
                let (dx, dy) = if angle == 0.0 {
                    (dx, dy)
                } else {
                    let (sin, cos) = angle.sin_cos();
                    (dx.mul_add(cos, dy * sin), dy.mul_add(cos, -(dx * sin)))
                };
                let w = f32::from(grip.x).mul_add(dx, rect.2).max(MIN_SIDE);
                let h = f32::from(grip.y).mul_add(dy, rect.3).max(MIN_SIDE);
                // **The reach is a screen distance**, like the handles': a
                // snap that got harder to hit as you zoomed out is one nobody
                // could rely on. Only a flat node snaps: the candidates are
                // world edges, which a turned box has no side parallel to.
                let page = self.active_page();
                let snapped = (angle == 0.0)
                    .then(|| self.doc.editor.selection().key().zip(page))
                    .flatten()
                    .map(|(node, page)| {
                        crate::document_scene::snap_size(
                            &self.doc.editor,
                            page,
                            self.active(),
                            node,
                            (w, h),
                            grip,
                            crate::document_scene::SNAP_REACH / self.view.zoom.max(0.01),
                        )
                    });
                let (w, h) = snapped.map_or((w, h), |s| (s.w, s.h));
                self.guides = snapped.map_or((None, None), |s| (s.guide_x, s.guide_y));
                self.resize_selection((grip.x != 0).then_some(w), (grip.y != 0).then_some(h));
            }
            Some(Drag::Scale { rect, grip, .. }) => {
                let (dx, dy) = (dx / self.view.zoom, dy / self.view.zoom);
                // The dominant travel decides the factor, so the gesture is
                // proportional whichever way the hand wanders.
                let fw = f32::from(grip.x).mul_add(dx, rect.2) / rect.2;
                let fh = f32::from(grip.y).mul_add(dy, rect.3) / rect.3;
                let factor = if (fw - 1.0).abs() >= (fh - 1.0).abs() {
                    fw
                } else {
                    fh
                };
                // The floor the resize keeps, proportionally: no side may
                // scale below the smallest grabbable box.
                let floor = MIN_SIDE / rect.2.min(rect.3).max(MIN_SIDE);
                self.drag = Some(Drag::Scale {
                    rect,
                    grip,
                    factor: factor.max(floor),
                });
            }
            // Like a move, a rotation only turns the preview the canvas
            // draws; the class is written once, when the drag ends.
            Some(Drag::Rotate { .. }) => self.rotate_drag_to(dx, dy),
            // And a guide: the line follows the pointer, the property is
            // written once, when the drag ends.
            Some(Drag::Guide { .. }) => self.guide_drag_to(dx, dy),
            None => {}
        }
    }

    /// Finish a drag.
    ///
    /// **Where a move is actually applied**: one command, one undo step, for a
    /// gesture a person experienced as one movement.
    pub(crate) fn end_drag(&mut self) {
        // The guides belong to the gesture, not to the document.
        self.guides = (None, None);
        if let Some(Drag::Move { node, at }) = self.drag {
            self.doc.editor.selection_mut().select(node);
            // An absolute node moves by its insets; a flow child's drag is a
            // reorder. The travel is measured from the press, like every
            // other drag delta in this file.
            let (sx, sy) = self.drag_start;
            let from = self.to_canvas(sx, sy);
            if !self.drag_absolute_by(node, at.0 - from.0, at.1 - from.1) {
                self.move_selection_to(at.0, at.1);
            }
        }
        if let Some(Drag::Rotate { node, to, .. }) = self.drag {
            self.apply_rotation(node, to);
        }
        if let Some(Drag::Guide { .. }) = self.drag {
            self.end_guide_drag();
        }
        if let Some(Drag::Scale { factor, .. }) = self.drag {
            self.scale_selection(factor);
        }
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
    ///
    /// **Carries where the pointer is, and applies nothing until the drag
    /// ends.** Moving on every event wrote one `Move` command per mouse
    /// position: the tree churned under the pointer, and undoing a single
    /// drag took forty presses. The drag now only draws where it would land,
    /// and the drop is one command and one undo step.
    Move {
        node: crdt::NodeId,
        /// Where the pointer is, in canvas space.
        at: (f32, f32),
    },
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
        /// The selection's composed rotation at the press, so the deltas can
        /// be read along the node's own axes.
        angle: f32,
    },
    /// A ruler guide being dragged: out of a ruler, along the page, or back
    /// to the ruler to delete. Like `Move`, it applies nothing until the
    /// drag ends: the canvas draws the line from here, and `prop:guides` is
    /// one write and one undo step (D-103).
    Guide {
        axis: doc::chrome::Axis,
        /// Which stored guide is being moved; `None` is fresh from a ruler.
        index: Option<usize>,
        /// Where it is now, page coordinates, unrounded until the write.
        at: f32,
        /// Whether releasing here deletes (the pointer is over the ruler).
        delete: bool,
    },
    /// Scaling the selection proportionally from a corner handle, with the
    /// Scale tool armed (0046). Like `Move` and `Rotate`, it applies
    /// nothing until the drag ends: `factor` is what the gesture has
    /// reached, and the release is one write and one undo step.
    Scale {
        /// The selection's box at the press, the measure every factor is
        /// taken against so events stay idempotent.
        rect: (f32, f32, f32, f32),
        grip: crate::document_scene::Grip,
        factor: f32,
    },
    /// Turning the selection about its centre, from the band just outside a
    /// corner handle. Like `Move`, it applies nothing until the drag ends:
    /// `to` is the preview the canvas draws, and the class is one write and
    /// one undo step.
    Rotate {
        node: crdt::NodeId,
        /// The pivot, which is the selection's drawn centre at the press.
        centre: [f32; 2],
        /// The node's own degrees at the press: what the gesture adds to.
        base: f32,
        /// The pointer's bearing about the centre at the press.
        from: f32,
        /// Whether Shift is snapping to 15-degree steps right now.
        snap: bool,
        /// The node's own degrees as dragged so far.
        to: f32,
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
        // Which parent, and **where among its children**: every frame is auto
        // layout (D-033), so a drop that always appended would make dragging
        // useless for putting a row above the row already there.
        let Some(page) = self.active_page() else {
            return;
        };
        let Some((parent, place)) =
            crate::document_scene::drop_target(&self.doc.editor, page, self.active(), x, y, node)
        else {
            return;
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
    ///
    /// **The document's own placement**, not a scan of the layer rows. Rows
    /// are rooted at the page being shown (D-100), so a scan could not see the
    /// page itself and every top-level frame looked parentless: duplicating
    /// one did nothing at all.
    pub(crate) fn parent_of(&self, node: crdt::NodeId) -> Option<crdt::NodeId> {
        self.doc
            .editor
            .document()
            .placement(node)
            .map(|(parent, _)| parent)
    }

    /// Whether `ancestor` is above `node` in the tree.
    pub(crate) fn is_ancestor(&self, ancestor: crdt::NodeId, mut node: crdt::NodeId) -> bool {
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

#[path = "zoom.rs"]
mod zoom;
