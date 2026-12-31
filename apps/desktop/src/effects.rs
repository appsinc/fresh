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
