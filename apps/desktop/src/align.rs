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
}
