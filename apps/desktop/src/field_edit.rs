//! Inspector edits: one field, one class write, one undo step.
//!
//! Split from `edit.rs` at the 800-line cap. The seam: everything here turns
//! an inspector control's intent (step, exact value, variant choice) into a
//! command, and nothing here touches the pointer or the canvas.

use crate::State;

impl State {
    /// Move one inspector field by one notch.
    ///
    /// **The same path the `[` and `]` keys take**, lifted out of the key
    /// handler so a click and a keystroke cannot mean different things. On a
    /// number this is a step; on an enumeration it is the next member. Both
    /// are "the control moved one notch", which is what both inputs mean.
    pub(crate) fn step_layout(&mut self, field: crate::inspector::Field, forward: bool) {
        if self.doc.editor.selection().is_empty() {
            return;
        }
        let theme = crate::document::theme(&self.doc.editor);
        if field == crate::inspector::Field::Rotation {
            // One degree per press: the finest honest step for an angle, and
            // the drag's 15-degree snap stays a Shift affair. Each node turns
            // from its *own* angle, the stepper rule every field keeps.
            let active = self.active();
            let library = client::component::library(&self.doc.editor);
            let step = if forward { 1.0 } else { -1.0 };
            self.set_class_on_selection(|editor, node, theme| {
                let current = crate::rotate::own_degrees(editor, node, active, &library, theme);
                let class = editor
                    .document()
                    .get(node, client::layout::CLASS)
                    .unwrap_or_default();
                Some(crate::rotate::rewrite(class, current + step))
            });
            self.focus_layout(field);
            return;
        }
        // Per node, so each one moves one notch from its own value: stepping
        // a mixed selection keeps it mixed rather than levelling it, which
        // is what "one notch" honestly means over several nodes.
        self.apply_change_per_node(|editor, node| field.step(editor, node, forward, &theme));
        // Clicking a field is also how you choose it, so the keyboard carries
        // on from wherever the pointer left off.
        self.focus_layout(field);
    }

    /// D-32's replace: rebind every use of the chosen colour across the
    /// selection to `token`. One Set per changed node, applied as one
    /// gesture; the agent sees every op, like the rename walk it reuses.
    pub(crate) fn replace_selection_colour(&mut self, index: usize, token: &str) {
        let roots: Vec<crdt::NodeId> = self.doc.editor.selection().nodes().to_vec();
        if roots.is_empty() {
            return;
        }
        let theme = crate::document::theme(&self.doc.editor);
        let colours = client::selection_colours::collect(&self.doc.editor, &roots, &theme);
        let Some(chosen) = colours.get(index) else {
            return;
        };
        let commands = client::selection_colours::replace(
            &self.doc.editor,
            &roots,
            &chosen.colour,
            token,
            &theme,
        );
        for command in commands {
            if let Ok(applied) = self.doc.run(command) {
                self.agent.record(&applied.ops);
            }
        }
        self.edits += 1;
        self.colour_row = None;
    }

    /// One pick from D-29b's blend menu. The menu lists only what the
    /// canvas renders (0042): a mode that would silently draw as Normal is
    /// refused by never being offered. Normal is the absence of the class.
    pub(crate) fn choose_blend(&mut self, choice: &str) {
        let utility = match choice {
            "normal" => None,
            "multiply" => Some("mix-blend-multiply"),
            "screen" => Some("mix-blend-screen"),
            "plus-lighter" => Some("mix-blend-plus-lighter"),
            _ => return,
        };
        self.set_class_on_selection(|editor, node, theme| {
            Some(match utility {
                Some(utility) => client::layout::rewrite(editor, node, &[utility], theme),
                None => client::layout::without(editor, node, &["mix-blend-"], theme),
            })
        });
    }

    /// One pick from D-29b's size menu: a sizing mode, or a new bound.
    ///
    /// "Fixed" and the bounds freeze the dimension the canvas shows right
    /// now, which is what makes the pick feel like a no-op until you edit
    /// it: the box does not jump, the number just becomes yours to change.
    pub(crate) fn choose_size(&mut self, dim: doc::layout::Dim, choice: &str) {
        use client::layout::Change;
        use doc::layout::{Dim, Sizing};
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let solved = crate::position::solved_size(&self.doc.editor, node);
        let axis_px = solved.map(|(w, h)| if dim == Dim::Width { w } else { h });
        let change = match choice {
            "fill" => Change::Size(dim, Sizing::Fill),
            "hug" => Change::Size(dim, Sizing::Hug),
            "fixed" => {
                let Some(px) = axis_px else { return };
                Change::Size(dim, Sizing::Fixed(px.round()))
            }
            "min" | "max" => {
                let Some(px) = axis_px else { return };
                Change::Limit {
                    dim,
                    max: choice == "max",
                    px: Some(px.round()),
                }
            }
            _ => return,
        };
        self.apply_change(change);
    }

    /// One pick from D-29b's Self menu: a cross-axis override, or Auto,
    /// which is the absence of any self- class at all.
    pub(crate) fn choose_align_self(&mut self, choice: &str) {
        use doc::layout::Align;
        let align = match choice {
            "auto" => None,
            "start" => Some(Align::Start),
            "center" => Some(Align::Center),
            "end" => Some(Align::End),
            "stretch" => Some(Align::Stretch),
            "baseline" => Some(Align::Baseline),
            _ => return,
        };
        self.apply_change(client::layout::Change::AlignSelf(align));
    }

    /// One pick from the grid child's Place menu (D-054): a two-axis
    /// override, or Auto, which is the absence of any place-self class.
    pub(crate) fn choose_place_self(&mut self, choice: &str) {
        use doc::layout::Place;
        let place = match choice {
            "auto" => None,
            "start" => Some(Place::Start),
            "center" => Some(Place::Center),
            "end" => Some(Place::End),
            "stretch" => Some(Place::Stretch),
            _ => return,
        };
        self.apply_change(client::layout::Change::PlaceSelf(place));
    }

    /// The Fit columns toggle (D-054): on writes the one auto-fit template
    /// at a 240px minimum, the width a card settles at in most inventories;
    /// off returns to counted columns. The count the template replaced is
    /// not stored anywhere, so off means two columns, the same seed the
    /// Grid mode press uses.
    pub(crate) fn toggle_fit_columns(&mut self) {
        use client::layout::Change;
        use doc::layout::GridTracks;
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let layout = client::layout::layout_of_with(
            &self.doc.editor,
            node,
            client::layout::parent_axis(&self.doc.editor, node, &theme),
            doc::Active::light(),
            &library,
            &theme,
        );
        let change = match layout.grid_cols {
            Some(GridTracks::AutoFit(_)) => Change::GridCols(2),
            _ => Change::FitColumns(240.0),
        };
        self.apply_change(change);
    }

    /// D-29b's stroke sides toggle, the corners bargain again: opening is
    /// free, closing while the sides disagree levels them to the top value
    /// through one uniform write.
    pub(crate) fn toggle_stroke_sides(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let widths = client::paint::stroke_with(
            &self.doc.editor,
            node,
            doc::Active::light(),
            &library,
            &theme,
        )
        .map(|(_, w)| w)
        .unwrap_or([0.0; 4]);
        let uniform = widths.iter().all(|w| (w - widths[0]).abs() < 0.01);
        if self.stroke_unlinked || !uniform {
            self.stroke_unlinked = false;
            if !uniform {
                self.apply_change(client::layout::Change::StrokeWidth(widths[0]));
            }
        } else {
            self.stroke_unlinked = true;
        }
    }

    /// D-29b's corners toggle. Opening is free; closing while the corners
    /// disagree is a real edit, the same bargain the padding link strikes:
    /// the top-left value wins and one rounded- write spreads it.
    pub(crate) fn toggle_corners(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let radii = crate::document::radii_of(&self.doc.editor, node);
        let uniform = radii.iter().all(|r| (r - radii[0]).abs() < 0.5);
        if self.corners_unlinked || !uniform {
            self.corners_unlinked = false;
            if !uniform {
                self.apply_change(client::layout::Change::Radius(radii[0]));
            }
        } else {
            self.corners_unlinked = true;
        }
    }

    /// Set one field to an exact value: what a typed entry commits and what
    /// a scrub streams. Rotation routes to its own write path so the field
    /// and the gesture cannot serialise differently.
    pub(crate) fn set_field_to(&mut self, field: crate::inspector::Field, value: f32) {
        if self.doc.editor.selection().is_empty() {
            return;
        }
        if field == crate::inspector::Field::Rotation {
            // A typed angle is a write-through: every selected node turns to
            // exactly this, which is what replacing a mixed value means.
            self.set_class_on_selection(|editor, node, _| {
                let class = editor
                    .document()
                    .get(node, client::layout::CLASS)
                    .unwrap_or_default();
                Some(crate::rotate::rewrite(class, value))
            });
            return;
        }
        let theme = crate::document::theme(&self.doc.editor);
        // A typed number replaces across the selection; a node the field
        // cannot apply to (X on a flow child) sits the write out.
        self.apply_change_per_node(|editor, node| field.set_to(editor, node, value, &theme));
    }

    /// Put the inspector's keyboard focus on a field.
    fn focus_layout(&mut self, field: crate::inspector::Field) {
        let rows = crate::inspector::focus_rows(&self.doc.editor);
        if let Some(at) = rows
            .iter()
            .position(|f| matches!(f, crate::inspector::Focus::Layout(f) if *f == field))
        {
            self.field = at;
        }
    }

    /// Select a variant value on the selected instance, by name.
    ///
    /// The write behind both paths: the dropdown picks it directly, `[` and
    /// `]` cycle to it. One function, so a menu pick and a keystroke cannot
    /// come to mean different things.
    pub(crate) fn set_variant(&mut self, axis: &str, value: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let library = client::component::library(&self.doc.editor);
        let Some(command) =
            client::component::set_variant(&self.doc.editor, node, &library, axis, value)
        else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Cycle one of the document's colour variables to its next value.
    ///
    /// The same edit the `V` key makes, but on the token you clicked rather
    /// than on whichever one the document calls its brand.
    pub(crate) fn cycle_token(&mut self, token: &str) {
        let theme = crate::document::theme(&self.doc.editor);
        let next = crate::document::next_value(&theme, token, self.active());
        let Some(command) =
            client::theme::set(&self.doc.editor, doc::theme::Namespace::Color, token, &next)
        else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Show or hide the left rail.
    pub(crate) const fn toggle_rail(&mut self) {
        self.rail_open = !self.rail_open;
    }
}
