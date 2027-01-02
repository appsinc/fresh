//! A resize snapped to the edges around it.
//!
//! Split from `document_scene.rs` at the 800-line cap. The seam is a real
//! one: snapping is the only geometry here that *proposes* a value instead of
//! drawing or hitting one, and nothing else in that file reads it. The names
//! are re-exported from `document_scene` so its callers keep one path to the
//! canvas's geometry.

use client::Editor;
use crdt::NodeId;
use doc::resolve::Active;

use crate::document_scene::{Grip, rects};

/// A width and height snapped to the edges around them, with the guides to
/// draw for whichever snapped.
///
/// **What snapping means in an auto-layout document.** D-033 gives a node no
/// free position, so there is nothing to snap a *move* to: the position is the
/// order. What a person is actually trying to line up is a *size* -- this card
/// as wide as that one, this panel filling its parent's content box -- so that
/// is what snaps. The candidates are the siblings' edges and the parent's own
/// content box, which are the only edges on screen that mean anything.
///
/// The tolerance arrives in canvas units, so the caller divides a screen
/// distance by the zoom: a snap that got harder to hit as you zoomed out would
/// be a snap nobody could rely on.
#[must_use]
pub(crate) fn snap_size(
    editor: &Editor,
    page: NodeId,
    active: Active,
    node: NodeId,
    size: (f32, f32),
    grip: Grip,
    tolerance: f32,
) -> Snapped {
    let (w, h) = size;
    let boxes = rects(editor, page, active);
    let Some(own) = boxes.iter().find(|rect| rect.node == node).copied() else {
        return Snapped::none(w, h);
    };
    let Some((parent, _)) = editor.document().placement(node) else {
        return Snapped::none(w, h);
    };

    // Every edge worth lining up with: each sibling's two, and the parent's
    // content box, which is where its padding ends.
    let mut vertical = Vec::new();
    let mut horizontal = Vec::new();
    if let Some(frame) = boxes.iter().find(|rect| rect.node == parent) {
        vertical.extend([frame.x, frame.x + frame.w]);
        horizontal.extend([frame.y, frame.y + frame.h]);
    }
    for sibling in editor.children(parent) {
        if sibling == node {
            continue;
        }
        if let Some(rect) = boxes.iter().find(|r| r.node == sibling) {
            vertical.extend([rect.x, rect.x + rect.w]);
            horizontal.extend([rect.y, rect.y + rect.h]);
        }
    }
    // The page's ruler guides (D-103), which exist to be snapped to: a
    // guide is in page coordinates, which is exactly this solve's space.
    for guide in doc::chrome::parse_guides(&doc::jsx::unquote(
        editor
            .document()
            .get(page, crate::guides::GUIDES_KEY)
            .unwrap_or_default(),
    )) {
        match guide.axis {
            doc::chrome::Axis::Vertical => vertical.push(guide.at as f32),
            doc::chrome::Axis::Horizontal => horizontal.push(guide.at as f32),
        }
    }

    // The edge a resize moves is the trailing one: this shell writes `w` and
    // `h`, and auto layout decides where the node starts.
    let snap = |edge: f32, candidates: &[f32]| -> Option<f32> {
        candidates
            .iter()
            .copied()
            .filter(|candidate| (candidate - edge).abs() <= tolerance)
            .min_by(|a, b| {
                (a - edge)
                    .abs()
                    .partial_cmp(&(b - edge).abs())
                    .unwrap_or(core::cmp::Ordering::Equal)
            })
    };
    // **Only the axes the grip moves.** An edge handle changes one side, and
    // a guide for the side that is standing still is a line pointing at
    // something the drag is not doing.
    let right = (grip.x != 0).then(|| snap(own.x + w, &vertical)).flatten();
    let bottom = (grip.y != 0)
        .then(|| snap(own.y + h, &horizontal))
        .flatten();
    Snapped {
        w: right.map_or(w, |edge| (edge - own.x).max(1.0)),
        h: bottom.map_or(h, |edge| (edge - own.y).max(1.0)),
        guide_x: right,
        guide_y: bottom,
    }
}

/// What [`snap_size`] decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Snapped {
    pub w: f32,
    pub h: f32,
    /// Where to draw the vertical guide, in document space, when the width
    /// snapped.
    pub guide_x: Option<f32>,
    /// And the horizontal one, when the height did.
    pub guide_y: Option<f32>,
}

impl Snapped {
    const fn none(w: f32, h: f32) -> Self {
        Self {
            w,
            h,
            guide_x: None,
            guide_y: None,
        }
    }
}

/// How close an edge has to come, on screen, before it snaps.
pub(crate) const SNAP_REACH: f32 = 6.0;
