//! Ruler guides: dragged out of a ruler, moved, dragged back to delete.
//!
//! The model is D-103's: guides are a property on the **page** node
//! (`prop:guides`, axis-prefixed integers in page coordinates), written
//! through the same command path as every other edit, so a drag that ends is
//! one undoable step, one set of ops the agent sees, and one value that
//! survives a restart on any machine. Nothing here draws: the gesture's
//! preview rides [`crate::edit::Drag::Guide`] and `chrome_scene` paints it.

use doc::chrome::{self, Axis, Guide};

use crate::State;
use crate::document_scene::INSET;
use crate::edit::Drag;

/// The rulers' thickness, in slot points. Screen-fixed: the strips do not
/// scale with the zoom, which is what makes them rulers rather than artwork.
pub(crate) const RULER: f32 = 20.0;

/// How close the pointer must be to a guide to grab it, on screen.
const GRAB: f32 = 4.0;

impl State {
    /// The active page's guides, parsed from `prop:guides`.
    pub(crate) fn page_guides(&self) -> Vec<Guide> {
        let Some(page) = self.active_page() else {
            return Vec::new();
        };
        self.doc
            .editor
            .document()
            .get(page, GUIDES_KEY)
            .map(|value| chrome::parse_guides(&doc::jsx::unquote(value)))
            .unwrap_or_default()
    }

    /// Whether a slot point is inside a ruler strip (the corner counts).
    ///
    /// A band, never a half-plane: a synthetic press at a negative
    /// coordinate is outside the slot, not on a ruler.
    pub(crate) fn in_ruler(&self, x: f32, y: f32) -> bool {
        (x >= 0.0 && y >= 0.0) && ((0.0..RULER).contains(&x) || (0.0..RULER).contains(&y))
    }

    /// The guide gesture a press starts, if it starts one.
    ///
    /// A press in a ruler drags a new guide out of it; a press on an existing
    /// guide (Select tool only) picks it up. The corner starts a gesture that
    /// can never create, which is what swallows the press so the artwork
    /// under the strip is not selected through it.
    pub(crate) fn guide_drag_at(&self, x: f32, y: f32) -> Option<Drag> {
        let (cx, cy) = self.to_canvas(x, y);
        // Out of a ruler: the new guide follows the pointer, and `delete` is
        // true while it is still over the strip, so a press released in
        // place creates nothing.
        if self.in_ruler(x, y) {
            // The corner belongs to both rulers and so to neither: its
            // gesture exists only to own the press.
            let axis = if y < RULER && x >= RULER {
                Axis::Horizontal
            } else {
                Axis::Vertical
            };
            let at = match axis {
                Axis::Vertical => cx - INSET,
                Axis::Horizontal => cy - INSET,
            };
            return Some(Drag::Guide {
                axis,
                index: None,
                at,
                delete: true,
            });
        }
        // An existing guide under the pointer. The reach is a screen
        // distance, like the handles': a guide that got harder to grab as
        // you zoomed out would be a guide nobody could move.
        if self.tool != crate::tools::Tool::Select {
            return None;
        }
        let reach = GRAB / self.view.zoom.max(0.01);
        self.page_guides()
            .iter()
            .enumerate()
            .find(|(_, guide)| {
                let line = guide.at as f32 + INSET;
                match guide.axis {
                    Axis::Vertical => (cx - line).abs() <= reach,
                    Axis::Horizontal => (cy - line).abs() <= reach,
                }
            })
            .map(|(index, guide)| Drag::Guide {
                axis: guide.axis,
                index: Some(index),
                at: guide.at as f32,
                delete: false,
            })
    }

    /// Carry a guide drag forward. `dx`/`dy` are totals from the press, like
    /// every other drag delta.
    pub(crate) fn guide_drag_to(&mut self, dx: f32, dy: f32) {
        let Some(Drag::Guide { axis, index, .. }) = self.drag else {
            return;
        };
        let (sx, sy) = self.drag_start;
        let (px, py) = (sx + dx, sy + dy);
        let (cx, cy) = self.to_canvas(px, py);
        // Back over the matching ruler deletes, which is how every tool
        // spells "get rid of this guide".
        let (at, delete) = match axis {
            Axis::Vertical => (cx - INSET, px < RULER),
            Axis::Horizontal => (cy - INSET, py < RULER),
        };
        self.drag = Some(Drag::Guide {
            axis,
            index,
            at,
            delete,
        });
    }

    /// Finish a guide drag: the one write, as one undoable step.
    pub(crate) fn end_guide_drag(&mut self) {
        let Some(Drag::Guide {
            axis,
            index,
            at,
            delete,
        }) = self.drag
        else {
            return;
        };
        let mut guides = self.page_guides();
        match (index, delete) {
            // Dragged out of the ruler and released back over it: nothing
            // was ever created, so nothing is written.
            (None, true) => return,
            (None, false) => guides.push(Guide {
                axis,
                // D-103 stores integers; the gesture works in floats and
                // rounds once, at the write.
                at: rounded(at),
            }),
            (Some(i), false) => {
                if let Some(guide) = guides.get_mut(i) {
                    guide.at = rounded(at);
                }
            }
            (Some(i), true) => {
                if i < guides.len() {
                    guides.remove(i);
                }
            }
        }
        self.write_guides(&guides);
    }

    /// Write the page's guides, as the canonical `prop:guides` value.
    fn write_guides(&mut self, guides: &[Guide]) {
        let Some(page) = self.active_page() else {
            return;
        };
        let command = client::Command::Set {
            node: page,
            key: GUIDES_KEY.to_owned(),
            // JSON-encoded like every `prop:` value, so the printed JSX
            // carries `data-guides="..."` rather than an expression.
            value: doc::jsx::quote(&chrome::print_guides(guides)),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

/// The CRDT key guides live under: `prop:` + the name D-103 fixes.
pub(crate) const GUIDES_KEY: &str = "prop:guides";

/// And the frames' layout grids, same bargain.
pub(crate) const LAYOUT_GRID_KEY: &str = "prop:layout-grid";

fn rounded(at: f32) -> i32 {
    if at.is_finite() {
        at.round().clamp(-1_000_000.0, 1_000_000.0) as i32
    } else {
        0
    }
}
