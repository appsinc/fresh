//! Typography edits: D-30's and D-18's writes, each through one seam.
//!
//! Every edit here is a `Command::Set` on `class`, through
//! `client::layout::rewrite` or `reshape`, so the merge semantics are `doc`'s:
//! a weight replaces a weight and leaves the family alone, which is exactly
//! the split `conflict::group_of_with` exists for.

use crate::State;

/// The weight steps D-30 offers, as `(utility value, label)`.
///
/// The four the themes seed and `crates/typeset` can actually draw: Inter
/// Regular, Medium and SemiBold, with Bold falling back to SemiBold's face.
pub(crate) const WEIGHTS: [(&str, &str); 4] = [
    ("normal", "Regular"),
    ("medium", "Medium"),
    ("semibold", "Semi Bold"),
    ("bold", "Bold"),
];

/// The families, `(utility value, label)`. The two faces the app ships.
pub(crate) const FAMILIES: [(&str, &str); 2] = [("sans", "Inter"), ("mono", "JetBrains Mono")];

/// The size steps, `(utility value, px at the seeded scale)`.
///
/// The labels come from the document's theme at draw time: the panel shows
/// what `--text-xl` *is*, not what Tailwind's default says it should be.
pub(crate) const SIZES: [&str; 8] = ["xs", "sm", "base", "lg", "xl", "2xl", "3xl", "4xl"];

/// The resize dropdown's choices, the documented model (0044):
/// Auto width hugs both axes and breaks only where typed; Auto height wraps
/// to a fixed width; Fixed pins both and hands overflow to the truncate
/// controls.
pub(crate) const RESIZE: [(&str, &str); 3] = [
    ("auto-w", "Auto width"),
    ("auto-h", "Auto height"),
    ("fixed", "Fixed"),
];

/// The truncate dropdown's choices. Each one renders; nothing is offered
/// that the canvas would silently ignore.
pub(crate) const TRUNCATE: [(&str, &str); 4] = [
    ("none", "None"),
    ("truncate", "Truncate"),
    ("clamp-2", "Clamp 2 lines"),
    ("clamp-3", "Clamp 3 lines"),
];

/// The figure variants, `(utility, label)`, plus the default that is the
/// absence of all four.
pub(crate) const FIGURES: [(&str, &str); 5] = [
    ("default", "Default"),
    ("tabular-nums", "Tabular"),
    ("proportional-nums", "Proportional"),
    ("lining-nums", "Lining"),
    ("oldstyle-nums", "Old style"),
];

impl State {
    /// Write one typography utility on the selected text node.
    pub(crate) fn set_type(&mut self, utility: &str) {
        self.set_type_many(&[], &[utility]);
    }

    /// Strip whole families, then merge utilities in: one undo step, one op
    /// for the agent log, however many classes the control moves.
    pub(crate) fn set_type_many(&mut self, drop: &[&str], add: &[&str]) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let value = client::layout::reshape(&self.doc.editor, node, drop, add, &theme);
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Apply a named text style: the `--text-*` token, plus its same-named
    /// `--leading-*`, `--tracking-*` and `--font-*` companions where the
    /// theme defines them. **The tokens are the styles** (0036): there is no
    /// parallel style store, and detaching is simply editing any field
    /// afterwards.
    pub(crate) fn apply_text_style(&mut self, token: &str) {
        use doc::theme::Namespace;
        let theme = crate::document::theme(&self.doc.editor);
        let mut adds = vec![format!("text-{token}")];
        for (ns, stem) in [
            (Namespace::Leading, "leading"),
            (Namespace::Tracking, "tracking"),
            (Namespace::Font, "font"),
        ] {
            if theme.get(ns, token).is_some() {
                adds.push(format!("{stem}-{token}"));
            }
        }
        let refs: Vec<&str> = adds.iter().map(String::as_str).collect();
        self.set_type_many(&[], &refs);
    }

    /// One pick from the resize dropdown, writing the documented model
    /// exactly: Auto width is `whitespace-nowrap` with no `w-`/`h-`; Auto
    /// height freezes the solved width and drops the height; Fixed freezes
    /// both. `whitespace-nowrap` goes the moment a width is fixed, because
    /// wrap-to-width is what a fixed width means.
    pub(crate) fn choose_text_resize(&mut self, choice: &str) {
        use doc::layout::{Dim, Sizing};
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let parent = client::layout::parent_axis(&self.doc.editor, node, &theme);
        let solved = crate::position::solved_size(&self.doc.editor, node);
        match choice {
            "auto-w" => {
                self.set_type_many(&["w-", "h-", "whitespace-"], &["whitespace-nowrap"]);
            }
            "auto-h" => {
                let Some((w, _)) = solved else { return };
                let w = doc::layout::sizing_utility(
                    Dim::Width,
                    Sizing::Fixed(w.round()),
                    parent,
                    &theme,
                );
                self.set_type_many(&["h-", "whitespace-"], &[w.as_str()]);
            }
            "fixed" => {
                let Some((w, h)) = solved else { return };
                let w = doc::layout::sizing_utility(
                    Dim::Width,
                    Sizing::Fixed(w.round()),
                    parent,
                    &theme,
                );
                let h = doc::layout::sizing_utility(
                    Dim::Height,
                    Sizing::Fixed(h.round()),
                    parent,
                    &theme,
                );
                self.set_type_many(&["whitespace-"], &[w.as_str(), h.as_str()]);
            }
            _ => {}
        }
    }

    /// One pick from the truncate dropdown. `truncate` and `line-clamp-*`
    /// retire each other: the two spell different CSS and a node carrying
    /// both would be lying about one of them.
    pub(crate) fn choose_truncate(&mut self, choice: &str) {
        match choice {
            "none" => self.set_type_many(&["truncate", "line-clamp-"], &[]),
            "truncate" => self.set_type_many(&["line-clamp-"], &["truncate"]),
            "clamp-2" => self.set_type_many(&["truncate"], &["line-clamp-2"]),
            "clamp-3" => self.set_type_many(&["truncate"], &["line-clamp-3"]),
            _ => {}
        }
    }

    /// One pick from the List cells (0045): None is the absence of the whole
    /// family, position included; Bulleted and Numbered replace each other
    /// through the `list-style` conflict group and leave `list-inside` /
    /// `list-outside` standing, so switching the marker keeps the position.
    pub(crate) fn choose_list(&mut self, choice: &str) {
        match choice {
            "none" => self.set_type_many(&["list-"], &[]),
            "disc" => self.set_type("list-disc"),
            "decimal" => self.set_type("list-decimal"),
            _ => {}
        }
    }

    /// One pick from the figures dropdown. Default is the absence of all
    /// four keywords, never a fifth class.
    pub(crate) fn choose_figures(&mut self, choice: &str) {
        const ALL: [&str; 4] = [
            "tabular-nums",
            "proportional-nums",
            "lining-nums",
            "oldstyle-nums",
        ];
        if choice == "default" {
            self.set_type_many(&ALL, &[]);
        } else if ALL.contains(&choice) {
            self.set_type_many(&ALL, &[choice]);
        }
    }

    /// The selected node's resolved run, for the panel's current values.
    #[must_use]
    pub(crate) fn selected_text_run(&self) -> Option<client::layout::TextRun> {
        let node = self.doc.editor.selection().key()?;
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        client::layout::text_of(
            &self.doc.editor,
            node,
            self.selection_active(),
            &library,
            &theme,
        )
    }
}
