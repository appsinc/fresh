//! The Layout grid section's writes: add, remove, retune, recolour.
//!
//! A frame's grids are one property, `prop:layout-grid` (D-103's shape), so
//! every change here reads the list, edits it, and writes the canonical
//! value back whole: one undoable step, one op the agent sees, and a value
//! MCP reads and writes with `get_node` / `set_properties` unchanged.

use doc::chrome::{self, GridKind, LayoutGrid};

use crate::State;
use crate::guides::LAYOUT_GRID_KEY;

/// Which of a grid's numbers a control edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GridPart {
    /// Column or row count; the cell size for a uniform grid.
    Count,
    Gutter,
    Margin,
}

/// The swatch's preset ring: red, blue, green, grey, all at 10%. A cycle
/// rather than a picker, the way clicking a token swatch cycles (D-27);
/// an arbitrary colour is one `set_properties` away.
const COLOURS: [[u8; 4]; 4] = [
    [0xFF, 0x00, 0x00, 0x1A],
    [0x25, 0x63, 0xEB, 0x1A],
    [0x17, 0xC9, 0x64, 0x1A],
    [0x78, 0x78, 0x78, 0x1A],
];

impl State {
    /// A node's layout grids, parsed from `prop:layout-grid`.
    pub(crate) fn node_grids(&self, node: crdt::NodeId) -> Vec<LayoutGrid> {
        self.doc
            .editor
            .document()
            .get(node, LAYOUT_GRID_KEY)
            .map(|value| chrome::parse_layout_grids(&doc::jsx::unquote(value)))
            .unwrap_or_default()
    }

    /// Add a fresh grid of `kind` to the selected frame, and open its row.
    pub(crate) fn add_layout_grid(&mut self, kind: GridKind) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grids = self.node_grids(node);
        grids.push(LayoutGrid::new(kind));
        self.grid_open = Some(grids.len() - 1);
        self.write_grids(node, &grids);
    }

    /// Remove the selection's `index`th grid.
    pub(crate) fn remove_layout_grid(&mut self, index: usize) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grids = self.node_grids(node);
        if index >= grids.len() {
            return;
        }
        grids.remove(index);
        self.grid_open = None;
        self.write_grids(node, &grids);
    }

    /// Set one number on the selection's `index`th grid.
    ///
    /// Clamped here as well as at parse, so a scrub cannot write a value
    /// the grammar would immediately round off.
    pub(crate) fn set_grid_part(&mut self, index: usize, part: GridPart, value: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grids = self.node_grids(node);
        let Some(grid) = grids.get_mut(index) else {
            return;
        };
        let px = |max: f32| value.clamp(0.0, max).round() as u16;
        match part {
            GridPart::Count => match &mut grid.kind {
                GridKind::Columns(n) | GridKind::Rows(n) => {
                    *n = value.clamp(1.0, 100.0).round() as u16;
                }
                GridKind::Uniform(size) => *size = value.clamp(1.0, 512.0).round() as u16,
            },
            GridPart::Gutter => grid.gutter = px(1000.0),
            GridPart::Margin => grid.margin = px(1000.0),
        }
        self.write_grids(node, &grids);
    }

    /// Step the `index`th grid's colour through the preset ring.
    pub(crate) fn cycle_grid_colour(&mut self, index: usize) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grids = self.node_grids(node);
        let Some(grid) = grids.get_mut(index) else {
            return;
        };
        let at = COLOURS.iter().position(|c| *c == grid.colour);
        grid.colour = COLOURS[at.map_or(0, |i| (i + 1) % COLOURS.len())];
        self.write_grids(node, &grids);
    }

    /// The one write: the whole list, canonically printed.
    fn write_grids(&mut self, node: crdt::NodeId, grids: &[LayoutGrid]) {
        let command = client::Command::Set {
            node,
            key: LAYOUT_GRID_KEY.to_owned(),
            value: doc::jsx::quote(&chrome::print_layout_grids(grids)),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}
