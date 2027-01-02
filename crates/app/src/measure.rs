//! Pure Alt-measure geometry helper (Phase H).
//!
//! Computes horizontal and vertical distance segments and pixel labels between
//! a selected layer rect and a hovered sibling rect, matching Figma's Option
//! hover measurements: gaps for disjoint rects, zero-gap segments for touching
//! edges, four inset distances for nested rects, and edge-to-edge deltas for
//! partial overlaps.

/// Rectangle in canvas coordinates: `[x, y, width, height]`.
pub(crate) type Rect = [f32; 4];

/// Orientation of a measurement segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    Horizontal,
    Vertical,
}

/// Spatial relationship between the selected and hovered rects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relation {
    Disjoint,
    Touching,
    Overlapping,
    Nested,
}

/// One redline measurement segment and its formatted pixel label.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Segment {
    pub axis: Axis,
    pub start: [f32; 2],
    pub end: [f32; 2],
    pub distance: f32,
    pub label: String,
}

/// Complete Alt-measure result between two rects.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Measurement {
    pub relation: Relation,
    pub segments: Vec<Segment>,
}

const EPS: f32 = 1e-3;

/// Format a pixel distance cleanly (`24`, `12.5`, `0`).
#[must_use]
pub(crate) fn format_px(value: f32) -> String {
    let v = value.abs();
    let rounded = (v * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-3 {
        format!("{}", rounded.round() as i64)
    } else {
        format!("{rounded:.1}")
    }
}

fn contains(outer: Rect, inner: Rect) -> bool {
    let [ox, oy, ow, oh] = outer;
    let [ix, iy, iw, ih] = inner;
    ix >= ox - EPS && iy >= oy - EPS && ix + iw <= ox + ow + EPS && iy + ih <= oy + oh + EPS
}

fn make_h(x1: f32, x2: f32, y: f32) -> Segment {
    let (a, b) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    let distance = (b - a).abs();
    Segment {
        axis: Axis::Horizontal,
        start: [a, y],
        end: [b, y],
        distance,
        label: format_px(distance),
    }
}

fn make_v(y1: f32, y2: f32, x: f32) -> Segment {
    let (a, b) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
    let distance = (b - a).abs();
    Segment {
        axis: Axis::Vertical,
        start: [x, a],
        end: [x, b],
        distance,
        label: format_px(distance),
    }
}

/// Compute measurement segments from `selected` to `hovered`.
#[must_use]
pub(crate) fn compute(selected: Rect, hovered: Rect) -> Measurement {
    if contains(hovered, selected) {
        return nested_segments(selected, hovered);
    }
    if contains(selected, hovered) {
        return nested_segments(hovered, selected);
    }

    let [sx, sy, sw, sh] = selected;
    let [hx, hy, hw, hh] = hovered;
    let sr = sx + sw;
    let sb = sy + sh;
    let hr = hx + hw;
    let hb = hy + hh;

    let h_gap = if sr <= hx + EPS {
        Some((sr, hx))
    } else if hr <= sx + EPS {
        Some((hr, sx))
    } else {
        None
    };

    let v_gap = if sb <= hy + EPS {
        Some((sb, hy))
    } else if hb <= sy + EPS {
        Some((hb, sy))
    } else {
        None
    };

    if h_gap.is_some() || v_gap.is_some() {
        let mut segments = Vec::new();
        let mut touching = false;

        if let Some((a, b)) = h_gap {
            let y_ov_top = sy.max(hy);
            let y_ov_bot = sb.min(hb);
            let y = if y_ov_bot >= y_ov_top {
                (y_ov_top + y_ov_bot) * 0.5
            } else {
                sy + sh * 0.5
            };
            let seg = make_h(a, b, y);
            if seg.distance <= EPS {
                touching = true;
            }
            segments.push(seg);
        }

        if let Some((a, b)) = v_gap {
            let x_ov_left = sx.max(hx);
            let x_ov_right = sr.min(hr);
            let x = if x_ov_right >= x_ov_left {
                (x_ov_left + x_ov_right) * 0.5
            } else {
                sx + sw * 0.5
            };
            let seg = make_v(a, b, x);
            if seg.distance <= EPS {
                touching = true;
            }
            segments.push(seg);
        }

        let relation = if touching && segments.iter().all(|s| s.distance <= EPS) {
            Relation::Touching
        } else {
            Relation::Disjoint
        };
        return Measurement { relation, segments };
    }

    // Partial overlap: report distance between each corresponding edge pair.
    let mid_y = (sy.max(hy) + sb.min(hb)) * 0.5;
    let mid_x = (sx.max(hx) + sr.min(hr)) * 0.5;
    let segments = vec![
        make_h(sx, hx, mid_y),
        make_h(sr, hr, mid_y),
        make_v(sy, hy, mid_x),
        make_v(sb, hb, mid_x),
    ];
    Measurement {
        relation: Relation::Overlapping,
        segments,
    }
}

fn nested_segments(inner: Rect, outer: Rect) -> Measurement {
    let [ix, iy, iw, ih] = inner;
    let [ox, oy, ow, oh] = outer;
    let ir = ix + iw;
    let ib = iy + ih;
    let or = ox + ow;
    let ob = oy + oh;

    let mid_y = iy + ih * 0.5;
    let mid_x = ix + iw * 0.5;
    Measurement {
        relation: Relation::Nested,
        segments: vec![
            make_h(ox, ix, mid_y), // left inset
            make_h(ir, or, mid_y), // right inset
            make_v(oy, iy, mid_x), // top inset
            make_v(ib, ob, mid_x), // bottom inset
        ],
    }
}

impl crate::State {
    /// Update `hovered_node` from the current canvas pointer position.
    pub(crate) fn update_hover(&mut self) -> bool {
        let next =
            if self.live && self.place == crate::Place::Editor && self.proto_session.is_none() {
                self.pointer.and_then(|(x, y)| {
                    let page = self.active_page()?;
                    let (cx, cy) = self.to_canvas(x, y);
                    crate::document_scene::hit(&self.doc.editor, page, self.active(), cx, cy)
                })
            } else {
                None
            };
        if self.hovered_node != next {
            self.hovered_node = next;
            true
        } else {
            false
        }
    }

    /// Update `alt_held` modifier state; returns true if it changed.
    pub(crate) fn set_alt_held(&mut self, held: bool) -> bool {
        if self.alt_held != held {
            self.alt_held = held;
            true
        } else {
            false
        }
    }

    /// Option-drag duplicate: clone `node` and switch the active drag to the copy.
    pub(crate) fn alt_duplicate_move(&mut self, node: crdt::NodeId, at: (f32, f32)) {
        if !self.doc.editor.selection().contains(node) {
            self.doc.editor.selection_mut().select(node);
        }
        self.duplicate_selection();
        if let Some(copy) = self.doc.editor.selection().key()
            && copy != node
        {
            self.drag = Some(crate::edit::Drag::Move { node: copy, at });
        }
    }

    /// Nudge every selected absolute node by `(dx, dy)` pixels via undoable
    /// `client::Command::Set` writes. Returns false when no selected node is
    /// absolutely positioned.
    pub(crate) fn nudge_selection(&mut self, dx: f32, dy: f32) -> bool {
        let nodes: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        let mut moved = false;
        for node in nodes {
            moved |= self.drag_absolute_by(node, dx, dy);
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_px_handles_integers_and_tenths() {
        assert_eq!(format_px(0.0), "0");
        assert_eq!(format_px(-0.0), "0");
        assert_eq!(format_px(24.0), "24");
        assert_eq!(format_px(12.04), "12");
        assert_eq!(format_px(12.5), "12.5");
        assert_eq!(format_px(3.26), "3.3");
    }

    #[test]
    fn side_by_side_rects_measure_horizontal_gap() {
        let a = [0.0, 10.0, 100.0, 40.0];
        let b = [124.0, 10.0, 80.0, 40.0];
        let m = compute(a, b);
        assert_eq!(m.relation, Relation::Disjoint);
        assert_eq!(m.segments.len(), 1);
        let s = &m.segments[0];
        assert_eq!(s.axis, Axis::Horizontal);
        assert_eq!(s.start, [100.0, 30.0]);
        assert_eq!(s.end, [124.0, 30.0]);
        assert_eq!(s.label, "24");
    }

    #[test]
    fn stacked_rects_measure_vertical_gap() {
        let a = [20.0, 0.0, 120.0, 50.0];
        let b = [40.0, 66.0, 80.0, 40.0];
        let m = compute(a, b);
        assert_eq!(m.relation, Relation::Disjoint);
        assert_eq!(m.segments.len(), 1);
        let s = &m.segments[0];
        assert_eq!(s.axis, Axis::Vertical);
        assert_eq!(s.start, [80.0, 50.0]);
        assert_eq!(s.end, [80.0, 66.0]);
        assert_eq!(s.label, "16");
    }

    #[test]
    fn diagonal_disjoint_rects_measure_both_axes() {
        let a = [0.0, 0.0, 100.0, 40.0];
        let b = [120.0, 70.0, 60.0, 40.0];
        let m = compute(a, b);
        assert_eq!(m.relation, Relation::Disjoint);
        assert_eq!(m.segments.len(), 2);
        assert_eq!(m.segments[0].axis, Axis::Horizontal);
        assert_eq!(m.segments[0].label, "20");
        assert_eq!(m.segments[1].axis, Axis::Vertical);
        assert_eq!(m.segments[1].label, "30");
    }

    #[test]
    fn touching_edges_report_zero_gap() {
        let a = [0.0, 0.0, 100.0, 50.0];
        let right = [100.0, 0.0, 50.0, 50.0];
        let m = compute(a, right);
        assert_eq!(m.relation, Relation::Touching);
        assert_eq!(m.segments.len(), 1);
        assert_eq!(m.segments[0].label, "0");

        let below = [0.0, 50.0, 100.0, 50.0];
        let m2 = compute(a, below);
        assert_eq!(m2.relation, Relation::Touching);
        assert_eq!(m2.segments.len(), 1);
        assert_eq!(m2.segments[0].axis, Axis::Vertical);
        assert_eq!(m2.segments[0].label, "0");
    }

    #[test]
    fn nested_rects_measure_all_four_insets_symmetrically() {
        let outer = [0.0, 0.0, 200.0, 120.0];
        let inner = [40.0, 30.0, 120.0, 60.0];
        let m1 = compute(inner, outer);
        let m2 = compute(outer, inner);
        assert_eq!(m1, m2);
        assert_eq!(m1.relation, Relation::Nested);
        assert_eq!(m1.segments.len(), 4);
        let labels: Vec<&str> = m1.segments.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, vec!["40", "40", "30", "30"]);
    }

    #[test]
    fn partially_overlapping_rects_report_edge_distances() {
        let a = [0.0, 0.0, 100.0, 80.0];
        let b = [60.0, 20.0, 100.0, 80.0];
        let m = compute(a, b);
        assert_eq!(m.relation, Relation::Overlapping);
        assert_eq!(m.segments.len(), 4);
        let labels: Vec<&str> = m.segments.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, vec!["60", "60", "20", "20"]);
    }
}
