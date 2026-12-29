//! Search in file (D-28): matching, scope, choosing, and the keyboard.

use super::*;

fn live() -> State {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s
}

/// A term matches layer names and text content, grouped apart.
#[test]
fn a_term_matches_names_and_text() {
    let mut s = live();
    s.open_search();
    s.find_field.text = "button".to_owned();

    let results = s.file_matches();
    assert!(
        !results.layers.is_empty(),
        "the seed has a button layer to find",
    );
    assert!(
        results.components.iter().any(|(name, _)| name == "Button"),
        "and the Button component is its own group",
    );
    let hit = &results.layers[0];
    assert_eq!(
        hit.label[hit.at..hit.at + hit.len].to_lowercase(),
        "button",
        "the highlight bounds point at the match",
    );
    assert!(!hit.crumb.is_empty(), "a result says where it lives");
}

/// `This page` narrows to the page being shown.
#[test]
fn this_page_narrows_the_results() {
    let mut s = live();
    // A second page with a distinctly named frame on it.
    s.new_page();
    s.insert_frame(100.0, 100.0);
    let node = s.doc.editor.selection().key().expect("the frame");
    s.doc
        .run(client::Command::Set {
            node,
            key: client::tree::NAME.to_string(),
            value: "Zanzibar".to_owned(),
        })
        .expect("a name");
    let second = s.active_page();

    s.open_search();
    s.find_field.text = "zanzibar".to_owned();
    assert_eq!(s.file_matches().layers.len(), 1, "found across pages");

    // From the first page, with the scope narrowed, it is not there.
    let first = client::page::all(&s.doc.editor)[0];
    s.choose_page(first);
    s.find_all_pages = false;
    assert_eq!(s.file_matches().layers.len(), 0);
    s.find_all_pages = true;
    let results = s.file_matches();
    assert_eq!(results.layers.len(), 1);
    assert_eq!(results.layers[0].page, second, "and it knows its page");
}

/// Choosing a hit on another page switches to it and selects.
#[test]
fn choosing_a_hit_switches_page_and_selects() {
    let mut s = live();
    s.new_page();
    s.insert_frame(100.0, 100.0);
    let node = s.doc.editor.selection().key().expect("the frame");
    let second = s.active_page();
    let first = client::page::all(&s.doc.editor)[0];
    s.choose_page(first);

    s.choose_hit(node, second);
    assert_eq!(s.active_page(), second, "the page followed the hit");
    assert_eq!(s.doc.editor.selection().key(), Some(node));
}

/// Enter selects the first hit; Escape clears the whole mode.
#[test]
fn enter_selects_and_escape_clears() {
    let mut s = live();
    s.open_search();
    assert!(s.find_open);
    // The key `Tx::focus` resolves must be an element that exists — the
    // field_shell's. "find-input" named nothing: the flag drew a caret while
    // every keystroke fell on the floor, in the built app only.
    assert_eq!(s.focus_field, Some("find-shell"));
    s.find_field.text = "button".to_owned();
    s.choose_first_hit();
    assert!(
        s.doc.editor.selection().key().is_some(),
        "Enter put the selection on the first hit",
    );

    s.clear_search();
    assert!(!s.find_open);
    assert!(!s.searching());
}

/// While the field is focused, letters belong to it.
#[test]
fn the_field_owns_the_letters() {
    let mut s = live();
    s.open_search();
    for ch in ["d", "t", "f", "v"] {
        assert_eq!(
            crate::input::navigate(&mut s, &rune::Key::Text(ch.to_owned())),
            crate::Handled::No,
            "`{ch}` belongs to the search field",
        );
    }
}

/// Reserved nodes are not results: pages, the theme, definitions.
#[test]
fn reserved_nodes_are_not_results() {
    let mut s = live();
    s.open_search();
    s.find_field.text = "page".to_owned();
    let results = s.file_matches();
    assert!(
        results.layers.iter().all(
            |hit| s.doc.editor.document().get(hit.node, client::tree::TAG)
                != Some(client::page::TAG_VALUE)
        ),
        "a page row in the results would be a layer panel listing itself",
    );
}

/// `⌘F` is one menu item serving two searches. The native menu owns the key
/// equivalent and swallows the chord on every screen, so the menu action is
/// the only handler that sees it everywhere: `run_edit` has to route by
/// place, or the dashboard's search is unreachable from the keyboard.
#[test]
fn find_routes_by_place() {
    let mut s = live();
    s.place = crate::Place::Editor;
    crate::input::run_edit(&mut s, crate::keys::Edit::Find);
    assert!(s.find_open, "the editor gets the rail search");
    assert_eq!(s.focus_field, Some("find-shell"));

    let mut s = State {
        place: crate::Place::Dashboard,
        ..State::default()
    };
    crate::input::run_edit(&mut s, crate::keys::Edit::Find);
    assert_eq!(
        s.prompt,
        Some(crate::manage::Prompt::Search),
        "the dashboard gets its own prompt",
    );
    assert_eq!(s.focus_field, Some("search-input"));
}
