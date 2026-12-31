//! D-31's Effects and gradient-fill edits: what the + menus add, what the
//! minus takes away, and the part fields of a shadow layer.
//!
//! Every write is a class write through the same merge as everything else;
//! the serialiser (`client::shadow::utility`) and the reader are a fixed
//! point, so an edited shadow reads back exactly as written.

use crate::State;

/// Which number of a shadow layer a field edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShadowPart {
    X,
    Y,
    Blur,
    Spread,
}

/// Which Effects row's part editor is open. Four rows, one editor: the
/// section mirrors Figma's, where opening one effect closes the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Effect {
    Drop,
    Inner,
    LayerBlur,
    BackdropBlur,
}

impl State {
    /// The Effects + menu's entries: a default drop or inner shadow from
    /// the document's own scale, so the first press shows something real.
    pub(crate) fn add_shadow(&mut self, inset: bool) {
        let utility = if inset {
            "inset-shadow-sm"
        } else {
            "shadow-md"
        };
        self.rewrite_selection(&[utility]);
    }

    /// The row's minus: the family goes in every variant, like every
    /// remove (a dark:shadow- left behind would be a row that lies).
    pub(crate) fn remove_shadow(&mut self, inset: bool) {
        let families: &[&str] = if inset {
            &["inset-shadow", "inset-shadow-"]
        } else {
            &["shadow", "shadow-"]
        };
        self.strip_selection_everywhere(families);
    }

    /// The + menu's blur entries: the theme's `md` step, so the first
    /// press is visible without being a smear.
    pub(crate) fn add_blur(&mut self, backdrop: bool) {
        let utility = if backdrop {
            "backdrop-blur-md"
        } else {
            "blur-md"
        };
        self.rewrite_selection(&[utility]);
        self.effect_open = Some(if backdrop {
            Effect::BackdropBlur
        } else {
            Effect::LayerBlur
        });
    }

    /// A blur row's minus, across every variant like every remove. The
    /// layer families cannot eat the backdrop ones: `backdrop-blur-md`
    /// does not start with `blur`.
    pub(crate) fn remove_blur(&mut self, backdrop: bool) {
        let families: &[&str] = if backdrop {
            &["backdrop-blur", "backdrop-blur-"]
        } else {
            &["blur", "blur-"]
        };
        self.strip_selection_everywhere(families);
        self.effect_open = None;
    }

    /// The Radius field: an arbitrary length, leaving the scale token
    /// behind the moment a designer touches the number, like a shadow part.
    pub(crate) fn set_blur_radius(&mut self, backdrop: bool, value: f32) {
        let px = value.max(0.0).round() as i32;
        let prefix = if backdrop { "backdrop-blur" } else { "blur" };
        let utility = format!("{prefix}-[{px}px]");
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// The stroke style well: Solid is the default, so choosing it strips
    /// the keyword family rather than writing a class that says nothing;
    /// Dashed and Dotted replace across variants, like the kind switch.
    pub(crate) fn set_stroke_style(&mut self, choice: &str) {
        let families: &[&str] = &[
            "border-solid",
            "border-dashed",
            "border-dotted",
            "border-none",
        ];
        match choice {
            "solid" => self.strip_selection_everywhere(families),
            "dashed" => self.restrip_then(families, &["border-dashed"]),
            "dotted" => self.restrip_then(families, &["border-dotted"]),
            _ => {}
        }
    }

    /// One number of the first layer. Reads the resolved layers, moves the
    /// part, writes the whole list back as the arbitrary utility: the
    /// token is left behind the moment a designer touches a number, which
    /// is what detaching from a scale means.
    pub(crate) fn set_shadow_part(&mut self, inset: bool, part: ShadowPart, value: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let mut layers = if inset {
            client::shadow::inset_shadows_with(
                &self.doc.editor,
                node,
                doc::Active::light(),
                &library,
                &theme,
            )
        } else {
            client::shadow::shadows_with(
                &self.doc.editor,
                node,
                doc::Active::light(),
                &library,
                &theme,
            )
        };
        if layers.is_empty() {
            return;
        }
        match part {
            ShadowPart::X => layers[0].offset[0] = value,
            ShadowPart::Y => layers[0].offset[1] = value,
            ShadowPart::Blur => layers[0].blur = value.max(0.0),
            ShadowPart::Spread => layers[0].spread = value,
        }
        let utility = client::shadow::utility(&layers, inset);
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// The shadow swatch's pick: the first layer's colour, alpha included.
    pub(crate) fn set_shadow_colour(&mut self, inset: bool, rgba: [f32; 4]) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let mut layers = if inset {
            client::shadow::inset_shadows_with(
                &self.doc.editor,
                node,
                doc::Active::light(),
                &library,
                &theme,
            )
        } else {
            client::shadow::shadows_with(
                &self.doc.editor,
                node,
                doc::Active::light(),
                &library,
                &theme,
            )
        };
        if layers.is_empty() {
            return;
        }
        layers[0].colour = rgba;
        let utility = client::shadow::utility(&layers, inset);
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// The Fill header's +: a gradient from the current fill out to
    /// transparent, which paints as exactly what was there fading away,
    /// so the press is visible but never jarring.
    pub(crate) fn add_gradient(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        if client::gradient::gradient_with(
            &self.doc.editor,
            node,
            doc::Active::light(),
            &library,
            &theme,
        )
        .is_some()
        {
            // One image layer per node (the parity table owns stacking);
            // a second press must not scramble the first gradient.
            return;
        }
        let fill = client::paint::fill_with(
            &self.doc.editor,
            node,
            doc::Active::light(),
            &library,
            &theme,
        );
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let from = format!(
            "from-[#{:02X}{:02X}{:02X}]",
            byte(fill[0]),
            byte(fill[1]),
            byte(fill[2]),
        );
        self.rewrite_selection(&["bg-linear-to-b", from.as_str(), "to-transparent"]);
    }

    /// The gradient row's minus: every gradient family, every variant,
    /// and the layer blend with them.
    pub(crate) fn remove_gradient(&mut self) {
        self.strip_selection_everywhere(&[
            "bg-linear-to-",
            "bg-linear-",
            "bg-conic-",
            "bg-conic",
            "bg-radial",
            "from-",
            "via-",
            "to-",
            "bg-blend-",
        ]);
    }

    /// The Blend row under the gradient: `bg-blend-*`, Normal as absence.
    pub(crate) fn choose_layer_blend(&mut self, choice: &str) {
        if choice == "normal" {
            self.strip_selection_everywhere(&["bg-blend-"]);
        } else {
            let utility = format!("bg-blend-{choice}");
            self.rewrite_selection(&[utility.as_str()]);
        }
    }

    /// The gradient editor's kind switch: the stops survive, the shape
    /// swaps. Linear keeps or gains a direction; radial drops the angle it
    /// cannot have.
    pub(crate) fn choose_gradient_kind(&mut self, choice: &str) {
        let families: &[&str] = &[
            "bg-linear-to-",
            "bg-linear-",
            "bg-conic-",
            "bg-conic",
            "bg-radial",
        ];
        let utility = match choice {
            "linear" => "bg-linear-to-b",
            "radial" => "bg-radial",
            "conic" => "bg-conic",
            _ => return,
        };
        self.restrip_then(families, &[utility]);
    }

    /// The angle field: linear gets `bg-linear-N`, conic `bg-conic-N`,
    /// radial has no angle and refuses quietly.
    pub(crate) fn set_gradient_angle(&mut self, degrees: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let Some(gradient) = client::gradient::gradient_with(
            &self.doc.editor,
            node,
            doc::Active::light(),
            &library,
            &theme,
        ) else {
            return;
        };
        let degrees = degrees.rem_euclid(360.0).round();
        let utility = match gradient.kind {
            client::gradient::Kind::Linear { .. } | client::gradient::Kind::LinearCorner(_) => {
                format!("bg-linear-{degrees}")
            }
            client::gradient::Kind::Conic { .. } => format!("bg-conic-{degrees}"),
            client::gradient::Kind::Radial => return,
        };
        self.restrip_then(
            &["bg-linear-to-", "bg-linear-", "bg-conic-", "bg-conic"],
            &[utility.as_str()],
        );
    }

    /// One stop's position, as the percent class the subset carries.
    pub(crate) fn set_stop_position(&mut self, stop: usize, percent: f32) {
        let stem = match stop {
            0 => "from",
            1 => "via",
            _ => "to",
        };
        let percent = percent.clamp(0.0, 100.0).round();
        let utility = format!("{stem}-{percent}%");
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// One stop's colour, from the picker.
    pub(crate) fn set_stop_colour(&mut self, stop: usize, hex: &str) {
        let stem = match stop {
            0 => "from",
            1 => "via",
            _ => "to",
        };
        let utility = format!("{stem}-[#{hex}]");
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// The image Fit well (0045): one of D-31's four words onto the class
    /// vocabulary. Fill is `object-cover`, Fit is `object-contain`, Crop is
    /// `object-none` with the 9-position grid, Tile is `bg-repeat` over the
    /// natural size.
    ///
    /// Every choice but Crop also clears the crop position: leaving Crop
    /// discards the region it chose, the way Figma's own switch does. The
    /// strip list carries the `bg-cover`/`bg-contain` spellings too, so a
    /// fill `place_image` wrote switches cleanly.
    pub(crate) fn choose_image_fit(&mut self, choice: &str) {
        /// Every fit serialisation, the repeat switch, and the position.
        const ALL: &[&str] = &[
            "object-",
            "bg-cover",
            "bg-contain",
            "bg-center",
            "bg-repeat",
            "bg-no-repeat",
        ];
        /// The same, minus the position grid's family.
        const FIT: &[&str] = &[
            "object-contain",
            "object-cover",
            "object-fill",
            "object-none",
            "object-scale-down",
            "bg-cover",
            "bg-contain",
            "bg-repeat",
            "bg-no-repeat",
        ];
        match choice {
            "fill" => self.restrip_then(ALL, &["object-cover"]),
            "fit" => self.restrip_then(ALL, &["object-contain"]),
            "crop" => self.restrip_then(FIT, &["object-none"]),
            // Natural-size copies: a tile scaled to cover would be one copy.
            "tile" => self.restrip_then(ALL, &["object-none", "bg-repeat"]),
            _ => {}
        }
    }

    /// One press on the Crop grid: the v4 position spelling
    /// (`object-top-left`, vertical first). The stem is one conflict group,
    /// so the write replaces whichever position stood.
    pub(crate) fn set_image_position(&mut self, keyword: &str) {
        const POSITIONS: [&str; 9] = [
            "top-left",
            "top",
            "top-right",
            "left",
            "center",
            "right",
            "bottom-left",
            "bottom",
            "bottom-right",
        ];
        if !POSITIONS.contains(&keyword) {
            return;
        }
        let utility = format!("object-{keyword}");
        self.rewrite_selection(&[utility.as_str()]);
    }

    /// The image row's minus: the url, every fit spelling, the position and
    /// the repeat switch go, in every variant, like every remove.
    pub(crate) fn remove_image(&mut self) {
        self.strip_selection_everywhere(&[
            "bg-[url(",
            "object-",
            "bg-cover",
            "bg-contain",
            "bg-center",
            "bg-repeat",
            "bg-no-repeat",
        ]);
        self.image_open = false;
    }

    /// Strip families in every variant, then merge utilities in: the kind
    /// and angle writes replace across the whole shape family, which the
    /// single-group merge cannot do alone.
    fn restrip_then(&mut self, families: &[&str], utilities: &[&str]) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        let stripped = crate::picker::drop_family_everywhere(current, families);
        let theme = crate::document::theme(&self.doc.editor);
        let (classes, _) = doc::class::parse(&stripped, &theme);
        let value = doc::layout::apply(&classes, utilities, &theme).text();
        self.set_selection_class(node, value);
    }

    /// One merge-respecting write on the selection.
    fn rewrite_selection(&mut self, utilities: &[&str]) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let value = client::layout::rewrite(&self.doc.editor, node, utilities, &theme);
        self.set_selection_class(node, value);
    }

    /// Family removal across variants, like every remove.
    fn strip_selection_everywhere(&mut self, families: &[&str]) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        let value = crate::picker::drop_family_everywhere(current, families);
        if value == current {
            return;
        }
        self.set_selection_class(node, value);
    }

    fn set_selection_class(&mut self, node: crdt::NodeId, value: String) {
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.into(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}
