//! Typography (D-30): each control writes one utility, and the merges keep
//! the others.

use super::*;

/// A text node selected, in a live editor.
fn text_fixture() -> (State, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    s.choose_tool(crate::tools::Tool::Text);
    s.insert_here();
    let node = s.doc.editor.selection().key().expect("a text layer");
    (s, node)
}

fn class_of(s: &State, node: crdt::NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

/// Size, weight, family and alignment coexist in one class string.
///
/// **The merge is the test.** `text-` and `font-` are several properties
/// wearing one stem, and before `group_of_with` split them by what the value
/// resolves to, writing `text-center` deleted the node's size and colour.
#[test]
fn the_four_writes_coexist() {
    let (mut s, node) = text_fixture();
    s.set_type("text-xl");
    s.set_type("font-semibold");
    s.set_type("font-mono");
    s.set_type("text-center");

    let class = class_of(&s, node);
    for expected in ["text-xl", "font-semibold", "font-mono", "text-center"] {
        assert!(class.contains(expected), "`{expected}` survived: {class}");
    }

    // And like replaces like.
    s.set_type("text-sm");
    s.set_type("font-medium");
    let class = class_of(&s, node);
    assert!(
        class.contains("text-sm") && !class.contains("text-xl"),
        "{class}"
    );
    assert!(
        class.contains("font-medium") && !class.contains("font-semibold"),
        "{class}",
    );
    assert!(class.contains("font-mono"), "the family stayed: {class}");
}

/// What was written is what the canvas will draw: the resolved run moves.
#[test]
fn the_resolved_run_follows_the_writes() {
    let (mut s, _) = text_fixture();
    let before = s.selected_text_run().expect("a run");
    assert_eq!(before.size, 16.0, "the default");

    s.set_type("text-2xl");
    s.set_type("font-mono");
    s.set_type("text-right");
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.size, 24.0, "the theme's --text-2xl");
    assert_eq!(run.face, typeset::Face::Mono);
    assert_eq!(run.align, client::layout::TextAlign::Right);
}

/// The size comes from the document's theme, not a table of Tailwind's.
#[test]
fn the_scale_is_the_documents_own() {
    let (mut s, _) = text_fixture();
    s.set_type("text-xl");
    assert_eq!(s.selected_text_run().expect("a run").size, 20.0);

    // Retype the token, the way the Theme panel does.
    s.set_token_value_ns(doc::theme::Namespace::Text, "xl", "28px");
    assert_eq!(
        s.selected_text_run().expect("a run").size,
        28.0,
        "the canvas follows the theme, not a hardcoded scale",
    );
}

/// One typography write is one undo step.
#[test]
fn a_type_write_is_one_undo() {
    let (mut s, node) = text_fixture();
    let before = class_of(&s, node);
    s.set_type("text-4xl");
    assert_ne!(class_of(&s, node), before);
    s.undo();
    assert_eq!(class_of(&s, node), before);
}
