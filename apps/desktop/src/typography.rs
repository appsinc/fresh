//! Typography edits: D-30's writes, each one class utility.
//!
//! Every edit here is a `Command::Set` on `class`, through
//! `client::layout::rewrite`, so the merge semantics are `doc`'s: a weight
//! replaces a weight and leaves the family alone, which is exactly the split
//! `conflict::group_of_with` exists for.

use crate::State;

/// The weight steps D-30 offers, as `(utility value, label)`.
///
/// The four the themes seed and `crates/typeset` can actually draw — Inter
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
/// The labels come from the document's theme at draw time — the panel shows
/// what `--text-xl` *is*, not what Tailwind's default says it should be.
pub(crate) const SIZES: [&str; 8] = ["xs", "sm", "base", "lg", "xl", "2xl", "3xl", "4xl"];

impl State {
    /// Write one typography utility on the selected text node.
    pub(crate) fn set_type(&mut self, utility: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let value = client::layout::rewrite(&self.doc.editor, node, &[utility], &theme);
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
