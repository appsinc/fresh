//! Pure prototype connection noodle geometry for `chrome_scene.rs`.
//!
//! Computes cubic Bezier curves, arrowhead triangles, and stroke styles
//! between source layer rects and target frame rects when the Prototype
//! inspector tab is open.

use doc::proto::{Action, Interaction};

/// A 2D point in canvas coordinates (`[x, y]`).
pub(crate) type Point = [f32; 2];
/// A rectangle in canvas coordinates (`[x, y, w, h]`).
pub(crate) type Rect = [f32; 4];

/// Visual category of a prototype noodle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoodleKind {
    Navigate,
    Overlay,
}

/// One directed connection request between a source node and target frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Edge {
    pub source_id: u64,
    pub source_rect: Rect,
    pub target_id: u64,
    pub target_rect: Rect,
    pub kind: NoodleKind,
    pub selected: bool,
}

/// Triangle tip and wing points at the destination end of a noodle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arrowhead {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

/// Computed cubic Bezier noodle ready for canvas rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Noodle {
    pub source_id: u64,
    pub target_id: u64,
    pub kind: NoodleKind,
    pub selected: bool,
    pub start: Point,
    pub ctrl1: Point,
    pub ctrl2: Point,
    pub end: Point,
    pub arrowhead: Arrowhead,
    pub dashed: bool,
    pub stroke: [f32; 4],
    pub wrap_around: bool,
}

/// Selection blue for navigate noodles.
const NAVIGATE_INK: [f32; 4] = [0.051, 0.600, 1.000, 0.85];
/// Brighter selection blue when the noodle's source or edge is selected.
const NAVIGATE_SELECTED_INK: [f32; 4] = [0.051, 0.600, 1.000, 1.0];
/// Distinct indigo/purple tint for overlay noodles.
const OVERLAY_INK: [f32; 4] = [0.659, 0.333, 0.969, 0.82];
/// Brighter tint when an overlay noodle is selected.
const OVERLAY_SELECTED_INK: [f32; 4] = [0.659, 0.333, 0.969, 1.0];

const MIN_HANDLE: f32 = 48.0;
const MAX_HANDLE: f32 = 180.0;
const WRAP_GAP: f32 = 72.0;
const ARROW_LEN: f32 = 8.0;
const ARROW_HALF_W: f32 = 4.5;

/// Stroke pattern and RGBA colour for a noodle kind and selection state.
#[must_use]
pub(crate) const fn style_for(kind: NoodleKind, selected: bool) -> (bool, [f32; 4]) {
    match (kind, selected) {
        (NoodleKind::Navigate, false) => (false, NAVIGATE_INK),
        (NoodleKind::Navigate, true) => (false, NAVIGATE_SELECTED_INK),
        (NoodleKind::Overlay, false) => (true, OVERLAY_INK),
        (NoodleKind::Overlay, true) => (true, OVERLAY_SELECTED_INK),
    }
}

/// Build an [`Edge`] from a node's [`Interaction`] if it targets an existing frame.
#[must_use]
pub(crate) fn edge_from_interaction(
    source_id: u64,
    source_rect: Rect,
    interaction: &Interaction,
    target_rect_of: impl Fn(u64) -> Option<Rect>,
    selected: bool,
) -> Option<Edge> {
    let (target_id, kind) = match interaction.action {
        Action::Navigate(id) => (id, NoodleKind::Navigate),
        Action::Overlay(id) => (id, NoodleKind::Overlay),
        Action::Close | Action::Back | Action::Url(_) => return None,
    };
    let target_rect = target_rect_of(target_id)?;
    Some(Edge {
        source_id,
        source_rect,
        target_id,
        target_rect,
        kind,
        selected,
    })
}

/// Compute Bezier noodle geometry for every edge in `edges`.
#[must_use]
pub(crate) fn compute(edges: &[Edge]) -> Vec<Noodle> {
    edges.iter().map(compute_one).collect()
}

fn compute_one(edge: &Edge) -> Noodle {
    let [sx, sy, sw, sh] = edge.source_rect;
    let [tx, ty, tw, th] = edge.target_rect;

    let start = [sx + sw, sy + sh * 0.5];
    let (end, ctrl1, ctrl2, wrap_around) = if edge.source_id == edge.target_id {
        let end = [sx + sw, sy + sh * 0.5 + 18.0];
        let reach = 64.0;
        let ctrl1 = [start[0] + reach, start[1] - 32.0];
        let ctrl2 = [end[0] + reach, end[1] + 32.0];
        (end, ctrl1, ctrl2, true)
    } else if tx >= sx + sw - 1.0 {
        let end = [tx, ty + th * 0.5];
        let dx = (end[0] - start[0]).abs();
        let handle = (dx * 0.5).clamp(MIN_HANDLE, MAX_HANDLE);
        let ctrl1 = [start[0] + handle, start[1]];
        let ctrl2 = [end[0] - handle, end[1]];
        (end, ctrl1, ctrl2, false)
    } else {
        // Backward or overlapping target: route out to the right of the source
        // and swing around above (or below) so the noodle stays readable.
        let end = [tx, ty + th * 0.5];
        let top_min = sy.min(ty);
        let bot_max = (sy + sh).max(ty + th);
        let lane_y = if sy + sh * 0.5 <= ty + th * 0.5 {
            top_min - WRAP_GAP
        } else {
            bot_max + WRAP_GAP
        };
        let reach_r = (sx + sw).max(tx + tw) + 40.0;
        let handle = ((start[0] - end[0]).abs() * 0.35).clamp(MIN_HANDLE, MAX_HANDLE);
        let ctrl1 = [reach_r.max(start[0] + handle), lane_y];
        let ctrl2 = [end[0] - handle, lane_y];
        (end, ctrl1, ctrl2, true)
    };

    let (dashed, stroke) = style_for(edge.kind, edge.selected);
    let arrowhead = arrowhead_at(ctrl2, end);

    Noodle {
        source_id: edge.source_id,
        target_id: edge.target_id,
        kind: edge.kind,
        selected: edge.selected,
        start,
        ctrl1,
        ctrl2,
        end,
        arrowhead,
        dashed,
        stroke,
        wrap_around,
    }
}

fn arrowhead_at(from: Point, tip: Point) -> Arrowhead {
    let dx = tip[0] - from[0];
    let dy = tip[1] - from[1];
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if len > 1e-4 {
        (dx / len, dy / len)
    } else {
        (1.0, 0.0)
    };
    let px = -uy;
    let py = ux;
    let base_x = tip[0] - ux * ARROW_LEN;
    let base_y = tip[1] - uy * ARROW_LEN;
    Arrowhead {
        tip,
        left: [base_x + px * ARROW_HALF_W, base_y + py * ARROW_HALF_W],
        right: [base_x - px * ARROW_HALF_W, base_y - py * ARROW_HALF_W],
    }
}

/// Evaluate a cubic Bezier curve at parameter `t` in `0.0..=1.0`.
#[must_use]
pub(crate) fn cubic_point(start: Point, ctrl1: Point, ctrl2: Point, end: Point, t: f32) -> Point {
    let t = t.clamp(0.0, 1.0);
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;
    let w0 = mt2 * mt;
    let w1 = 3.0 * mt2 * t;
    let w2 = 3.0 * mt * t2;
    let w3 = t2 * t;
    [
        w0 * start[0] + w1 * ctrl1[0] + w2 * ctrl2[0] + w3 * end[0],
        w0 * start[1] + w1 * ctrl1[1] + w2 * ctrl2[1] + w3 * end[1],
    ]
}

/// Sample `steps + 1` evenly spaced points along a noodle curve.
#[must_use]
pub(crate) fn sample(noodle: &Noodle, steps: usize) -> Vec<Point> {
    let count = steps.max(1);
    (0..=count)
        .map(|i| {
            let t = i as f32 / count as f32;
            cubic_point(noodle.start, noodle.ctrl1, noodle.ctrl2, noodle.end, t)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc::proto::Trigger;

    #[test]
    fn empty_graph_produces_no_noodles() {
        assert!(compute(&[]).is_empty());
    }

    #[test]
    fn horizontal_forward_noodle_has_clean_handles_and_arrowhead() {
        let edges = [Edge {
            source_id: 1,
            source_rect: [0.0, 100.0, 120.0, 40.0],
            target_id: 2,
            target_rect: [320.0, 60.0, 200.0, 120.0],
            kind: NoodleKind::Navigate,
            selected: false,
        }];
        let out = compute(&edges);
        assert_eq!(out.len(), 1);
        let n = &out[0];
        assert!(!n.wrap_around);
        assert!(!n.dashed);
        assert_eq!(n.start, [120.0, 120.0]);
        assert_eq!(n.end, [320.0, 120.0]);
        assert!(n.ctrl1[0] > n.start[0]);
        assert!(n.ctrl2[0] < n.end[0]);
        assert!(n.arrowhead.left[0] < n.arrowhead.tip[0]);
        assert!(n.arrowhead.right[0] < n.arrowhead.tip[0]);
        assert_eq!(n.arrowhead.tip, n.end);
    }

    #[test]
    fn backward_connection_wraps_around_past_source_right() {
        let edges = [Edge {
            source_id: 10,
            source_rect: [400.0, 100.0, 100.0, 40.0],
            target_id: 2,
            target_rect: [0.0, 100.0, 200.0, 160.0],
            kind: NoodleKind::Navigate,
            selected: true,
        }];
        let out = compute(&edges);
        assert_eq!(out.len(), 1);
        let n = &out[0];
        assert!(n.wrap_around);
        assert!(n.ctrl1[0] > n.start[0]);
        assert!(n.ctrl2[0] < n.end[0]);
        assert!(n.ctrl1[1] < n.start[1]);
        assert_eq!(n.stroke, NAVIGATE_SELECTED_INK);
    }

    #[test]
    fn overlay_and_navigate_styles_differ() {
        let (nav_dashed, nav_col) = style_for(NoodleKind::Navigate, false);
        let (ov_dashed, ov_col) = style_for(NoodleKind::Overlay, false);
        let (_, nav_sel_col) = style_for(NoodleKind::Navigate, true);
        let (_, ov_sel_col) = style_for(NoodleKind::Overlay, true);

        assert!(!nav_dashed);
        assert!(ov_dashed);
        assert_ne!(nav_col, ov_col);
        assert!(nav_sel_col[3] > nav_col[3]);
        assert!(ov_sel_col[3] > ov_col[3]);
    }

    #[test]
    fn self_loop_wraps_without_degenerate_arrowhead() {
        let edges = [Edge {
            source_id: 5,
            source_rect: [10.0, 10.0, 100.0, 100.0],
            target_id: 5,
            target_rect: [10.0, 10.0, 100.0, 100.0],
            kind: NoodleKind::Overlay,
            selected: false,
        }];
        let out = compute(&edges);
        let n = &out[0];
        assert!(n.wrap_around);
        assert!(n.dashed);
        assert!(n.ctrl1[0] > n.start[0]);
        assert!(n.ctrl2[0] > n.end[0]);
        assert!(n.arrowhead.left[0].is_finite());
        assert!(n.arrowhead.right[1].is_finite());
    }

    #[test]
    fn edge_from_interaction_filters_non_frame_and_missing_targets() {
        let src = [0.0, 0.0, 80.0, 30.0];
        let lookup = |id: u64| (id == 42).then_some([200.0, 0.0, 320.0, 240.0]);

        let nav = Interaction::new(Trigger::Click, Action::Navigate(42));
        assert_eq!(
            edge_from_interaction(1, src, &nav, lookup, false).map(|e| e.kind),
            Some(NoodleKind::Navigate)
        );
        let ov = Interaction::new(Trigger::Click, Action::Overlay(42));
        assert_eq!(
            edge_from_interaction(1, src, &ov, lookup, true).map(|e| (e.kind, e.selected)),
            Some((NoodleKind::Overlay, true))
        );
        let missing = Interaction::new(Trigger::Click, Action::Navigate(99));
        assert!(edge_from_interaction(1, src, &missing, lookup, false).is_none());
        let close = Interaction::new(Trigger::Click, Action::Close);
        assert!(edge_from_interaction(1, src, &close, lookup, false).is_none());
        let back = Interaction::new(Trigger::Click, Action::Back);
        assert!(edge_from_interaction(1, src, &back, lookup, false).is_none());
        let url = Interaction::new(
            Trigger::Click,
            Action::Url("https://freshdesign.ai".to_owned()),
        );
        assert!(edge_from_interaction(1, src, &url, lookup, false).is_none());
    }

    #[test]
    fn cubic_sampling_hits_exact_endpoints() {
        let n = &compute(&[Edge {
            source_id: 1,
            source_rect: [0.0, 0.0, 100.0, 40.0],
            target_id: 2,
            target_rect: [250.0, 80.0, 100.0, 40.0],
            kind: NoodleKind::Navigate,
            selected: false,
        }])[0];
        let pts = sample(n, 8);
        assert_eq!(pts.len(), 9);
        assert_eq!(pts[0], n.start);
        assert_eq!(pts[8], n.end);
    }
}
