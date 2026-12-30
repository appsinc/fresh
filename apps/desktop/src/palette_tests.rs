//! D-54: the command palette — what it lists, what it runs, who owns ⌘K.

use super::*;

use crate::keys;
use rune::{Key, KeyEvent, Mods};

fn live() -> State {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s
}

/// The rows are the menu tables, filtered by the query.
#[test]
fn the_query_narrows_the_table() {
    let mut s = live();
    s.open_palette();
    let all = s.palette_commands().len();
    assert!(all > keys::Edit::ALL.len(), "the two extras are in");

    s.palette_field.text = "find".to_owned();
    let hits = s.palette_commands();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].label(), "Find in file");

    s.palette_field.text = "no such command".to_owned();
    assert!(s.palette_commands().is_empty());
}

/// `⌘K` opens it, Escape closes it, and the chord that was on `⌘K`
/// moved rather than collided.
#[test]
fn cmd_k_is_the_palette_and_make_component_moved() {
    let mut s = live();
    let k = KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(crate::input::chords(&mut s, &k), Some(true));
    assert!(s.palette_open, "cmd+K opens the palette");
    assert_eq!(s.focus_field, Some("palette-shell"));

    let esc = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(!s.palette_open, "Escape closes it");

    assert_eq!(
        keys::editing(&KeyEvent {
            key: Key::Command('k'),
            mods: Mods {
                cmd: true,
                alt: true,
                ..Mods::default()
            },
        }),
        Some(keys::Edit::MakeComponent),
        "make component answers alt+cmd+K now",
    );
}

/// The first match runs: the palette is a faster menu, not a new command set.
#[test]
fn enter_runs_the_lit_row() {
    let mut s = live();
    s.open_palette();
    s.palette_field.text = "find".to_owned();
    let command = s.palette_commands()[0];
    // `run_palette` needs a `Tx` only for the clipboard and the export
    // dialog; `Find in file` takes the path every test can take.
    assert_eq!(command.label(), "Find in file");
    match command {
        crate::palette::PaletteCommand::Edit(edit) => {
            s.close_palette();
            crate::input::run_edit(&mut s, edit);
        }
        _ => unreachable!(),
    }
    assert!(s.find_open, "the command ran");
    assert!(!s.palette_open, "and the palette is away");
}

/// `⌘K Enter` must not undo anything: an empty query dismisses.
#[test]
fn enter_on_an_empty_query_runs_nothing() {
    let mut s = live();
    s.open_palette();
    // The first table row is Undo; running it on bare Enter would quietly
    // eat the last edit.
    assert_eq!(s.palette_commands()[0].label(), "Undo");
    assert_eq!(s.palette_enter_target(), None, "an empty query dismisses");

    s.palette_field.text = "find".to_owned();
    assert_eq!(
        s.palette_enter_target(),
        Some(crate::palette::PaletteHit::Command(
            crate::palette::PaletteCommand::Edit(keys::Edit::Find)
        )),
        "a typed query arms the lit row",
    );
}

/// The artboard's footer promises arrows, so arrows move the lit row —
/// down through the flattened sections, up again, clamped at both ends.
#[test]
fn arrows_move_the_lit_row_across_sections() {
    let mut s = live();
    s.open_palette();
    s.palette_field.text = "c".to_owned();
    let total = s.palette_total();
    assert!(total > 1, "a one-letter query spans sections: {total}");

    assert_eq!(s.palette_index, 0);
    s.palette_move(false);
    assert_eq!(s.palette_index, 0, "up at the top stays put");
    for _ in 0..total + 3 {
        s.palette_move(true);
    }
    assert_eq!(s.palette_index, total - 1, "down clamps at the last row");

    // The lit row is what Enter runs, wherever it sits.
    let armed = s.palette_enter_target();
    assert_eq!(armed, s.palette_nth(total - 1));
}

/// The palette lists the library and the page frames, as the artboard
/// sections them, and running a frame row selects that frame.
#[test]
fn components_and_frames_are_in_the_palette() {
    let mut s = live();
    s.open_palette();
    assert!(
        !s.palette_components().is_empty(),
        "the seed document has components",
    );
    let frames = s.palette_frames();
    assert!(!frames.is_empty(), "the seed document has frames");
    let (node, _, path) = frames[0].clone();
    assert!(path.contains('/'), "the hint is a path: {path}");

    s.doc.editor.selection_mut().clear();
    let mut nothing = rune::Tx::default();
    s.run_palette_hit(&crate::palette::PaletteHit::Frame(node), &mut nothing);
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(node),
        "running a frame row selects it",
    );
}

/// D-55: quick insert is the component browser the artboard draws —
/// components only, each with its variant count — and placing one is one
/// undoable edit.
#[test]
fn quick_insert_lists_the_library_and_places() {
    let mut s = live();
    s.open_insert();
    let items = s.insert_items();
    assert!(!items.is_empty(), "the seed's components: {items:?}");
    assert!(
        items.iter().all(|(_, variants)| *variants >= 1),
        "every card counts at least one variant: {items:?}",
    );

    s.palette_field.text = "button".to_owned();
    let hits = s.insert_items();
    assert!(
        hits.iter()
            .all(|(name, _)| name.to_lowercase().contains("button")),
        "{hits:?}",
    );
    let before = s.doc.editor.document().nodes().len();
    let (name, _) = hits[0].clone();
    s.run_insert(&name);
    assert!(!s.insert_open, "placing closes the card");
    assert!(
        s.doc.editor.document().nodes().len() > before,
        "an instance landed",
    );
}

/// Shift+I opens quick insert.
#[test]
fn shift_i_opens_quick_insert() {
    let mut s = live();
    let shift_i = KeyEvent {
        key: Key::Text("I".into()),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    assert_eq!(crate::input::chords(&mut s, &shift_i), Some(true));
    assert!(s.insert_open);
}
