//! Select same: every node on a page that shares one trait with an exemplar.
//!
//! The context menu's five entries and the `select_same` MCP tool are the
//! same scan (D-020): the menu replaces the client's selection with the
//! answer, the tool returns the ids and lets the agent decide. One
//! definition of "same", both surfaces.
//!
//! What "same" means, per criterion:
//!
//! - **Fill**: the node's resolved `bg-*` classes agree as a set, token or
//!   arbitrary value alike. A node with no fill matches the other unfilled
//!   nodes, which is what Figma's own menu does.
//! - **Stroke**: the `border*` classes agree as a set: colour, width, style
//!   and sides together, because a stroke is all of those at once.
//! - **Font**: text nodes whose resolved face agrees: family and weight,
//!   not size, matching the "same font" a type audit means.
//! - **Component**: instances of the same component, by tag, which for an
//!   instance *is* the component's name.
//! - **Name**: `prop:name` equality, exact.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;
use doc::theme::Theme;

use crate::editor::Editor;

/// One trait the scan can match on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criterion {
    Fill,
    Stroke,
    Font,
    Component,
    Name,
}

impl Criterion {
    /// Every criterion, with the id and label the menus and the tool share.
    pub const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::Fill, "fill", "Same fill"),
        (Self::Stroke, "stroke", "Same stroke"),
        (Self::Font, "font", "Same font"),
        (Self::Component, "component", "Same component"),
        (Self::Name, "name", "Same name"),
    ];

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, name, _)| *name == id)
            .map(|(criterion, _, _)| *criterion)
    }
}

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

/// The comparable fact a node offers for one criterion, or `None` when the
/// criterion does not apply to it.
fn signature(
    editor: &Editor,
    node: NodeId,
    criterion: Criterion,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<String> {
    match criterion {
        Criterion::Fill => Some(family_signature(editor, node, library, theme, |utility| {
            utility.starts_with("bg-")
        })),
        Criterion::Stroke => Some(family_signature(editor, node, library, theme, |utility| {
            utility == "border" || utility.starts_with("border-")
        })),
        Criterion::Font => {
            let run = crate::layout::text_of(editor, node, doc::Active::light(), library, theme)?;
            Some(alloc::format!("{:?}", run.face))
        }
        Criterion::Component => {
            let tag = editor.document().get(node, crate::tree::TAG)?;
            crate::component::component_of(editor, node, library)?;
            Some(tag.to_string())
        }
        Criterion::Name => editor
            .document()
            .get(node, crate::tree::NAME)
            .map(ToString::to_string),
    }
}

/// The node's accepted utilities in one family, sorted and joined: equal
/// sets compare equal whatever order the class string keeps them in.
fn family_signature(
    editor: &Editor,
    node: NodeId,
    library: &doc::jsx::Library,
    theme: &Theme,
    keep: impl Fn(&str) -> bool,
) -> String {
    let classes = crate::layout::classes_with(editor, node, doc::Active::light(), library, theme);
    let mut family: Vec<String> = classes
        .accepted()
        .iter()
        .map(|class| class.utility.clone())
        .filter(|utility| keep(utility))
        .collect();
    family.sort_unstable();
    family.join(" ")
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

    #[test]
    fn every_criterion_id_resolves() {
        for (criterion, id, _) in Criterion::ALL {
            assert_eq!(Criterion::from_id(id), Some(criterion));
        }
        assert_eq!(Criterion::from_id("nonsense"), None);
    }
}
