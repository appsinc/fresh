//! The dashboard's keyboard, as a table.
//!
//! # Why a table and not a `match` in the handler
//!
//! A menu item has to print the key that runs it — that is how somebody coming
//! from Figma learns ours — and a `match` arm cannot be printed. So the
//! binding, the label and the keycap live in one place and both the handler and
//! the menus read it. A shortcut can no longer disagree with the menu that
//! advertises it, because there is only one of each.
//!
//! It also makes the rule testable. `every_action_has_a_binding_and_a_label`
//! walks [`Action::ALL`] and fails when something is added without both, which
//! is the only way to keep D-088's "no dead control" true of a keyboard: a key
//! that does nothing is a dead control nobody can even see to report.
//!
//! # What is deliberately not here
//!
//! `⌘D` duplicate and `⌘A` select-all. Both are muscle memory for our users and
//! both are missing on purpose: there is no endpoint that copies a document,
//! and `State::selection` holds one id. Binding either to a no-op would be
//! worse than leaving it unbound, because a key that does nothing reads as a
//! broken feature rather than an absent one. They are recorded in the todo.

use rune::{Key, KeyEvent};

/// One thing the dashboard's keyboard can do.
///
/// Ordered as the menus group them: making, then acting on a selection, then
/// moving around, then the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    NewFile,
    NewProject,
    Open,
    Rename,
    Delete,
    Search,
    GridView,
    ListView,
    Settings,
    Refresh,
    /// The keyboard reference itself.
    Shortcuts,
}

impl Action {
    /// Every action, for the tests that keep this table honest.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 11] = [
        Self::NewFile,
        Self::NewProject,
        Self::Open,
        Self::Rename,
        Self::Delete,
        Self::Search,
        Self::GridView,
        Self::ListView,
        Self::Settings,
        Self::Refresh,
        Self::Shortcuts,
    ];

    /// What a menu calls it.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::NewFile => "New file",
            Self::NewProject => "New project",
            Self::Open => "Open",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
            Self::Search => "Search",
            Self::GridView => "Grid view",
            Self::ListView => "List view",
            Self::Settings => "Settings",
            Self::Refresh => "Refresh",
            Self::Shortcuts => "Keyboard shortcuts",
        }
    }

    /// The key, written the way a menu prints it.
    ///
    /// macOS glyphs because that is the only platform v1 ships (D-026); when
    /// Windows and Linux land in v1.1 this is the one place that changes.
    pub(crate) const fn keycap(self) -> &'static str {
        match self {
            Self::NewFile => "⌘N",
            Self::NewProject => "⇧⌘N",
            Self::Open => "⏎",
            Self::Rename => "F2",
            Self::Delete => "⌘⌫",
            Self::Search => "⌘F",
            Self::GridView => "⌘1",
            Self::ListView => "⌘2",
            Self::Settings => "⌘,",
            Self::Refresh => "⌘R",
            Self::Shortcuts => "⌘/",
        }
    }

    /// Whether this action needs something selected to mean anything.
    ///
    /// A menu asks so it can leave the item out rather than draw it dead.
    pub(crate) const fn needs_selection(self) -> bool {
        matches!(self, Self::Open | Self::Rename | Self::Delete)
    }
}

/// The key this event is, if it is one of ours.
///
/// Pure, and takes the whole [`KeyEvent`] rather than a [`Key`], because every
/// interesting binding here is a chord. Deliberately knows nothing about state:
/// whether an action can *run* is the caller's question, and keeping the two
/// apart is what lets the table be tested without a workspace.
pub(crate) fn binding(k: &KeyEvent) -> Option<Action> {
    // Shift first: `⇧⌘N` and `⌘N` differ only by it, and checking the plain
    // one first would swallow both.
    if k.is_command('n') {
        return Some(if k.mods.shift {
            Action::NewProject
        } else {
            Action::NewFile
        });
    }
    if k.is_command('f') {
        return Some(Action::Search);
    }
    if k.is_command('1') {
        return Some(Action::GridView);
    }
    if k.is_command('2') {
        return Some(Action::ListView);
    }
    if k.is_command(',') {
        return Some(Action::Settings);
    }
    if k.is_command('r') {
        return Some(Action::Refresh);
    }
    // `⌘/` is the shortcut reference, the one key a person presses *because*
    // they do not know the keys. Deliberately outside `Action`: it does not
    // belong in a menu, and the dialog lists it under "Everywhere" instead.
    if k.is_command('/') {
        return Some(Action::Shortcuts);
    }
    // `⌘⌫` is the Figma and Finder delete. Plain `⌫` is not bound: the
    // dashboard has no text field focused when a file is selected, but a
    // bare destructive key one slip away from `⌘⌫` is not worth the keystroke.
    if k.mods.cmd && matches!(k.key, Key::Backspace) {
        return Some(Action::Delete);
    }
    match &k.key {
        Key::Function(2) => Some(Action::Rename),
        Key::Enter if !k.mods.cmd => Some(Action::Open),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, binding};
    use rune::{Key, KeyEvent, Mods};

    fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn cmd() -> Mods {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    }

    /// A Cmd chord as Rune delivers one: `Key::Command`, not `Key::Text` with
    /// a modifier beside it. Getting this wrong makes every chord test pass
    /// against events the runtime never sends.
    fn chord(c: char, shift: bool) -> KeyEvent {
        let mut mods = cmd();
        mods.shift = shift;
        KeyEvent {
            key: Key::Command(c),
            mods,
        }
    }

    /// **The rule that keeps the keyboard honest.** Every action a menu can
    /// print has a label and a keycap, and no two actions share a keycap —
    /// two items advertising `⌘N` would mean one of them is a lie.
    #[test]
    fn every_action_has_a_label_and_a_unique_key() {
        let mut caps: Vec<&str> = Vec::new();
        for action in Action::ALL {
            assert!(!action.label().is_empty(), "{action:?} has no label");
            assert!(!action.keycap().is_empty(), "{action:?} has no keycap");
            caps.push(action.keycap());
        }
        let before = caps.len();
        caps.sort_unstable();
        caps.dedup();
        assert_eq!(before, caps.len(), "two actions advertise the same key");
    }

    /// Every action in the table is actually reachable from the keyboard.
    ///
    /// Without this an action could be added, printed in a menu with a keycap,
    /// and never fire — the menu would be teaching a key that does nothing.
    #[test]
    fn every_action_is_reachable() {
        let events = [
            chord('n', false),
            chord('n', true),
            press(Key::Enter, Mods::default()),
            press(Key::Function(2), Mods::default()),
            press(Key::Backspace, cmd()),
            chord('f', false),
            chord('1', false),
            chord('2', false),
            chord(',', false),
            chord('r', false),
            chord('/', false),
        ];
        let mut found: Vec<Action> = events.iter().filter_map(binding).collect();
        found.sort_unstable_by_key(|a| format!("{a:?}"));
        let mut all = Action::ALL.to_vec();
        all.sort_unstable_by_key(|a| format!("{a:?}"));
        assert_eq!(found, all, "an action in the table cannot be typed");
    }

    /// `⇧⌘N` is a different action from `⌘N`, not the same one with a modifier
    /// along for the ride.
    #[test]
    fn shift_makes_new_project_not_new_file() {
        assert_eq!(binding(&chord('n', false)), Some(Action::NewFile));
        assert_eq!(binding(&chord('n', true)), Some(Action::NewProject));
    }

    /// A bare `⌫` deletes nothing. One slip from `⌘⌫` is too close to a
    /// destructive action to bind.
    #[test]
    fn a_bare_backspace_is_not_delete() {
        assert_eq!(binding(&press(Key::Backspace, Mods::default())), None);
    }

    /// Keys the dashboard does not claim fall through to whatever does.
    #[test]
    fn an_unclaimed_key_is_nobodys() {
        assert_eq!(binding(&press(Key::Tab, Mods::default())), None);
        assert_eq!(binding(&chord('q', false)), None);
    }

    /// The property clipboard rides the copy letters with Alt (0046), and
    /// the plain chords still mean what they always did.
    #[test]
    fn alt_turns_copy_and_paste_into_the_property_clipboard() {
        use super::{Edit, editing};
        let alt_chord = |c: char| {
            let mut mods = cmd();
            mods.alt = true;
            KeyEvent {
                key: Key::Command(c),
                mods,
            }
        };
        assert_eq!(editing(&alt_chord('c')), Some(Edit::CopyProps));
        assert_eq!(editing(&alt_chord('v')), Some(Edit::PasteProps));
        assert_eq!(editing(&chord('c', false)), Some(Edit::Copy));
        assert_eq!(editing(&chord('v', false)), Some(Edit::Paste));
    }
}

/// What a chord does in the editor.
///
/// **A table, so the cheat sheet and the handler read the same thing.** The
/// dashboard already works this way, and for the same reason: a shortcut that
/// disagrees with the menu advertising it is worse than one nobody knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Copy,
    Paste,
    /// Figma's property clipboard: paint, effects and typography travel,
    /// layout and position stay (0046). See `copy_props.rs` for the exact
    /// family split.
    CopyProps,
    PasteProps,
    Duplicate,
    Group,
    Ungroup,
    Rename,
    Delete,
    MakeComponent,
    Detach,
    Find,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    ZoomFit,
    ToggleRail,
    /// Convert the selected absolute frame to auto layout, previewed first
    /// (`⇧A`, Figma's add-auto-layout chord; ours converts, 0047).
    AutoLayout,
    /// Show or hide every frame's layout grid overlay (`⌃G`, Figma's chord).
    ToggleLayoutGrids,
    /// Show or hide the pixel grid at high zoom (`⌘'`, Figma's chord).
    TogglePixelGrid,
    /// Show or hide the selected layer (`⌘⇧H`, Figma's chord).
    ToggleVisibility,
}

impl Edit {
    /// Every editor chord, in the order the cheat sheet lists them.
    pub(crate) const ALL: &'static [Self] = &[
        Self::Undo,
        Self::Redo,
        Self::Copy,
        Self::Paste,
        Self::CopyProps,
        Self::PasteProps,
        Self::Duplicate,
        Self::Delete,
        Self::Group,
        Self::Ungroup,
        Self::AutoLayout,
        Self::Rename,
        Self::MakeComponent,
        Self::Detach,
        Self::ToggleVisibility,
        Self::Find,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomActual,
        Self::ZoomFit,
        Self::ToggleRail,
        Self::ToggleLayoutGrids,
        Self::TogglePixelGrid,
    ];

    /// How the cheat sheet prints it.
    pub(crate) const fn chord(self) -> &'static str {
        match self {
            Self::Copy => "⌘C",
            Self::Paste => "⌘V",
            Self::CopyProps => "⌥⌘C",
            Self::PasteProps => "⌥⌘V",
            Self::Duplicate => "⌘D",
            Self::Group => "⌘G",
            Self::Ungroup => "⇧⌘G",
            Self::AutoLayout => "⇧A",
            Self::Rename => "⌘R",
            Self::MakeComponent => "⌥⌘K",
            Self::Detach => "⌥⌘B",
            Self::ToggleVisibility => "⇧⌘H",
            Self::Find => "⌘F",
            Self::Delete => "⌫",
            Self::Undo => "⌘Z",
            Self::Redo => "⇧⌘Z",
            Self::ZoomIn => "⌘+",
            Self::ZoomOut => "⌘-",
            Self::ZoomActual => "⌘0",
            Self::ZoomFit => "⌘1 / ⇧1",
            Self::ToggleRail => "⌘\\",
            Self::ToggleLayoutGrids => "⌃G",
            Self::TogglePixelGrid => "⌘'",
        }
    }

    /// The accelerator a native menu registers for it.
    ///
    /// **The same chord [`Self::chord`] prints**, spelled the way Rune parses
    /// it: `mod` is Command on macOS and Control elsewhere, which is what
    /// makes one table serve a menu bar on three platforms. A menu whose key
    /// equivalent disagreed with the handler would be the exact failure this
    /// table exists to prevent, one layer out.
    ///
    /// `None` where the chord is not an accelerator a menu bar can own:
    /// `⌫` has to stay a bare key, because a menu item holding it would eat
    /// every backspace in every text field in the app.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) const fn accelerator(self) -> Option<&'static str> {
        Some(match self {
            Self::Copy => "mod+c",
            Self::Paste => "mod+v",
            Self::CopyProps => "mod+alt+c",
            Self::PasteProps => "mod+alt+v",
            Self::Duplicate => "mod+d",
            Self::Group => "mod+g",
            Self::Ungroup => "mod+shift+g",
            Self::Rename => "mod+r",
            Self::MakeComponent => "mod+alt+k",
            Self::Detach => "mod+alt+b",
            Self::ToggleVisibility => "mod+shift+h",
            Self::Find => "mod+f",
            Self::Undo => "mod+z",
            Self::Redo => "mod+shift+z",
            Self::ZoomIn => "mod+equal",
            Self::ZoomOut => "mod+minus",
            Self::ZoomActual => "mod+0",
            Self::ToggleRail => "mod+backslash",
            // `⌃G` is a Control chord `mod` cannot spell, and `⌘'` would be
            // the first punctuation equivalent in the table; both would also
            // differ by screen. They stay bare chords, resolved in `chords()`
            // like Delete, so the menu item cannot eat them app-wide (the
            // `⌘F` trap in AGENTS.md).
            // `⇧A` is a bare shifted letter like `⇧1`: a menu item holding
            // it would eat a capital A in every text field in the app (the
            // `⌘F` trap in AGENTS.md, one key wider). It stays a bare chord,
            // resolved in `editing()` behind every focus check.
            Self::Delete
            | Self::ZoomFit
            | Self::AutoLayout
            | Self::ToggleLayoutGrids
            | Self::TogglePixelGrid => {
                return None;
            }
        })
    }

    /// Which menu it belongs under, or `None` when macOS already provides the
    /// item and routing it twice would put two of them in one menu.
    ///
    /// **Undo, Redo, Copy and Paste are the system's.** AppKit puts them in
    /// Edit, Rune wires them to the focused element, and an unhandled one
    /// falls through to this app's own key handler: the same four actions, by
    /// the same keys, reached through the menu a Mac user already knows. Our
    /// own copies beside them would be a second Undo in the same menu, which
    /// is a control that looks broken whichever one is picked.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) const fn menu(self) -> Option<&'static str> {
        Some(match self {
            Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomActual
            | Self::ZoomFit
            | Self::ToggleRail
            | Self::ToggleLayoutGrids
            | Self::TogglePixelGrid => "View",
            // Figma's arrangement, and the reason it exists: these act on
            // what is selected in the *document*, which is not what Edit
            // means on this platform.
            Self::CopyProps
            | Self::PasteProps
            | Self::Duplicate
            | Self::Delete
            | Self::Group
            | Self::Ungroup
            | Self::AutoLayout
            | Self::Rename
            | Self::MakeComponent
            | Self::Detach
            | Self::ToggleVisibility => "Object",
            // Where macOS keeps Find; our item joins the system's Edit menu.
            Self::Find => "Edit",
            Self::Undo | Self::Redo | Self::Copy | Self::Paste => return None,
        })
    }

    /// What the cheat sheet calls it.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::CopyProps => "Copy properties",
            Self::PasteProps => "Paste properties",
            Self::Duplicate => "Duplicate",
            Self::Group => "Group selection",
            Self::Ungroup => "Ungroup",
            Self::AutoLayout => "Add auto layout",
            Self::Rename => "Rename layer",
            Self::MakeComponent => "Make component",
            Self::Detach => "Detach instance",
            Self::ToggleVisibility => "Show or hide layer",
            Self::Find => "Find in file",
            Self::Delete => "Delete",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::ZoomActual => "Zoom to 100%",
            Self::ZoomFit => "Zoom to fit",
            Self::ToggleRail => "Show or hide the rail",
            Self::ToggleLayoutGrids => "Layout grids",
            Self::TogglePixelGrid => "Pixel grid",
        }
    }
}

/// Which editor chord a key event is, if any.
pub(crate) fn editing(k: &KeyEvent) -> Option<Edit> {
    // Shift first, where two chords differ only by it.
    if k.is_command('z') {
        return Some(if k.mods.shift { Edit::Redo } else { Edit::Undo });
    }
    if k.is_command('g') {
        return Some(if k.mods.shift {
            Edit::Ungroup
        } else {
            Edit::Group
        });
    }
    // Alt first: the property clipboard rides the same letters (0046), and
    // checking the plain chord first would swallow both.
    if k.is_command('c') {
        return Some(if k.mods.alt {
            Edit::CopyProps
        } else {
            Edit::Copy
        });
    }
    if k.is_command('v') {
        return Some(if k.mods.alt {
            Edit::PasteProps
        } else {
            Edit::Paste
        });
    }
    if k.is_command('d') {
        return Some(Edit::Duplicate);
    }
    if k.is_command('r') {
        return Some(Edit::Rename);
    }
    // `⌘K` belongs to the command palette (D-54's own line in the screen
    // list), so Make component takes Figma's chord: `⌥⌘K`.
    if k.is_command('k') && k.mods.alt {
        return Some(Edit::MakeComponent);
    }
    if k.is_command('b') && k.mods.alt {
        return Some(Edit::Detach);
    }
    if k.is_command('h') && k.mods.shift {
        return Some(Edit::ToggleVisibility);
    }
    if k.is_command('f') {
        return Some(Edit::Find);
    }
    if k.is_command('0') {
        return Some(Edit::ZoomActual);
    }
    if k.is_command('1') {
        return Some(Edit::ZoomFit);
    }
    if k.is_command('=') || k.is_command('+') {
        return Some(Edit::ZoomIn);
    }
    if k.is_command('-') {
        return Some(Edit::ZoomOut);
    }
    if k.is_command('\\') {
        return Some(Edit::ToggleRail);
    }
    // `⌘'` toggles the pixel grid, Figma's own chord.
    if k.is_command('\'') {
        return Some(Edit::TogglePixelGrid);
    }
    // `⌃G` toggles layout grids, Figma's own chord. Control, not Command:
    // `⌘G` is Group, above.
    if k.mods.ctrl && !k.mods.cmd && matches!(&k.key, Key::Text(c) if c.eq_ignore_ascii_case("g")) {
        return Some(Edit::ToggleLayoutGrids);
    }
    // Delete, which every tool binds to both of these and neither takes a
    // modifier.
    if matches!(k.key, Key::Backspace | Key::Delete) && !k.mods.cmd {
        return Some(Edit::Delete);
    }
    // **Shift-1 rather than a command chord**, because every tool binds fit to
    // it and a designer's hands already know where it is.
    if k.mods.shift && matches!(&k.key, Key::Text(c) if c == "!" || c == "1") {
        return Some(Edit::ZoomFit);
    }
    // `⇧A` adds auto layout, Figma's own chord. Bare shift only: `⌘A` is
    // select-all's, and a capital A in a focused field never reaches here.
    if k.mods.shift
        && !k.mods.cmd
        && !k.mods.ctrl
        && !k.mods.alt
        && matches!(&k.key, Key::Text(c) if c.eq_ignore_ascii_case("a"))
    {
        return Some(Edit::AutoLayout);
    }
    None
}

/// Which tool a bare letter picks, if any.
///
/// **The letters are the tools' now.** Each was bound to a keyboard shim
/// standing in for a control that did not exist; every one of those controls
/// exists, so the letters go back to meaning what they mean in every other
/// design tool.
pub(crate) fn tool(k: &KeyEvent) -> Option<crate::tools::Tool> {
    if k.mods.cmd || k.mods.ctrl || k.mods.alt {
        return None;
    }
    let Key::Text(c) = &k.key else { return None };
    Some(match c.to_ascii_lowercase().as_str() {
        "v" => crate::tools::Tool::Select,
        "h" => crate::tools::Tool::Hand,
        // Figma's scale letter (0046).
        "k" => crate::tools::Tool::Scale,
        "f" => crate::tools::Tool::Frame,
        // Figma's rectangle letter arms the Shape tool with whichever
        // primitive the caret menu last picked (0045).
        "r" => crate::tools::Tool::Shape,
        "t" => crate::tools::Tool::Text,
        // Bare `i` only: `⇧I` is quick insert (D-55) and is resolved before
        // the tool letters in `on_key`.
        "i" => crate::tools::Tool::Image,
        "c" => crate::tools::Tool::Comment,
        _ => return None,
    })
}
