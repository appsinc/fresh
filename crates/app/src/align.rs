//! Align and distribute, as D-16 draws them.
//!
//! **Aligning inside an auto-layout parent is an edit to the parent.** D-033
//! makes every frame auto layout, so a child has no position of its own: what
//! "align left" means is that the frame holding it packs its children at the
//! start of whichever axis runs left to right. Which utility that is depends
//! on the parent's direction, and getting it wrong is the whole difficulty —
//! `items-start` is "left" in a column and "top" in a row.
//!
//! The six cells were drawn and dimmed for as long as the inspector has
//! existed, which is the defect `0013-editor-production.md` exists to remove.

use client::layout::Change;
use doc::layout::{Align, Justify};

use crate::State;

/// Which direction a cell aligns along, as the artboard groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    /// The three cells on the left: left, centre, right.
    Horizontal,
    /// The three beside them: top, middle, bottom.
    Vertical,
}

/// Where along that direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    Start,
    Centre,
    End,
}

impl State {
    /// Pack the selection's parent along one direction.
    ///
    /// **The parent's main axis decides which utility this is.** In a row,
    /// horizontal is `justify-*` and vertical is `items-*`; in a column they
    /// swap. A control that always wrote `items-*` would align left correctly
    /// in a column and align *top* in a row, which is the kind of wrong that
    /// looks like the button doing nothing.
    pub(crate) fn align(&mut self, axis: Axis, edge: Edge) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(parent) = self.parent_of(node) else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let horizontal = client::layout::layout_of(
            &self.doc.editor,
            parent,
            client::layout::parent_axis(&self.doc.editor, parent, &theme),
            self.active(),
            &theme,
        )
        .axis
        .is_horizontal();

        let along_main = horizontal == (axis == Axis::Horizontal);
        let change = if along_main {
            Change::Justify(match edge {
                Edge::Start => Justify::Start,
                Edge::Centre => Justify::Center,
                Edge::End => Justify::End,
            })
        } else {
            Change::Align(match edge {
                Edge::Start => Align::Start,
                Edge::Centre => Align::Center,
                Edge::End => Align::End,
            })
        };
        self.apply_layout(parent, change);
    }

    /// Spread the selection's siblings out, which is `justify-between`.
    ///
    /// **The only distribution auto layout has.** Figma's "distribute spacing"
    /// sets equal gaps between free-floating objects; in a flex row the same
    /// intent is one utility, and inventing a per-child margin to imitate the
    /// other kind would write a layout the serialised JSX could not carry.
    pub(crate) fn distribute(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(parent) = self.parent_of(node) else {
            return;
        };
        self.apply_layout(parent, Change::Justify(Justify::Between));
    }

    /// Run one layout change, recording it for the agent.
    fn apply_layout(&mut self, node: crdt::NodeId, change: Change) {
        let theme = crate::document::theme(&self.doc.editor);
        let command = client::layout::change(&self.doc.editor, node, change, &theme);
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Tidy up (0046): sort a free-form multi-selection along its dominant
    /// axis, even the spacing, and level the cross axis to the first node.
    ///
    /// **Absolute siblings only.** A flow child has no position of its own
    /// (D-033): its order is the tree and its spacing is the parent's gap,
    /// which is already even by construction, so the flow spelling of this
    /// intent is [`State::distribute`]'s `justify-between` and the gap
    /// field. A selection this cannot apply to is left alone, quietly, like
    /// an align with no parent.
    pub(crate) fn tidy_up(&mut self) {
        let Some(boxes) = self.absolute_selection() else {
            return;
        };
        let horizontal = dominant_is_horizontal(&boxes);
        let mut sorted = boxes;
        sorted.sort_by(|a, b| {
            let (pa, pb) = if horizontal { (a.x, b.x) } else { (a.y, b.y) };
            pa.partial_cmp(&pb).unwrap_or(core::cmp::Ordering::Equal)
        });
        let cross = if horizontal { sorted[0].y } else { sorted[0].x };
        let spaced = evened(&sorted, horizontal);
        let sets: Vec<(crdt::NodeId, f32, f32)> = spaced
            .iter()
            .map(|(abs, main)| {
                if horizontal {
                    (abs.node, *main, cross)
                } else {
                    (abs.node, cross, *main)
                }
            })
            .collect();
        self.place_absolute(&sets);
    }

    /// Distribute spacing (0046): even the gaps along one axis, first and
    /// last staying put. The same arithmetic as tidy, minus the sort and
    /// the cross-axis levelling, which is exactly Figma's split between
    /// the two.
    pub(crate) fn distribute_spacing(&mut self, horizontal: bool) {
        let Some(mut boxes) = self.absolute_selection() else {
            return;
        };
        boxes.sort_by(|a, b| {
            let (pa, pb) = if horizontal { (a.x, b.x) } else { (a.y, b.y) };
            pa.partial_cmp(&pb).unwrap_or(core::cmp::Ordering::Equal)
        });
        let spaced = evened(&boxes, horizontal);
        let sets: Vec<(crdt::NodeId, f32, f32)> = spaced
            .iter()
            .map(|(abs, main)| {
                if horizontal {
                    (abs.node, *main, abs.y)
                } else {
                    (abs.node, abs.x, *main)
                }
            })
            .collect();
        self.place_absolute(&sets);
    }

    /// The selection as absolute boxes, when the whole selection qualifies:
    /// two or more absolute siblings of one parent, each with a solved
    /// size. `None` otherwise, because moving half a selection is worse
    /// than moving none of it.
    fn absolute_selection(&self) -> Option<Vec<AbsBox>> {
        let nodes = self.selection_nodes();
        if nodes.len() < 2 {
            return None;
        }
        let parent = self.parent_of(*nodes.first()?)?;
        let mut out = Vec::with_capacity(nodes.len());
        for node in nodes {
            if self.parent_of(node) != Some(parent) {
                return None;
            }
            let info = crate::position::info(&self.doc.editor, node);
            if !info.editable {
                return None;
            }
            let (w, h) = crate::position::solved_size(&self.doc.editor, node)?;
            out.push(AbsBox {
                node,
                x: info.x.parse().ok()?,
                y: info.y.parse().ok()?,
                w,
                h,
            });
        }
        Some(out)
    }

    /// Write each node's insets, as one history step through the batch
    /// seam. The same families a drag re-anchors: the opposite edges go, or
    /// the box would stretch instead of moving.
    fn place_absolute(&mut self, sets: &[(crdt::NodeId, f32, f32)]) {
        let class_sets: Vec<(crdt::NodeId, String, String)> = {
            let theme = crate::document::theme(&self.doc.editor);
            sets.iter()
                .filter_map(|(node, x, y)| {
                    let value = client::layout::place(&self.doc.editor, *node, *x, *y, &theme);
                    let current = self
                        .doc
                        .editor
                        .document()
                        .get(*node, client::layout::CLASS)
                        .unwrap_or_default();
                    // A node already in place writes nothing: a no-op must
                    // not become part of an undo step.
                    (value != current).then(|| (*node, client::layout::CLASS.to_string(), value))
                })
                .collect()
        };
        self.run_class_sets(class_sets);
    }
}

/// One absolute node's box, in its parent's units.
#[derive(Debug, Clone, Copy)]
struct AbsBox {
    node: crdt::NodeId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Whether the selection spreads wider than it spreads tall: which axis a
/// tidy means by "the" axis.
fn dominant_is_horizontal(boxes: &[AbsBox]) -> bool {
    let span = |f: fn(&AbsBox) -> (f32, f32)| {
        let lo = boxes.iter().map(|b| f(b).0).fold(f32::INFINITY, f32::min);
        let hi = boxes
            .iter()
            .map(|b| f(b).1)
            .fold(f32::NEG_INFINITY, f32::max);
        hi - lo
    };
    span(|b| (b.x, b.x + b.w)) >= span(|b| (b.y, b.y + b.h))
}

/// Evenly spaced positions along one axis: the first box stays, the gaps
/// become equal, and the arithmetic lands the last box exactly where it
/// started. `boxes` must already be sorted along that axis.
fn evened(boxes: &[AbsBox], horizontal: bool) -> Vec<(AbsBox, f32)> {
    let main = |b: &AbsBox| if horizontal { (b.x, b.w) } else { (b.y, b.h) };
    let (first, _) = main(&boxes[0]);
    let (last_start, last_size) = main(&boxes[boxes.len() - 1]);
    let sizes: f32 = boxes.iter().map(|b| main(b).1).sum();
    let free = (last_start + last_size) - first - sizes;
    let gap = free / (boxes.len() - 1) as f32;
    let mut at = first;
    boxes
        .iter()
        .map(|b| {
            let position = at;
            at += main(b).1 + gap;
            (*b, position)
        })
        .collect()
}
