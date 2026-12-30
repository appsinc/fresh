//! D-54 — the command palette: actions, components and frames, one search.
//!
//! The artboard sections the results: ACTIONS from the same tables the
//! menus print (`keys::Edit`), COMPONENTS from the document's library,
//! FRAMES from the page. No command exists only here: the palette is a
//! faster way to reach what the product already offers, which is what
//! keeps it honest when the tables grow.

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
            Self::ExportFrames => "Export frames\u{2026}",
        }
    }

    /// The keycap hint the row prints, when the command has a chord.
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Edit(edit) => edit.chord(),
            Self::CopyJsx | Self::ExportSelection => "",
            Self::ExportFrames => "\u{21e7}\u{2318}E",
        }
    }
}

/// Anything the lit row can be — the flattened order the artboard draws:
/// actions, then components, then frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PaletteHit {
    Command(PaletteCommand),
    Component(String),
    Frame(crdt::NodeId),
}

impl State {
    /// Open with an empty query and the keyboard in the field.
    pub(crate) fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_field.text.clear();
        self.palette_field.focused = true;
        self.palette_index = 0;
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

    /// The actions the query currently matches, in table order.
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

    /// The COMPONENTS section: each library component with its variant
    /// count, the number the artboard's hint prints.
    #[must_use]
    pub(crate) fn palette_components(&self) -> Vec<(String, usize)> {
        if self.place != Place::Editor {
            return Vec::new();
        }
        let query = self.palette_field.text.trim().to_lowercase();
        let library = client::component::library(&self.doc.editor);
        client::component::names(&self.doc.editor)
            .into_iter()
            .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
            .map(|name| {
                let variants = library
                    .get(&name)
                    .and_then(client::component::table)
                    .map_or(1, |cva| {
                        cva.variants
                            .values()
                            .map(|values| values.len().max(1))
                            .product()
                    });
                (name, variants)
            })
            .collect()
    }

    /// The FRAMES section: the page's top-level frames, with the path the
    /// artboard's hint prints — file / page.
    #[must_use]
    pub(crate) fn palette_frames(&self) -> Vec<(crdt::NodeId, String, String)> {
        if self.place != Place::Editor {
            return Vec::new();
        }
        let query = self.palette_field.text.trim().to_lowercase();
        let file = self
            .file
            .as_ref()
            .map_or_else(|| "This file".to_owned(), |f| f.name.clone());
        let page = self
            .active_page()
            .map(|node| client::page::name_of(&self.doc.editor, node));
        let path = match page {
            Some(page) => format!("{file} / {page}"),
            None => file,
        };
        client::tree::rows(&self.doc.editor)
            .into_iter()
            .filter(|row| row.depth == 0 && row.kind == client::tree::Kind::Frame)
            .filter(|row| query.is_empty() || row.label.to_lowercase().contains(&query))
            .map(|row| (row.node, row.label, path.clone()))
            .collect()
    }

    /// How many rows the three sections hold — the footer's count.
    #[must_use]
    pub(crate) fn palette_total(&self) -> usize {
        self.palette_commands().len()
            + self.palette_components().len()
            + self.palette_frames().len()
    }

    /// The row at a flattened index, in drawn order.
    #[must_use]
    pub(crate) fn palette_nth(&self, index: usize) -> Option<PaletteHit> {
        let commands = self.palette_commands();
        if let Some(command) = commands.get(index) {
            return Some(PaletteHit::Command(*command));
        }
        let index = index - commands.len();
        let components = self.palette_components();
        if let Some((name, _)) = components.get(index) {
            return Some(PaletteHit::Component(name.clone()));
        }
        let index = index - components.len();
        self.palette_frames()
            .get(index)
            .map(|(node, _, _)| PaletteHit::Frame(*node))
    }

    /// Move the lit row. The footer promises arrows, so arrows work.
    pub(crate) fn palette_move(&mut self, down: bool) {
        let total = self.palette_total();
        if total == 0 {
            return;
        }
        self.palette_index = if down {
            (self.palette_index + 1).min(total - 1)
        } else {
            self.palette_index.saturating_sub(1)
        };
        self.edits += 1;
    }

    /// Run one row and put the palette away.
    pub(crate) fn run_palette_hit(&mut self, hit: &PaletteHit, tx: &mut Tx) {
        self.close_palette();
        match hit {
            PaletteHit::Command(command) => match command {
                PaletteCommand::Edit(edit) => crate::input::run_edit(self, *edit),
                PaletteCommand::CopyJsx => self.copy_jsx(tx),
                PaletteCommand::ExportSelection => self.export_selection(tx),
                PaletteCommand::ExportFrames => self.open_export(),
            },
            PaletteHit::Component(name) => self.place_component(name),
            PaletteHit::Frame(node) => {
                self.doc.editor.selection_mut().select(*node);
                self.edits += 1;
            }
        }
    }

    /// What Enter runs, or `None` for a dismissal.
    ///
    /// **An empty query runs nothing.** The table's first row is Undo, and
    /// `\u{2318}K Enter` quietly undoing somebody's last edit is a trap, not a
    /// shortcut. Enter on nothing typed is a dismissal. Split from the
    /// runner so the rule is testable without a live `Tx`.
    #[must_use]
    pub(crate) fn palette_enter_target(&self) -> Option<PaletteHit> {
        if self.palette_field.text.trim().is_empty() {
            return None;
        }
        self.palette_nth(self.palette_index)
            .or_else(|| self.palette_nth(0))
    }

    /// Run whatever is lit — Enter's meaning.
    pub(crate) fn run_palette_first(&mut self, tx: &mut Tx) {
        match self.palette_enter_target() {
            Some(hit) => self.run_palette_hit(&hit, tx),
            None => self.close_palette(),
        }
    }
}

impl State {
    /// Open quick insert: the component browser (D-55).
    pub(crate) fn open_insert(&mut self) {
        self.insert_open = true;
        self.palette_field.text.clear();
        self.palette_field.focused = true;
        self.palette_index = 0;
        self.focus_field = Some("palette-shell");
        self.edits += 1;
    }

    pub(crate) fn close_insert(&mut self) {
        self.insert_open = false;
        self.palette_field.focused = false;
        self.focus_field = None;
        self.edits += 1;
    }

    /// The cards the query matches: the library, with variant counts.
    ///
    /// Components only, as the artboard draws it: the frame and text tools
    /// live on the toolbar and its keys, not in a browser of components.
    #[must_use]
    pub(crate) fn insert_items(&self) -> Vec<(String, usize)> {
        self.palette_components()
    }

    /// Place one card and put the browser away.
    pub(crate) fn run_insert(&mut self, name: &str) {
        self.close_insert();
        self.place_component(name);
    }

    /// What Enter inserts: the lit card, once something is typed — the
    /// same rule the palette keeps, for predictability.
    #[must_use]
    pub(crate) fn insert_enter_target(&self) -> Option<String> {
        if self.palette_field.text.trim().is_empty() {
            return None;
        }
        let items = self.insert_items();
        items
            .get(self.palette_index)
            .or_else(|| items.first())
            .map(|(name, _)| name.clone())
    }
}
