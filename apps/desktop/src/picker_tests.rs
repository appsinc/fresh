//! The colour picker: a fill that names a variable, a hex that writes one,
//! and the recents that let a value be reused before it earns a name.
//!
//! Split from `canvas_tests.rs` at the 800-line cap. The seam is a real one:
//! every test here is about D-31's popover, and nothing here touches the
//! canvas, the scene or a drag.

use super::*;

/// The picker points a fill at one of the document's variables.
///
/// **A name, not a value.** A fill naming a literal colour cannot follow a
/// theme change, and the canvas resolves `bg-*` through the document's own
/// `@theme` or not at all.
#[test]
fn the_picker_points_a_fill_at_a_variable() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");

    let theme = crate::document::theme(&s.doc.editor);
    let names = theme.names(doc::theme::Namespace::Color);
    let target = names
        .iter()
        .find(|n| **n != "brand")
        .expect("another colour")
        .to_string();

    s.open_picker(crate::picker::Target::Fill);
    s.pick_token(&target);

    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains(&format!("bg-{target}")),
        "the fill names the variable: {class}",
    );
    assert_eq!(
        class.matches("bg-").count(),
        1,
        "and only one of them: {class}",
    );
    assert!(s.picker.is_none(), "choosing a colour closes the picker");
}

/// A hex writes the variable, so everything using it moves together.
#[test]
fn a_typed_hex_writes_the_variable_the_fill_names() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "bg-brand".to_owned(),
        })
        .expect("a fill naming a token");

    s.open_picker(crate::picker::Target::Fill);
    s.picker_hex.text = "fa0".to_owned();
    s.commit_hex();

    let theme = crate::document::theme(&s.doc.editor);
    assert_eq!(
        theme.get(doc::theme::Namespace::Color, "brand"),
        Some("#FFAA00"),
        "short form expands, which is what a person types",
    );
}

/// An open picker asks for the keyboard, and keeps every text key.
///
/// **Two defects, one test, both found by typing into the built app.** The
/// field drew a caret and dropped every keystroke, because `TextEdit::focused`
/// decides how a field *draws* and `Tx::focus` is what moves the keyboard —
/// the trap `manage::ask` already carries a comment about. And with the field
/// focused, `d` still reached the shell's own branch and left the editor for
/// the dashboard mid-hex.
#[test]
fn an_open_picker_takes_the_keyboard_and_keeps_it() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    s.open_picker(crate::picker::Target::Fill);
    assert_eq!(
        s.focus_field,
        Some("pick-hex"),
        "the field asked for the keyboard through `Tx`, not through the flag",
    );

    // Every character of a hex, plus the two letters the shell wants most.
    for ch in ["d", "c", "2", "6", "a", "f", "t", "e"] {
        assert_eq!(
            crate::input::navigate(&mut s, &rune::Key::Text(ch.to_owned())),
            crate::Handled::No,
            "`{ch}` belongs to the field while the picker is open",
        );
    }
    assert!(s.live, "so the editor is still the screen");
    assert_eq!(
        s.place,
        crate::Place::Editor,
        "and the dashboard stayed shut"
    );

    s.close_picker();
    assert_eq!(s.focus_field, None, "and the request is spent, not stale");
}

/// A committed colour joins the recents, newest first and never twice.
///
/// **The session's list, not the document's.** It is how a value gets reused
/// before it earns a name, which is the half of D-31 a swatch list cannot do.
#[test]
fn a_committed_colour_is_offered_again() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "bg-brand".to_owned(),
        })
        .expect("a fill naming a token");

    for hex in ["dc2626", "0f766e", "dc2626"] {
        s.open_picker(crate::picker::Target::Fill);
        s.picker_hex.text = hex.to_owned();
        s.commit_hex();
    }

    assert_eq!(
        s.recent_colours,
        vec!["#DC2626".to_owned(), "#0F766E".to_owned()],
        "newest first, and the repeat moved rather than doubled",
    );

    // And one of them puts the colour back without typing it again.
    s.open_picker(crate::picker::Target::Fill);
    s.pick_recent("#0F766E");
    let theme = crate::document::theme(&s.doc.editor);
    assert_eq!(
        theme.get(doc::theme::Namespace::Color, "brand"),
        Some("#0F766E"),
    );
    assert!(s.picker.is_none(), "and choosing one closes the picker");
}

/// The recents stop at a row, rather than growing without end.
#[test]
fn the_recents_are_one_row() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "bg-brand".to_owned(),
        })
        .expect("a fill naming a token");

    for step in 0..crate::picker::RECENTS + 4 {
        s.open_picker(crate::picker::Target::Fill);
        s.picker_hex.text = format!("{:02x}0000", step * 16);
        s.commit_hex();
    }
    assert_eq!(s.recent_colours.len(), crate::picker::RECENTS);
    assert_eq!(
        s.recent_colours.first().map(String::as_str),
        Some("#B00000"),
        "and the newest is still at the front",
    );
}

/// A hex that is not a colour changes nothing.
#[test]
fn a_bad_hex_is_refused() {
    assert_eq!(
        crate::picker::normalise_hex("#fff"),
        Some("#FFFFFF".to_owned())
    );
    assert_eq!(
        crate::picker::normalise_hex("2563eb"),
        Some("#2563EB".to_owned())
    );
    assert_eq!(crate::picker::normalise_hex("nope"), None);
    assert_eq!(crate::picker::normalise_hex("#12345"), None);
    assert_eq!(crate::picker::normalise_hex(""), None);
}
