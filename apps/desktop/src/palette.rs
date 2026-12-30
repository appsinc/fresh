//! D-54 — the command palette: every command, one keystroke away.
//!
//! The rows are the same tables the menus and the cheat sheet print
//! (`keys::Edit`), plus the two commands that live outside them. No command
//! exists only here: the palette is a faster way to reach what the menus
//! already offer, which is what keeps it honest when the tables grow.

use rune::Tx;

use crate::{Place, State, keys};

/// One row the palette can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteCommand {
    /// An editor command from the table the menus print.
    Edit(keys::Edit),
    /// The selection's source onto the clipboard (D-37).
    CopyJsx,
    /// The selection to a PNG on disk (D-34).
    ExportSelection,
    /// Every frame on the page to a folder (D-56).
    ExportFrames,
}

impl PaletteCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Edit(edit) => edit.label(),
            Self::CopyJsx => "Copy as JSX",
            Self::ExportSelection => "Export selection",
            Self::ExportFrames => "Export frames…",
        }
    }

    /// The keycap hint the row prints, when the command has a chord.
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Edit(edit) => edit.chord(),
            Self::CopyJsx | Self::ExportSelection => "",
            Self::ExportFrames => "⇧⌘E",
        }
    }
}

impl State {
    /// Open with an empty query and the keyboard in the field.
    pub(crate) fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_field.text.clear();
        self.palette_field.focused = true;
        // Focus is a `Tx` request, not a flag: see `picker::open_picker`.
        self.focus_field = Some("palette-shell");
        self.edits += 1;
    }

    pub(crate) fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_field.focused = false;
        self.focus_field = None;
        self.edits += 1;
    }

    /// The rows the query currently matches, in table order.
    ///
    /// Editor commands only in the editor: on the dashboard the document
    /// behind them is not on screen, and a palette that ran `Delete` against
    /// a canvas you cannot see would be an accident generator.
    #[must_use]
    pub(crate) fn palette_commands(&self) -> Vec<PaletteCommand> {
        if self.place != Place::Editor {
            return Vec::new();
        }
        let query = self.palette_field.text.trim().to_lowercase();
        let mut out: Vec<PaletteCommand> = keys::Edit::ALL
            .iter()
            .map(|edit| PaletteCommand::Edit(*edit))
            .collect();
        out.push(PaletteCommand::CopyJsx);
        out.push(PaletteCommand::ExportSelection);
        out.push(PaletteCommand::ExportFrames);
        if query.is_empty() {
            return out;
        }
        out.retain(|command| command.label().to_lowercase().contains(&query));
        out
    }

    /// Run one row and put the palette away.
    pub(crate) fn run_palette(&mut self, command: PaletteCommand, tx: &mut Tx) {
        self.close_palette();
        match command {
            PaletteCommand::Edit(edit) => crate::input::run_edit(self, edit),
            PaletteCommand::CopyJsx => {
                if let Some(node) = self.doc.editor.selection().key() {
                    tx.copy(client::component::jsx_of(&self.doc.editor, node));
                    self.copied = Some(("jsx".to_owned(), self.clock));
                }
            }
            PaletteCommand::ExportSelection => self.export_selection(tx),
            PaletteCommand::ExportFrames => self.open_export(),
        }
    }

    /// What Enter runs, or `None` for a dismissal.
    ///
    /// **An empty query runs nothing.** The table's first row is Undo, and
    /// `⌘K Enter` quietly undoing somebody's last edit is a trap, not a
    /// shortcut. Enter on nothing typed is a dismissal. Split from the
    /// runner so the rule is testable without a live `Tx`.
    #[must_use]
    pub(crate) fn palette_enter_target(&self) -> Option<PaletteCommand> {
        if self.palette_field.text.trim().is_empty() {
            return None;
        }
        self.palette_commands().first().copied()
    }

    /// Run whatever the query matches first — the lit row, Enter's meaning.
    pub(crate) fn run_palette_first(&mut self, tx: &mut Tx) {
        match self.palette_enter_target() {
            Some(command) => self.run_palette(command, tx),
            None => self.close_palette(),
        }
    }
}

/// One row quick insert can place (D-55).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InsertItem {
    /// An instance of a library component, by name.
    Component(String),
    /// Arm the frame tool — the hint the row prints is the tool's own key.
    FrameTool,
    /// Arm the text tool.
    TextTool,
}

impl InsertItem {
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Component(name) => name,
            Self::FrameTool => "Frame",
            Self::TextTool => "Text",
        }
    }

    pub(crate) const fn hint(&self) -> &'static str {
        match self {
            Self::Component(_) => "Component",
            Self::FrameTool => "F",
            Self::TextTool => "T",
        }
    }
}

impl State {
    /// Open quick insert: the same card, a different table.
    pub(crate) fn open_insert(&mut self) {
        self.insert_open = true;
        self.palette_field.text.clear();
        self.palette_field.focused = true;
        self.focus_field = Some("palette-shell");
        self.edits += 1;
    }

    pub(crate) fn close_insert(&mut self) {
        self.insert_open = false;
        self.palette_field.focused = false;
        self.focus_field = None;
        self.edits += 1;
    }

    /// The rows the query matches: the library first, then the two tools.
    #[must_use]
    pub(crate) fn insert_items(&self) -> Vec<InsertItem> {
        if self.place != Place::Editor {
            return Vec::new();
        }
        let query = self.palette_field.text.trim().to_lowercase();
        let mut out: Vec<InsertItem> = client::component::names(&self.doc.editor)
            .into_iter()
            .map(InsertItem::Component)
            .collect();
        out.push(InsertItem::FrameTool);
        out.push(InsertItem::TextTool);
        if query.is_empty() {
            return out;
        }
        out.retain(|item| item.label().to_lowercase().contains(&query));
        out
    }

    /// Place one row and put the card away.
    pub(crate) fn run_insert(&mut self, item: &InsertItem) {
        self.close_insert();
        match item {
            InsertItem::Component(name) => self.place_component(name),
            InsertItem::FrameTool => self.choose_tool(crate::tools::Tool::Frame),
            InsertItem::TextTool => self.choose_tool(crate::tools::Tool::Text),
        }
    }

    /// What Enter inserts. Unlike the command palette, an empty query still
    /// has a safe answer — placing the first component is constructive and
    /// undoable, not an Undo fired blind — but the same rule is kept for
    /// predictability: Enter means the row you can see lit.
    #[must_use]
    pub(crate) fn insert_enter_target(&self) -> Option<InsertItem> {
        if self.palette_field.text.trim().is_empty() {
            return None;
        }
        self.insert_items().first().cloned()
    }
}
