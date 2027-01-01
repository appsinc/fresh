//! Select same: every node on a page that shares one trait with an exemplar.
//!
//! The comparison itself is [`doc::select_same`], the one definition the
//! context menu and the `select_same` MCP tool share (D-020). This module is
//! the client's half: it resolves each node's utilities the way the editor
//! resolves everything (through the component library), walks the page, and
//! answers with ids.

use alloc::string::String;
use alloc::vec::Vec;

use crdt::NodeId;
use doc::theme::Theme;

pub use doc::select_same::Criterion;

use crate::editor::Editor;

/// Every node under `page` matching `exemplar` on `criterion`, document
/// order, the exemplar included. Empty when the exemplar cannot answer the
/// criterion at all (same font on a frame, same component on a plain node):
/// an empty answer is honest where "just the exemplar" would look like a
/// result.
#[must_use]
pub fn matching(
    editor: &Editor,
    page: NodeId,
    exemplar: NodeId,
    criterion: Criterion,
    theme: &Theme,
) -> Vec<NodeId> {
    let library = crate::component::library(editor);
    let Some(wanted) = signature(editor, exemplar, criterion, &library, theme) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = editor.children(page);
    stack.reverse();
    while let Some(node) = stack.pop() {
        for child in editor.children(node).into_iter().rev() {
            stack.push(child);
        }
        if signature(editor, node, criterion, &library, theme).as_ref() == Some(&wanted) {
            out.push(node);
        }
    }
    out
}

/// The node's facts, resolved the editor's way, handed to the shared
/// definition.
fn signature(
    editor: &Editor,
    node: NodeId,
    criterion: Criterion,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<String> {
    let classes = crate::layout::classes_with(editor, node, doc::Active::light(), library, theme);
    let utilities: Vec<String> = classes
        .accepted()
        .iter()
        .map(|class| class.utility.clone())
        .collect();
    let tag = editor.document().get(node, crate::tree::TAG);
    let facts = doc::select_same::Facts {
        tag,
        name: editor.document().get(node, crate::tree::NAME),
        utilities: &utilities,
        is_instance: crate::component::component_of(editor, node, library).is_some(),
        is_text: tag == Some(doc::jsx::TEXT_TAG),
    };
    doc::select_same::signature(criterion, &facts)
}

#[cfg(test)]
mod tests {
    use super::{Criterion, matching};
    use crate::command::{Command, Place};
    use crate::editor::{Editor, ROOT};
    use alloc::string::ToString;
    use alloc::vec;
    use alloc::vec::Vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn theme() -> doc::theme::Theme {
        doc::theme::Theme::parse(
            r"
@theme {
  --color-accent: #006FEE;
  --color-ink: #11181C;
  --text-base: 16px;
  --text-xl: 20px;
}
",
        )
    }

    /// A page with four nodes of varied fills, strokes, names and text.
    fn page() -> (Editor, Vec<crdt::NodeId>) {
        let mut editor = Editor::new(1);
        let mut insert = |parent: crdt::NodeId, props: Vec<(&str, &str)>| {
            let applied = editor
                .run(Command::Insert {
                    parent,
                    place: Place::Last,
                    props: props
                        .into_iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                })
                .expect("an insert");
            applied
                .ops
                .iter()
                .find_map(|op| match op {
                    crdt::Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
                .expect("an id")
        };
        let page = insert(ROOT, vec![("tag", "page"), ("prop:name", "Page 1")]);
        let a = insert(
            page,
            vec![
                ("tag", "div"),
                ("prop:name", "Card"),
                ("class", "flex bg-accent border border-ink"),
            ],
        );
        // Same fill spelled in a different class order, inside a.
        let b = insert(
            a,
            vec![
                ("tag", "div"),
                ("prop:name", "Chip"),
                ("class", "bg-accent flex"),
            ],
        );
        let c = insert(
            page,
            vec![
                ("tag", "div"),
                ("prop:name", "Card"),
                ("class", "flex bg-ink border border-ink"),
            ],
        );
        let d = insert(
            page,
            vec![
                ("tag", doc::jsx::TEXT_TAG),
                ("prop:name", "Label"),
                ("text", "Hello"),
                ("class", "text-xl"),
            ],
        );
        (editor, vec![page, a, b, c, d])
    }

    #[test]
    fn same_fill_matches_the_token_whatever_the_class_order() {
        let (editor, n) = page();
        let hits = matching(&editor, n[0], n[1], Criterion::Fill, &theme());
        assert_eq!(hits, vec![n[1], n[2]], "a and its chip share bg-accent");
    }

    #[test]
    fn same_stroke_matches_the_whole_border_set() {
        let (editor, n) = page();
        let hits = matching(&editor, n[0], n[1], Criterion::Stroke, &theme());
        assert_eq!(hits, vec![n[1], n[3]], "both carry border border-ink");
    }

    #[test]
    fn same_name_is_exact() {
        let (editor, n) = page();
        let hits = matching(&editor, n[0], n[1], Criterion::Name, &theme());
        assert_eq!(hits, vec![n[1], n[3]], "the two Cards");
    }

    #[test]
    fn same_font_only_answers_on_text_and_matches_the_face() {
        let (editor, n) = page();
        // A frame has no font, and an empty answer is honest.
        assert!(matching(&editor, n[0], n[1], Criterion::Font, &theme()).is_empty());
        let hits = matching(&editor, n[0], n[4], Criterion::Font, &theme());
        assert_eq!(hits, vec![n[4]], "the one text node matches itself");
    }

    #[test]
    fn same_component_refuses_a_plain_node() {
        let (editor, n) = page();
        assert!(
            matching(&editor, n[0], n[1], Criterion::Component, &theme()).is_empty(),
            "a div is not an instance of anything",
        );
    }
}
