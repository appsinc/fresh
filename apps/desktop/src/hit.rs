//! The hit test and the drop target: where a point lands, and where a drag
//! should put things.
//!
//! Split from `document_scene.rs` at the 800-line cap. The seam is the
//! pointer: everything here answers "what is under it" or "where does it
//! drop", and nothing here paints.

use client::Editor;
use crdt::NodeId;
use doc::resolve::Active;

use super::document_scene::{INSET, is_column, rects};
use crate::document::theme;

/// Which node is under a point, in canvas space.
///
/// **The last containing rect wins.** `solve_with` returns parents before
/// children, so the deepest node under the pointer is the last one that
/// contains it. Taking the first would select the page every time, since the
/// page contains everything.
#[must_use]
pub(crate) fn hit(editor: &Editor, page: NodeId, active: Active, x: f32, y: f32) -> Option<NodeId> {
    hit_excluding_inner(editor, page, active, x, y, None)
}

/// [`hit`], ignoring one node and everything inside it.
///
/// **For a drag, which must not drop a node onto itself.** Without the
/// exclusion the node being dragged is always the topmost thing under the
/// pointer, so every drag finds itself and nothing ever moves.
#[must_use]
pub(crate) fn hit_excluding(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: NodeId,
) -> Option<NodeId> {
    hit_excluding_inner(editor, page, active, x, y, Some(skip))
}

fn hit_excluding_inner(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: Option<NodeId>,
) -> Option<NodeId> {
    let boxes = rects(editor, page, active);
    let theme = theme(editor);
    let library = client::component::library(editor);
    // The same spins the scene draws with: a hit test that undid a different
    // rotation than the render applied would select the node that *was* under
    // the pointer before anything turned.
    let spins = crate::rotate::spins(editor, &boxes, &library, &theme, None);
    boxes
        .iter()
        .rfind(|rect| {
            if skip == Some(rect.node) {
                return false;
            }
            // A locked layer is not clickable: the rail is the way to select
            // it, which is what locking is *for* — the background stops
            // swallowing every click meant for what sits on it.
            if editor.document().get(rect.node, client::tree::LOCKED) == Some("true") {
                return false;
            }
            // Into the node's own unrotated frame, relative to the centre its
            // box is drawn about; containment is then a plain half-extent test
            // whether the node turned or not.
            let local = spins.get(&rect.node).map_or_else(
                || {
                    [
                        x - (rect.x + INSET + rect.w / 2.0),
                        y - (rect.y + INSET + rect.h / 2.0),
                    ]
                },
                |spin| crate::rotate::to_local(spin, x, y),
            );
            local[0].abs() <= rect.w / 2.0 && local[1].abs() <= rect.h / 2.0
        })
        .map(|rect| rect.node)
}

/// Where a dragged node should land: which parent, and where among its
/// children.
///
/// **Every frame is auto layout (D-033), so there is no free position inside
/// one and moving *is* reordering.** A drop that always appended was useless
/// for the thing dragging is most used for: putting a row above the row that
/// is already there.
///
/// Two readings of the same gesture, and the edge is what separates them. Near
/// a node's leading or trailing edge, along its parent's axis, the drop is
/// *beside* it. Anywhere else inside a frame, the drop is *into* it, at the
/// index the pointer names against its children's midpoints. Every `div` is a
/// frame in this document model, so without the edge band a drop onto a row
/// could only ever mean "inside that row", and a list could not be reordered
/// at all.
///
/// `None` when the pointer is over nothing, or over the dragged node itself.
#[must_use]
pub(crate) fn drop_target(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: NodeId,
) -> Option<(NodeId, client::Place)> {
    let target = hit_excluding(editor, page, active, x, y, skip)?;
    let boxes = rects(editor, page, active);
    let theme = theme(editor);
    let at = |node: NodeId| boxes.iter().find(|rect| rect.node == node).copied();

    // Beside the target, when the pointer is in the band at either end of it.
    if let Some((parent, _)) = editor.document().placement(target)
        && let Some(rect) = at(target)
    {
        let column = is_column(editor, parent, active, &theme);
        let (pos, start, extent) = if column {
            (y, rect.y + INSET, rect.h)
        } else {
            (x, rect.x + INSET, rect.w)
        };
        let band = (extent * EDGE_BAND).clamp(EDGE_MIN, EDGE_MAX);
        if pos < start + band {
            return Some((parent, client::Place::Before(target)));
        }
        if pos > start + extent - band {
            return Some((parent, client::Place::After(target)));
        }
    }

    // Otherwise into the frame under the pointer, at the index it names; or
    // beside a leaf, which is the same question asked of the leaf's parent.
    let frame = client::tree::Kind::from_tag(
        editor
            .document()
            .get(target, client::tree::TAG)
            .unwrap_or_default(),
    ) == client::tree::Kind::Frame;
    let parent = if frame {
        target
    } else {
        editor.document().placement(target).map(|(p, _)| p)?
    };
    let column = is_column(editor, parent, active, &theme);
    let place = editor
        .children(parent)
        .into_iter()
        .filter(|child| *child != skip)
        .find(|child| {
            at(*child).is_some_and(|rect| {
                if column {
                    y < rect.y + INSET + rect.h / 2.0
                } else {
                    x < rect.x + INSET + rect.w / 2.0
                }
            })
        })
        .map_or(client::Place::Last, client::Place::Before);
    Some((parent, place))
}

/// How much of a node's extent, at each end, reads as "beside it".
///
/// **Generous on purpose.** Every `div` is a frame in this document model, so
/// the only thing separating "drop into this row" from "drop above this row"
/// is where in the row the pointer is. A mean band makes reordering a list
/// feel like a knack; a wide one makes dropping *into* a small node hard, and
/// dropping into a small node is the rarer of the two.
const EDGE_BAND: f32 = 0.3;

/// A floor, so a thin node is not all interior, and a cap, so a tall frame is
/// not mostly edge.
const EDGE_MIN: f32 = 4.0;
const EDGE_MAX: f32 = 24.0;
