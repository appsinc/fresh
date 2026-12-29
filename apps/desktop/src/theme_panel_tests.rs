//! The Theme panel: add, retype, rename and delete a variable, across modes.

use doc::theme::Namespace;

use super::*;

fn live() -> State {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s
}

fn theme(s: &State) -> doc::Theme {
    crate::document::theme(&s.doc.editor)
}

/// Retyping a value writes it, and everything using the token moves.
#[test]
fn retyping_a_value_writes_it() {
    let mut s = live();
    s.open_token(Namespace::Color, "brand");
    assert_eq!(s.token_value.text, "#2563EB", "seeded with what is there");
    assert_eq!(
        s.focus_field,
        Some("tok-name"),
        "and the keyboard asked for"
    );

    s.token_value.text = "#DC2626".to_owned();
    s.commit_token();
    assert_eq!(theme(&s).get(Namespace::Color, "brand"), Some("#DC2626"));
    assert_eq!(s.token_open, None, "the editor closed");
}

/// Renaming keeps the value under the new name and drops the old one.
///
/// **The usages are deliberately not rewritten**: a rename that silently
/// edited every layer would be a mass edit nobody asked for, and a fill gone
/// transparent is visible where a surprise edit is not.
#[test]
fn renaming_moves_the_value() {
    let mut s = live();
    s.open_token(Namespace::Color, "brand");
    s.token_name.text = "primary".to_owned();
    s.commit_token();

    assert_eq!(theme(&s).get(Namespace::Color, "primary"), Some("#2563EB"));
    assert_eq!(
        theme(&s).get(Namespace::Color, "brand"),
        None,
        "the old name is gone"
    );
}

/// Adding gives a unique name, opens the editor, and lands in the mode shown.
#[test]
fn adding_names_uniquely_and_follows_the_mode() {
    let mut s = live();
    s.add_token(Namespace::Color, "#808080");
    assert_eq!(theme(&s).get(Namespace::Color, "new"), Some("#808080"));
    assert_eq!(
        s.token_open,
        Some((Namespace::Color, "new".to_owned())),
        "and it is open for naming",
    );
    s.cancel_token();
    s.add_token(Namespace::Color, "#808080");
    assert_eq!(
        theme(&s).get(Namespace::Color, "new-2"),
        Some("#808080"),
        "a second add does not collide",
    );
    s.cancel_token();

    // In dark mode a new colour is the dark set's.
    s.set_mode(true);
    s.add_token(Namespace::Color, "#808080");
    assert_eq!(theme(&s).get(Namespace::Color, "new-dark"), Some("#808080"));
}

/// Deleting removes the variable, and undo brings it back.
///
/// **Removal is a `Set` to the empty string**, because the CRDT's four ops
/// carry no property removal (D-035) and `Theme::declare` skips an empty
/// value. That is also what makes it undoable for free.
#[test]
fn deleting_removes_and_undo_restores() {
    let mut s = live();
    s.open_token(Namespace::Color, "brand");
    s.remove_token();
    assert_eq!(theme(&s).get(Namespace::Color, "brand"), None);

    s.undo();
    assert_eq!(
        theme(&s).get(Namespace::Color, "brand"),
        Some("#2563EB"),
        "one undo puts it back",
    );
}

/// The mode switch changes which set the panel lists and closes the editor.
#[test]
fn the_mode_switch_closes_the_editor() {
    let mut s = live();
    s.open_token(Namespace::Color, "brand");
    s.set_mode(true);
    assert_eq!(s.token_open, None, "an editor for the other mode's token");
    assert!(s.mode_dark);
}

/// Usage counts see through variants.
#[test]
fn usages_count_references_through_variants() {
    let mut s = live();
    let node = s.doc.editor.selection().key().expect("a selection");
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "bg-brand dark:bg-brand-dark".to_owned(),
        })
        .expect("a class");
    assert!(s.token_usages(Namespace::Color, "brand") >= 1);
    assert!(
        s.token_usages(Namespace::Color, "brand-dark") >= 1,
        "the dark: variant counts"
    );
    assert_eq!(
        s.token_usages(Namespace::Color, "nothing-references-this"),
        0
    );
}

/// An open editor owns the keyboard, like every field in this app.
#[test]
fn an_open_editor_takes_the_keyboard() {
    let mut s = live();
    s.open_token(Namespace::Color, "brand");
    for ch in ["d", "t", "f", "v"] {
        assert_eq!(
            crate::input::navigate(&mut s, &rune::Key::Text(ch.to_owned())),
            crate::Handled::No,
            "`{ch}` belongs to the field while a variable is open",
        );
    }
}
