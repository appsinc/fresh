//! Vector path authoring and Motion keyframe timeline state and live actions.
//!
//! All document mutations route through `client::vector_motion` commands so
//! vector paths, stroke styles, Booleans, stroke outlines, and motion clips
//! participate in undo, CRDT sync, and MCP parity.

use crate::State;

/// Active tool inside Vector Mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum VectorTool {
    #[default]
    Select,
    Pen,
    NodeEdit,
}

impl VectorTool {
    /// Human-readable label shown in the Vector Mode panel header and switcher.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Pen => "Pen",
            Self::NodeEdit => "Node",
        }
    }
}

/// Live editor state for Vector Mode and Motion Mode.
pub(crate) struct VectorMotionState {
    pub vector_tool: VectorTool,
    pub active_anchor: Option<(usize, usize)>,
    pub pen_node: Option<crdt::NodeId>,
    pub motion_playing: bool,
    pub motion_time_ms: f32,
    pub motion_last_clock: Option<f64>,
    pub motion_track: motion::TrackProp,
    pub motion_easing: motion::Easing,
    pub motion_export_target: motion::MotionExportTarget,
}

impl Default for VectorMotionState {
    fn default() -> Self {
        Self {
            vector_tool: VectorTool::Select,
            active_anchor: None,
            pen_node: None,
            motion_playing: false,
            motion_time_ms: 0.0,
            motion_last_clock: None,
            motion_track: motion::TrackProp::Y,
            motion_easing: motion::Easing::snappy_spring(),
            motion_export_target: motion::MotionExportTarget::CssKeyframes,
        }
    }
}

impl State {
    /// Run a vector or motion command and mirror its ops to the local MCP mount.
    fn run_vm_command(&mut self, command: client::Command) -> bool {
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
            true
        } else {
            false
        }
    }

    /// Resolve a good container frame for inserting a new vector layer.
    fn vector_insert_parent(&self) -> crdt::NodeId {
        let fallback = self
            .active_page()
            .and_then(|page| self.doc.editor.children(page).first().copied())
            .or_else(|| self.active_page())
            .or_else(|| crate::document::page(&self.doc.editor))
            .unwrap_or(client::ROOT);

        let Some(selected) = self.doc.editor.selection().key() else {
            return fallback;
        };
        // Inserting beside an existing vector shape keeps sibling shapes in the
        // same frame so Boolean operations pair them naturally.
        if client::vector_motion::read_path(&self.doc.editor, selected).is_some() {
            return self.parent_of(selected).unwrap_or(fallback);
        }
        if self.can_hold_children(selected) {
            selected
        } else {
            self.parent_of(selected).unwrap_or(fallback)
        }
    }

    /// Canvas-space top-left origin `[x, y]` of a node from the current layout solve.
    pub(crate) fn node_canvas_origin(&self, node: crdt::NodeId) -> [f32; 2] {
        let inset = crate::document_scene::INSET;
        let Some(page) = self.active_page() else {
            return [inset, inset];
        };
        crate::document_scene::rects(&self.doc.editor, page, self.active())
            .into_iter()
            .find(|r| r.node == node)
            .map_or([inset, inset], |r| [r.x + inset, r.y + inset])
    }

    /// Switch the active Vector Mode tool (`Select`, `Pen`, `NodeEdit`).
    pub(crate) fn set_vector_tool(&mut self, tool: VectorTool) {
        self.vm.vector_tool = tool;
        if tool != VectorTool::Pen {
            self.vm.pen_node = None;
        }
        if tool == VectorTool::NodeEdit && self.vm.active_anchor.is_none() {
            let has_anchors = self
                .doc
                .editor
                .selection()
                .key()
                .and_then(|n| client::vector_motion::read_path(&self.doc.editor, n))
                .is_some_and(|p| p.subpaths.first().is_some_and(|sp| !sp.anchors.is_empty()));
            if has_anchors {
                self.vm.active_anchor = Some((0, 0));
            }
        }
        self.edits += 1;
    }

    /// Insert a built-in GPU-tessellated Bezier vector shape onto the active frame.
    pub(crate) fn insert_vector_shape(&mut self, shape: &str) -> Option<crdt::NodeId> {
        let key = shape.trim().to_ascii_lowercase();
        let (name, w, h, fill_class, stroked) = match key.as_str() {
            "rect" => ("Vector Rect", 140.0, 110.0, "bg-[#3B82F6]", false),
            "ellipse" => ("Vector Ellipse", 140.0, 140.0, "bg-[#06B6D4]", false),
            "polygon" => ("Vector Polygon", 140.0, 140.0, "bg-[#8B5CF6]", false),
            "star" => ("Vector Star", 148.0, 148.0, "bg-[#F59E0B]", false),
            "wave" => ("Vector Wave", 180.0, 84.0, "bg-[#10B981]", true),
            "heart" => ("Vector Heart", 148.0, 140.0, "bg-[#EC4899]", false),
            _ => return None,
        };
        let path = client::vector_motion::build_shape(&key, w, h, None)?;
        let parent = self.vector_insert_parent();
        let mut props = vec![
            (client::tree::NAME.to_owned(), name.to_owned()),
            (client::tree::TAG.to_owned(), "div".to_owned()),
            (
                client::layout::CLASS.to_owned(),
                format!("w-[{}px] h-[{}px] {fill_class}", w as i64, h as i64),
            ),
            (vector::PROP_KEY.to_owned(), path.encode()),
        ];
        if stroked {
            let style = vector::StrokeStyle {
                width: 4.0,
                ..vector::StrokeStyle::default()
            };
            props.push((vector::STROKE_PROP_KEY.to_owned(), style.encode()));
        }
        let applied = self
            .doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props,
            })
            .ok()?;
        let created = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })?;
        self.doc.editor.selection_mut().select(created);
        self.vm.active_anchor = Some((0, 0));
        self.vm.pen_node = None;
        self.agent.record(&applied.ops);
        self.edits += 1;
        Some(created)
    }

    /// Plot a new anchor point at canvas coordinates `(cx, cy)` using the Pen tool.
    pub(crate) fn pen_plot_point(&mut self, cx: f32, cy: f32) {
        if let Some(node) = self.vm.pen_node
            && self.doc.editor.is_live(node)
            && let Some(mut path) = client::vector_motion::read_path(&self.doc.editor, node)
        {
            let origin = self.node_canvas_origin(node);
            let local = [cx - origin[0], cy - origin[1]];
            if path.subpaths.is_empty() {
                path.subpaths.push(vector::Subpath::new(
                    vec![vector::Anchor::corner(local)],
                    false,
                ));
            } else if let Some(sp) = path.subpaths.last_mut() {
                sp.anchors.push(vector::Anchor::corner(local));
            }
            let sp_idx = path.subpaths.len().saturating_sub(1);
            let a_idx = path.subpaths[sp_idx].anchors.len().saturating_sub(1);
            if let Ok(cmd) = client::vector_motion::set_path(&self.doc.editor, node, &path) {
                self.run_vm_command(cmd);
                self.vm.active_anchor = Some((sp_idx, a_idx));
                self.doc.editor.selection_mut().select(node);
            }
            return;
        }

        // Start a brand-new open Pen path layer and place its first anchor at `(cx, cy)`.
        let parent = self.vector_insert_parent();
        let seed_path = vector::VectorPath {
            subpaths: vec![vector::Subpath::new(
                vec![vector::Anchor::corner([0.0, 0.0])],
                false,
            )],
            fill_rule: vector::FillRule::NonZero,
        };
        let style = vector::StrokeStyle {
            width: 3.0,
            ..vector::StrokeStyle::default()
        };
        let props = vec![
            (client::tree::NAME.to_owned(), "Pen Path".to_owned()),
            (client::tree::TAG.to_owned(), "div".to_owned()),
            (
                client::layout::CLASS.to_owned(),
                "w-[160px] h-[160px] bg-[#3B82F6]".to_owned(),
            ),
            (vector::PROP_KEY.to_owned(), seed_path.encode()),
            (vector::STROKE_PROP_KEY.to_owned(), style.encode()),
        ];
        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            self.agent.record(&applied.ops);
            if let Some(created) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                let origin = self.node_canvas_origin(created);
                let local = [cx - origin[0], cy - origin[1]];
                let positioned = vector::VectorPath {
                    subpaths: vec![vector::Subpath::new(
                        vec![vector::Anchor::corner(local)],
                        false,
                    )],
                    fill_rule: vector::FillRule::NonZero,
                };
                if let Ok(cmd) =
                    client::vector_motion::set_path(&self.doc.editor, created, &positioned)
                {
                    self.run_vm_command(cmd);
                }
                self.doc.editor.selection_mut().select(created);
                self.vm.pen_node = Some(created);
                self.vm.active_anchor = Some((0, 0));
                self.edits += 1;
            }
        }
    }

    /// Close the active Pen path (or currently selected open vector path).
    pub(crate) fn pen_close_path(&mut self) {
        let Some(node) = self
            .vm
            .pen_node
            .or_else(|| self.doc.editor.selection().key())
        else {
            return;
        };
        let Some(mut path) = client::vector_motion::read_path(&self.doc.editor, node) else {
            return;
        };
        if let Some(sp) = path.subpaths.last_mut()
            && sp.anchors.len() >= 2
        {
            sp.closed = true;
            if let Ok(cmd) = client::vector_motion::set_path(&self.doc.editor, node, &path) {
                self.run_vm_command(cmd);
            }
        }
        self.vm.pen_node = None;
        self.vm.vector_tool = VectorTool::NodeEdit;
        self.edits += 1;
    }

    /// Flatten `(subpath_idx, anchor_idx)` pairs for the selected node's vector path.
    fn flat_anchors(&self, path: &vector::VectorPath) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (si, sp) in path.subpaths.iter().enumerate() {
            for ai in 0..sp.anchors.len() {
                out.push((si, ai));
            }
        }
        out
    }

    /// Resolve a valid `(subpath_idx, anchor_idx)` for `path`, falling back to `(0, 0)`.
    pub(crate) fn resolved_active_anchor(
        &self,
        path: &vector::VectorPath,
    ) -> Option<(usize, usize)> {
        let flat = self.flat_anchors(path);
        if flat.is_empty() {
            return None;
        }
        if let Some(cur) = self.vm.active_anchor
            && flat.contains(&cur)
        {
            return Some(cur);
        }
        flat.first().copied()
    }

    /// Step the active Bezier anchor forward or backward around the selected path.
    pub(crate) fn cycle_active_anchor(&mut self, delta: isize) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(path) = client::vector_motion::read_path(&self.doc.editor, node) else {
            return;
        };
        let flat = self.flat_anchors(&path);
        if flat.is_empty() {
            self.vm.active_anchor = None;
            return;
        }
        let cur_idx = self
            .vm
            .active_anchor
            .and_then(|c| flat.iter().position(|&pair| pair == c))
            .unwrap_or(0);
        let len = flat.len() as isize;
        let next = (cur_idx as isize + delta).rem_euclid(len) as usize;
        self.vm.active_anchor = Some(flat[next]);
        self.edits += 1;
    }

    /// Move the active Bezier anchor by `(dx, dy)` in local path coordinates.
    pub(crate) fn nudge_active_anchor(&mut self, dx: f32, dy: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut path) = client::vector_motion::read_path(&self.doc.editor, node) else {
            return;
        };
        let Some((sp, idx)) = self.resolved_active_anchor(&path) else {
            return;
        };
        let pos = path.subpaths[sp].anchors[idx].pos;
        if path.move_anchor(sp, idx, [pos[0] + dx, pos[1] + dy])
            && let Ok(cmd) = client::vector_motion::set_path(&self.doc.editor, node, &path)
        {
            self.vm.active_anchor = Some((sp, idx));
            self.run_vm_command(cmd);
        }
    }

    /// Toggle the active anchor between sharp `Corner` and smooth `Mirrored` handles.
    pub(crate) fn toggle_active_anchor_smooth(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut path) = client::vector_motion::read_path(&self.doc.editor, node) else {
            return;
        };
        let Some((sp, idx)) = self.resolved_active_anchor(&path) else {
            return;
        };
        if path.toggle_smooth(sp, idx)
            && let Ok(cmd) = client::vector_motion::set_path(&self.doc.editor, node, &path)
        {
            self.vm.active_anchor = Some((sp, idx));
            self.run_vm_command(cmd);
        }
    }

    /// Apply a constructive 2D Boolean op (`Union`, `Subtract`, `Intersect`, `Exclude`).
    ///
    /// Uses two selected vector nodes when present, or pairs the selected
    /// vector node with the next sibling vector node in the same parent.
    pub(crate) fn apply_vector_boolean(&mut self, op: vector::BoolOp) {
        let selected_vectors: Vec<crdt::NodeId> = self
            .doc
            .editor
            .selection()
            .nodes()
            .iter()
            .copied()
            .filter(|&n| client::vector_motion::read_path(&self.doc.editor, n).is_some())
            .collect();

        let pair = if selected_vectors.len() >= 2 {
            Some((selected_vectors[0], selected_vectors[1]))
        } else if let Some(&a) = selected_vectors.first() {
            let sibling = self.parent_of(a).and_then(|parent| {
                let kids: Vec<crdt::NodeId> = self
                    .doc
                    .editor
                    .children(parent)
                    .into_iter()
                    .filter(|&n| client::vector_motion::read_path(&self.doc.editor, n).is_some())
                    .collect();
                let pos = kids.iter().position(|&n| n == a)?;
                if kids.len() < 2 {
                    return None;
                }
                Some(kids[(pos + 1) % kids.len()])
            });
            sibling.map(|b| (a, b))
        } else {
            None
        };

        let Some((a, b)) = pair else {
            self.toast(
                crate::toast::Tone::Caution,
                "Need two vector shapes",
                "Select two vector shapes or place two sibling shapes in the same frame.",
            );
            return;
        };

        match client::vector_motion::apply_boolean(&mut self.doc.editor, a, b, op, false) {
            Ok(applied) => {
                self.agent.record(&applied.ops);
                self.doc.editor.selection_mut().select(applied.node);
                self.vm.active_anchor = Some((0, 0));
                self.edits += 1;
            }
            Err(err) => {
                self.toast(crate::toast::Tone::Reject, "Boolean failed", err);
            }
        }
    }

    /// Convert the selected vector node's stroke into a closed fillable outline path.
    pub(crate) fn outline_selected_stroke(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        match client::vector_motion::outline_stroke(&self.doc.editor, node) {
            Ok(cmd) => {
                self.run_vm_command(cmd);
                self.vm.active_anchor = Some((0, 0));
            }
            Err(err) => {
                self.toast(crate::toast::Tone::Caution, "Cannot outline stroke", err);
            }
        }
    }

    /// Nudge the selected vector node's stroke width.
    pub(crate) fn nudge_vector_stroke_width(&mut self, delta: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut style = client::vector_motion::read_stroke_style(&self.doc.editor, node);
        style.width = (style.width + delta).clamp(0.0, 64.0);
        if let Ok(cmd) = client::vector_motion::set_stroke_style(&self.doc.editor, node, &style) {
            self.run_vm_command(cmd);
        }
    }

    /// Cycle stroke cap (`Butt -> Round -> Square -> Butt`).
    pub(crate) fn cycle_vector_cap(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut style = client::vector_motion::read_stroke_style(&self.doc.editor, node);
        style.cap = match style.cap {
            vector::LineCap::Butt => vector::LineCap::Round,
            vector::LineCap::Round => vector::LineCap::Square,
            vector::LineCap::Square => vector::LineCap::Butt,
        };
        if let Ok(cmd) = client::vector_motion::set_stroke_style(&self.doc.editor, node, &style) {
            self.run_vm_command(cmd);
        }
    }

    /// Cycle stroke join (`Miter -> Round -> Bevel -> Miter`).
    pub(crate) fn cycle_vector_join(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut style = client::vector_motion::read_stroke_style(&self.doc.editor, node);
        style.join = match style.join {
            vector::LineJoin::Miter => vector::LineJoin::Round,
            vector::LineJoin::Round => vector::LineJoin::Bevel,
            vector::LineJoin::Bevel => vector::LineJoin::Miter,
        };
        if let Ok(cmd) = client::vector_motion::set_stroke_style(&self.doc.editor, node, &style) {
            self.run_vm_command(cmd);
        }
    }

    /// Cycle stroke endpoint arrowhead (`None -> Triangle -> Open -> Circle -> Diamond -> None`).
    pub(crate) fn cycle_vector_arrow(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut style = client::vector_motion::read_stroke_style(&self.doc.editor, node);
        style.end_arrow = match style.end_arrow {
            vector::Arrowhead::None => vector::Arrowhead::Triangle,
            vector::Arrowhead::Triangle => vector::Arrowhead::Open,
            vector::Arrowhead::Open => vector::Arrowhead::Circle,
            vector::Arrowhead::Circle => vector::Arrowhead::Diamond,
            vector::Arrowhead::Diamond => vector::Arrowhead::None,
        };
        if let Ok(cmd) = client::vector_motion::set_stroke_style(&self.doc.editor, node, &style) {
            self.run_vm_command(cmd);
        }
    }

    /// Toggle dashed stroke pattern on the selected vector node.
    pub(crate) fn toggle_vector_dash(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut style = client::vector_motion::read_stroke_style(&self.doc.editor, node);
        if style.dash.is_empty() {
            style.dash = vec![8.0, 5.0];
        } else {
            style.dash.clear();
        }
        if let Ok(cmd) = client::vector_motion::set_stroke_style(&self.doc.editor, node, &style) {
            self.run_vm_command(cmd);
        }
    }

    /// Duration in milliseconds of the selected node's motion clip, falling back
    /// to the longest clip on the active page or `1200`.
    #[must_use]
    pub(crate) fn active_motion_duration_ms(&self) -> u32 {
        if let Some(node) = self.doc.editor.selection().key()
            && let Some(clip) = client::vector_motion::read_motion(&self.doc.editor, node)
        {
            return clip.duration_ms.max(motion::MIN_DURATION_MS);
        }
        let mut best = 0u32;
        if let Some(page) = self.active_page() {
            let mut stack = vec![page];
            while let Some(node) = stack.pop() {
                if let Some(clip) = client::vector_motion::read_motion(&self.doc.editor, node) {
                    best = best.max(clip.duration_ms);
                }
                stack.extend(self.doc.editor.children(node));
            }
        }
        if best > 0 { best } else { 1200 }
    }

    /// Apply a built-in motion preset to the selected node.
    pub(crate) fn apply_motion_preset(&mut self, preset_id: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        if let Ok(cmd) =
            client::vector_motion::apply_motion_preset(&self.doc.editor, node, preset_id)
        {
            self.vm.motion_time_ms = 0.0;
            self.vm.motion_last_clock = None;
            self.run_vm_command(cmd);
        }
    }

    /// Toggle motion timeline playback.
    pub(crate) fn toggle_motion_playing(&mut self) {
        self.vm.motion_playing = !self.vm.motion_playing;
        self.vm.motion_last_clock = None;
        self.edits += 1;
    }

    /// Scrub the motion playhead to `ms`, clamped to the active clip duration.
    pub(crate) fn scrub_motion_ms(&mut self, ms: f32) {
        let max_ms = self.active_motion_duration_ms() as f32;
        let clamped = if ms.is_finite() {
            ms.clamp(0.0, max_ms)
        } else {
            0.0
        };
        self.vm.motion_time_ms = clamped;
        self.vm.motion_last_clock = None;
        self.edits += 1;
    }

    /// Step the motion playhead by `delta_ms`.
    pub(crate) fn step_motion_ms(&mut self, delta_ms: f32) {
        self.scrub_motion_ms(self.vm.motion_time_ms + delta_ms);
    }

    /// Add or update a keyframe on `self.vm.motion_track` at the current playhead.
    pub(crate) fn add_motion_keyframe_at_playhead(&mut self, value_override: Option<f32>) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut clip =
            client::vector_motion::read_motion(&self.doc.editor, node).unwrap_or_default();
        let t_ms = self.vm.motion_time_ms.round().max(0.0) as u32;
        let prop = self.vm.motion_track;
        let value = value_override.unwrap_or_else(|| {
            if let Some(track) = clip.tracks.iter().find(|t| t.prop == prop)
                && let Some(sampled) = motion::sample_track(track, t_ms as f32)
            {
                return sampled;
            }
            if t_ms == 0 {
                prop.default_value()
            } else {
                match prop {
                    motion::TrackProp::X => 24.0,
                    motion::TrackProp::Y => -20.0,
                    motion::TrackProp::Scale => 1.08,
                    motion::TrackProp::Rotation => 8.0,
                    motion::TrackProp::Opacity => 0.5,
                    motion::TrackProp::Radius => 16.0,
                    motion::TrackProp::Blur => 4.0,
                    _ => prop.default_value(),
                }
            }
        });
        clip.upsert_keyframe(
            prop,
            motion::Keyframe::new(t_ms, value, self.vm.motion_easing),
        );
        if let Ok(cmd) = client::vector_motion::set_motion(&self.doc.editor, node, &clip) {
            self.run_vm_command(cmd);
        }
    }

    /// Remove the keyframe on `self.vm.motion_track` at (or within 25ms of) the playhead.
    pub(crate) fn remove_motion_keyframe_at_playhead(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut clip) = client::vector_motion::read_motion(&self.doc.editor, node) else {
            return;
        };
        let t_ms = self.vm.motion_time_ms.round().max(0.0) as u32;
        let prop = self.vm.motion_track;
        let mut removed = clip.remove_keyframe(prop, t_ms);
        if !removed
            && let Some(track) = clip.tracks.iter().find(|t| t.prop == prop)
            && let Some(near) = track
                .keyframes
                .iter()
                .map(|k| k.time_ms)
                .min_by_key(|&k| k.abs_diff(t_ms))
                .filter(|&k| k.abs_diff(t_ms) <= 25)
        {
            removed = clip.remove_keyframe(prop, near);
        }
        if removed && let Ok(cmd) = client::vector_motion::set_motion(&self.doc.editor, node, &clip)
        {
            self.run_vm_command(cmd);
        }
    }

    /// Select the active Motion track property.
    pub(crate) fn set_motion_track(&mut self, prop: motion::TrackProp) {
        self.vm.motion_track = prop;
        self.edits += 1;
    }

    /// Select the active easing curve and update any keyframe sitting at the playhead.
    pub(crate) fn set_motion_easing(&mut self, easing: motion::Easing) {
        self.vm.motion_easing = easing;
        if let Some(node) = self.doc.editor.selection().key()
            && let Some(mut clip) = client::vector_motion::read_motion(&self.doc.editor, node)
        {
            let t_ms = self.vm.motion_time_ms.round().max(0.0) as u32;
            let prop = self.vm.motion_track;
            if let Some(track) = clip.tracks.iter_mut().find(|t| t.prop == prop)
                && let Some(kf) = track
                    .keyframes
                    .iter_mut()
                    .find(|k| k.time_ms.abs_diff(t_ms) <= 25)
            {
                kf.easing = easing;
                if let Ok(cmd) = client::vector_motion::set_motion(&self.doc.editor, node, &clip) {
                    self.run_vm_command(cmd);
                    return;
                }
            }
        }
        self.edits += 1;
    }

    /// Toggle looping on the selected node's motion clip.
    pub(crate) fn toggle_motion_loop(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut clip) = client::vector_motion::read_motion(&self.doc.editor, node) else {
            return;
        };
        clip.looping = !clip.looping;
        if let Ok(cmd) = client::vector_motion::set_motion(&self.doc.editor, node, &clip) {
            self.run_vm_command(cmd);
        }
    }

    /// Switch the animation code export target (`CSS`, `Framer`, `SwiftUI`).
    pub(crate) fn set_motion_export_target(&mut self, target: motion::MotionExportTarget) {
        self.vm.motion_export_target = target;
        self.edits += 1;
    }

    /// Export animation code for the selected node and record a copy confirmation.
    pub(crate) fn copy_motion_code(&mut self) -> Option<String> {
        let node = self.doc.editor.selection().key()?;
        let code = client::vector_motion::export_motion(
            &self.doc.editor,
            node,
            self.vm.motion_export_target,
        )?;
        let label = match self.vm.motion_export_target {
            motion::MotionExportTarget::CssKeyframes => "CSS Keyframes",
            motion::MotionExportTarget::FramerMotion => "Framer Motion",
            motion::MotionExportTarget::SwiftUI => "SwiftUI",
        };
        self.copied = Some(("motion-code".to_owned(), self.clock));
        self.toast(
            crate::toast::Tone::Accent,
            format!("Copied {label}"),
            format!("{} lines ready", code.lines().count()),
        );
        Some(code)
    }

    /// Copy exported animation code onto the OS clipboard via `Tx::copy`.
    pub(crate) fn copy_motion_code_tx(&mut self, tx: &mut rune::Tx) {
        if let Some(code) = self.copy_motion_code() {
            tx.copy(code);
        }
    }

    /// Clear any motion clip attached to the selected node.
    pub(crate) fn clear_node_motion(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        if let Ok(cmd) = client::vector_motion::clear_motion(&self.doc.editor, node) {
            self.vm.motion_playing = false;
            self.vm.motion_last_clock = None;
            self.run_vm_command(cmd);
        }
    }

    /// Advance the Motion playhead using the wall clock `now` (in seconds).
    /// Returns `true` while playback stays active so the frame loop keeps ticking.
    pub(crate) fn advance_motion_clock(&mut self, now: f64) -> bool {
        if !self.vm.motion_playing {
            self.vm.motion_last_clock = None;
            return false;
        }
        let dt_ms = match self.vm.motion_last_clock {
            Some(prev) if now > prev => ((now - prev) * 1000.0).min(100.0) as f32,
            _ => 0.0,
        };
        self.vm.motion_last_clock = Some(now);
        if dt_ms <= 0.0 {
            return true;
        }
        let dur = self.active_motion_duration_ms() as f32;
        let looping = self
            .doc
            .editor
            .selection()
            .key()
            .and_then(|n| client::vector_motion::read_motion(&self.doc.editor, n))
            .is_none_or(|c| c.looping);
        let next = self.vm.motion_time_ms + dt_ms;
        if looping {
            self.vm.motion_time_ms = next.rem_euclid(dur.max(1.0));
            true
        } else if next >= dur {
            self.vm.motion_time_ms = dur;
            self.vm.motion_playing = false;
            self.vm.motion_last_clock = None;
            true
        } else {
            self.vm.motion_time_ms = next;
            true
        }
    }
}
