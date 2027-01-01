//! The native menu bar, built from the same tables the keyboard reads.
//!
//! **This is where "undo from the interface" lives.** A chord is not an
//! interface for somebody who does not already know it: the menu bar is where
//! a person looks to find out what an app can do, and on macOS it is the only
//! place the question has a standard answer. Everything here is generated
//! from [`keys::Edit`] and [`keys::Action`], so a menu item cannot advertise a
//! key the handler does not answer -- the failure the tables exist to prevent,
//! one layer out.
//!
//! The accelerators are spelled `mod+z` rather than `cmd+z` on purpose: `mod`
//! is Command on macOS and Control elsewhere, which is what lets one table
//! serve v1.1's Windows and Linux (D-026) without a second copy.

use rune::{MenuItem, Tx};

use crate::{State, keys};

/// Every item the app installs, in menu order.
#[must_use]
pub(crate) fn items() -> Vec<MenuItem<State>> {
    let mut out = vec![
        MenuItem::new("New file", |s: &mut State, _: &mut Tx| s.new_file())
            .menu("File")
            .id("file.new")
            .key_equivalent(accel("mod+n")),
        MenuItem::new("Import\u{2026}", |s: &mut State, _: &mut Tx| {
            s.open_import()
        })
        .menu("File")
        .id("file.import"),
        MenuItem::new("Export frames…", |s: &mut State, _: &mut Tx| {
            if s.place == crate::Place::Editor {
                s.open_export();
            }
        })
        .menu("File")
        .id("file.export")
        .key_equivalent(accel("mod+shift+e")),
        MenuItem::new("Close file", |s: &mut State, _: &mut Tx| s.close_file())
            .menu("File")
            .id("file.close")
            .key_equivalent(accel("mod+w")),
        // D-54. A menu item because the native menu owns key equivalents:
        // a chord that is also a menu key never reaches `on_key` in a real
        // window, so the menu action is the only handler that fires there.
        MenuItem::new("Command palette", |s: &mut State, _: &mut Tx| {
            if s.place == crate::Place::Editor {
                s.open_palette();
            }
        })
        .menu("View")
        .id("view.palette")
        .key_equivalent(accel("mod+k")),
        MenuItem::new("Keyboard shortcuts", |s: &mut State, _: &mut Tx| {
            s.shortcuts_open = true
        })
        // macOS's own menu for exactly this, and the one place a person looks
        // for "how does this app work".
        .menu("Help")
        .id("help.shortcuts")
        .key_equivalent(accel("mod+slash")),
    ];

    // The editor's own commands, from the table the cheat sheet prints.
    for edit in keys::Edit::ALL {
        let Some(menu) = edit.menu() else {
            continue;
        };
        // `with_action`, not `new`: `new` takes a `fn` pointer, which cannot
        // close over the row of the table being walked. The same trap the
        // scene table hit, and the same fix.
        let edit = *edit;
        let item = MenuItem::with_action(edit.label(), move |s: &mut State, _: &mut Tx| {
            crate::input::run_edit(s, edit);
        })
        .menu(menu)
        .id(format!(
            "edit.{}",
            edit.label().to_lowercase().replace(' ', "-")
        ));
        out.push(match edit.accelerator() {
            Some(chord) => item.key_equivalent(accel(chord)),
            // `⌫` stays a bare key: a menu item holding it would eat every
            // backspace in every text field in the app.
            None => item,
        });
    }
    out
}

/// A shortcut, or a panic that names the one that would not parse.
///
/// **A table of string literals is checked at startup or never.** Parsing one
/// at the point of use and swallowing the failure would give a menu item with
/// no key on it and nothing anywhere saying why, which is the kind of defect
/// that survives a release. `every_menu_accelerator_parses` makes it a test
/// failure rather than a launch failure.
fn accel(chord: &str) -> rune::Shortcut {
    chord
        .parse()
        .unwrap_or_else(|_| panic!("`{chord}` is not an accelerator Rune can parse"))
}

#[cfg(test)]
mod tests {
    use super::items;
    use crate::keys::Edit;

    /// Every accelerator in the table parses, and no two items share one.
    ///
    /// **Two items advertising `⌘Z` means one of them is a lie**, and the
    /// native menu bar resolves the collision by picking one silently.
    #[test]
    fn every_menu_accelerator_parses_and_is_unique() {
        let items = items();
        let mut seen: Vec<String> = items
            .iter()
            .filter_map(|item| item.key_equivalent_shortcut())
            .map(ToString::to_string)
            .collect();
        let before = seen.len();
        seen.sort();
        seen.dedup();
        assert_eq!(before, seen.len(), "two menu items advertise one key");
    }

    /// Every editor command reaches a menu, ours or the system's.
    ///
    /// The rule D-088 asks for, applied to the one surface a person actually
    /// browses: a command that exists only behind a chord is a command only
    /// somebody who already knows it can run. The four the system supplies
    /// are named here rather than assumed, so adding a fifth to that list is
    /// a decision somebody writes down.
    #[test]
    fn every_editor_command_is_in_a_menu() {
        const MACOS_PROVIDES: [Edit; 4] = [Edit::Undo, Edit::Redo, Edit::Copy, Edit::Paste];
        let built = items();
        let titles: Vec<&str> = built.iter().map(super::MenuItem::title).collect();
        for edit in Edit::ALL {
            if MACOS_PROVIDES.contains(edit) {
                assert_eq!(edit.menu(), None, "{edit:?} would be a second one");
                continue;
            }
            assert!(
                titles.contains(&edit.label()),
                "`{}` has a chord and no menu item",
                edit.label(),
            );
        }
    }

    /// And every item lands in a menu that exists.
    #[test]
    fn every_item_names_a_menu() {
        for edit in Edit::ALL {
            assert!(
                matches!(edit.menu(), None | Some("Edit" | "Object" | "View")),
                "{edit:?} belongs nowhere",
            );
        }
    }
}
