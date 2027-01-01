//! A Paper import lands through the editing loop, like every other edit.
//!
//! The importer itself is pinned in `crates/import`; these assert the
//! *application*: tokens on the theme node, components as definitions, the
//! page as a `#page` subtree, the report on the root, and all of it through
//! commands, so it is undoable and its ops are recordable for an agent.

use client::{Command, Editor, Live, importing};
use doc::Theme;
use sync::Loopback;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ORDERS: &str = include_str!("../../import/tests/fixtures/orders.jsx");

fn open() -> Live<Loopback> {
    Live::new(Editor::new(1), Loopback::open(), "loopback")
}

fn imported() -> (Live<Loopback>, importing::Outcome) {
    let mut live = open();
    let result = import::paper::import(ORDERS, &Theme::default()).expect("the fixture imports");
    let outcome =
        importing::apply(&mut live, &result, &result.page.name).expect("the import applies");
    (live, outcome)
}

#[test]
fn an_import_lands_as_theme_components_page_and_report() {
    let (live, outcome) = imported();

    // The page exists, named for the export, carrying the whole tree.
    let pages = client::page::all(&live.editor);
    assert_eq!(pages, [outcome.page]);
    assert_eq!(client::page::name_of(&live.editor, outcome.page), "Orders");
    assert!(
        count(&live.editor, outcome.page) >= 100,
        "the subtree arrived: {} nodes",
        count(&live.editor, outcome.page)
    );

    // The components resolve as a library, which is what instances need.
    let library = client::component::library(&live.editor);
    for name in ["Button", "Badge", "Avatar"] {
        assert!(library.get(name).is_some(), "{name} is a real definition");
    }

    // The tokens are the document's theme now.
    let theme = client::theme::of(&live.editor);
    assert_eq!(theme.get(doc::Namespace::Color, "accent"), Some("#006FEE"));

    // The report is on the root, readable later without any session state.
    let stored = importing::stored_report(&live.editor).expect("a stored report");
    assert_eq!(stored["counts"]["dropped"], serde_json::json!(3));

    // Every op was surfaced for the shell's agent log.
    assert!(outcome.ops.len() > 100, "{} ops", outcome.ops.len());
}

#[test]
fn a_second_import_updates_definitions_instead_of_duplicating() {
    let (mut live, _) = imported();
    let result = import::paper::import(ORDERS, &client::theme::of(&live.editor))
        .expect("the fixture imports");
    importing::apply(&mut live, &result, "Orders again").expect("the re-import applies");

    let definitions = client::component::nodes(&live.editor).len();
    assert_eq!(definitions, 3, "one definition per name");
    assert_eq!(client::page::all(&live.editor).len(), 2);
}

/// The import is ordinary edits: undo walks it back, command by command.
#[test]
fn an_applied_import_is_undoable() {
    let (mut live, _) = imported();
    assert!(!client::page::all(&live.editor).is_empty());
    while live.editor.undo().is_some() {}
    assert!(
        client::page::all(&live.editor).is_empty(),
        "undo unwinds the page"
    );
    assert!(
        importing::stored_report(&live.editor).is_none(),
        "undo unwinds the report"
    );
}

/// A report survives being edited around: it is document state, so another
/// ordinary command does not disturb it.
#[test]
fn the_report_is_document_state_not_session_state() {
    let (mut live, outcome) = imported();
    live.run(Command::Set {
        node: outcome.page,
        key: "prop:name".to_owned(),
        value: "Renamed".to_owned(),
    })
    .expect("an ordinary edit");
    assert!(importing::stored_report(&live.editor).is_some());
}

fn count(editor: &Editor, node: crdt::NodeId) -> usize {
    1 + editor
        .children(node)
        .into_iter()
        .map(|child| count(editor, child))
        .sum::<usize>()
}
