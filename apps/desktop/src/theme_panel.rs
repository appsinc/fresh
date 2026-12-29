//! The Theme panel's state: which variable is open, and the edits to it.
//!
//! D-27. The view is `screens::theme_panel`; this file is everything a key or
//! a press changes. The theme is a node (0036), so every write here is a
//! command like any other edit: undo, sync and MCP stay one path.

use doc::theme::Namespace;

use crate::State;

/// The four namespaces the panel lists, with what a new variable of each
/// starts as.
///
/// **A subset on purpose.** The theme can carry sixteen namespaces; these are
/// the four D-27 draws, which are the four a designer edits. The rest still
/// round-trip through the document untouched.
pub(crate) const SECTIONS: [(Namespace, &str, &str); 4] = [
    (Namespace::Color, "COLORS", "#808080"),
    (Namespace::Spacing, "SPACING", "8px"),
    (Namespace::Text, "TYPOGRAPHY", "14px"),
    (Namespace::Breakpoint, "BREAKPOINTS", "768px"),
];

impl State {
    /// Open a variable's editor, seeding the fields with what is there.
    pub(crate) fn open_token(&mut self, ns: Namespace, token: &str) {
        let value = crate::document::theme(&self.doc.editor)
            .get(ns, token)
            .unwrap_or_default()
            .to_owned();
        self.token_name.text = token.to_owned();
        self.token_value.text = value;
        // Selected, not just filled, like every rename in this app: typing
        // replaces, clicking edits.
        let end = self.token_name.text.len();
        self.token_name.set_selection(0, end);
        self.token_name.focused = true;
        // Focus is a `Tx` request, not a flag: see `picker::open_picker`.
        self.focus_field = Some("tok-name");
        self.token_open = Some((ns, token.to_owned()));
    }

    /// Keep what was typed: the value, and the name if it moved.
    pub(crate) fn commit_token(&mut self) {
        let Some((ns, token)) = self.token_open.take() else {
            return;
        };
        self.focus_field = None;
        self.token_name.focused = false;
        self.token_value.focused = false;

        let value = self.token_value.text.trim().to_owned();
        if !value.is_empty()
            && Some(value.as_str()) != crate::document::theme(&self.doc.editor).get(ns, &token)
            && let Some(command) = client::theme::set(&self.doc.editor, ns, &token, &value)
            && let Ok(applied) = self.doc.run(command)
        {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }

        let name = self.token_name.text.trim().to_owned();
        if name != token
            && let Some(commands) = client::theme::rename(&self.doc.editor, ns, &token, &name)
        {
            for command in commands {
                if let Ok(applied) = self.doc.run(command) {
                    self.agent.record(&applied.ops);
                }
            }
            self.edits += 1;
        }
    }

    /// Close the editor and change nothing.
    pub(crate) fn cancel_token(&mut self) {
        self.token_open = None;
        self.focus_field = None;
        self.token_name.focused = false;
        self.token_value.focused = false;
    }

    /// Add a variable to a namespace, and open it for naming.
    ///
    /// In dark mode a new colour gets the `-dark` suffix, because that is the
    /// set the panel is showing and the set the canvas is resolving against.
    pub(crate) fn add_token(&mut self, ns: Namespace, seed_value: &str) {
        let theme = crate::document::theme(&self.doc.editor);
        let suffix = if ns == Namespace::Color && self.mode_dark {
            "-dark"
        } else {
            ""
        };
        let mut name = format!("new{suffix}");
        let mut counter = 2;
        while theme.get(ns, &name).is_some() {
            name = format!("new-{counter}{suffix}");
            counter += 1;
        }
        let Some(command) = client::theme::set(&self.doc.editor, ns, &name, seed_value) else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
            self.open_token(ns, &name);
        }
    }

    /// Delete the variable whose editor is open.
    pub(crate) fn remove_token(&mut self) {
        let Some((ns, token)) = self.token_open.take() else {
            return;
        };
        self.focus_field = None;
        self.token_name.focused = false;
        self.token_value.focused = false;
        if let Some(command) = client::theme::remove(&self.doc.editor, ns, &token)
            && let Ok(applied) = self.doc.run(command)
        {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Show the other mode's variables, and repaint the canvas in it.
    pub(crate) fn set_mode(&mut self, dark: bool) {
        if self.mode_dark != dark {
            self.mode_dark = dark;
            self.token_open = None;
            self.edits += 1;
        }
    }

    /// How many layers reference a variable, across the whole document.
    ///
    /// **A heuristic, counted the way a person would check**: a utility whose
    /// value segment is the token, after any variants. `bg-brand` references
    /// `brand`; so does `dark:bg-brand`. It can overcount a token whose name
    /// is the tail of another's (`brand` in `on-brand`), which is the price
    /// of not parsing every class list on every frame.
    #[must_use]
    pub(crate) fn token_usages(&self, ns: Namespace, token: &str) -> usize {
        // Through the stem table, the same check `client::theme::rename`
        // rewrites by: a suffix match would count `bg-page` as a use of an
        // `age` token, and whatever this counts is what a rename moves.
        let references = |class: &str| {
            class.split_whitespace().any(|part| {
                part.rsplit(':')
                    .next()
                    .is_some_and(|utility| doc::theme::refers(utility, ns, token))
            })
        };
        self.doc
            .editor
            .document()
            .nodes()
            .iter()
            .filter(|node| {
                let doc = self.doc.editor.document();
                // A layer's own class, or a component's source: the seed's
                // Button reaches `brand` through its `cva()` table, and a
                // count that missed that said the brand colour was unused.
                doc.get(**node, client::layout::CLASS)
                    .is_some_and(references)
                    || doc
                        .get(**node, client::component::SOURCE)
                        .is_some_and(references)
            })
            .count()
    }
}
