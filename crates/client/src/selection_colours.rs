//! D-32's Selection colours: every colour a selection uses, and the replace
//! that rewrites all of them at once (0043).
//!
//! Collection and rewrite both walk the selected nodes and their subtrees,
//! reading each node's own class property. A component instance counts the
//! overrides written on it; the component's internal colours belong to the
//! component and are edited there, the same boundary the rename walk draws.

use alloc::string::ToString;
use alloc::vec::Vec;

use crdt::NodeId;
use doc::colour_use::{ColourRef, rebind, uses};
use doc::theme::Theme;

use crate::Command;
use crate::editor::Editor;

/// One colour across the selection: what it is, and how often it appears.
#[derive(Debug, Clone, PartialEq)]
pub struct ColourUse {
    pub colour: ColourRef,
    /// Class parts referencing it, summed over every node in the selection's
    /// subtrees. The number the row's pill shows, and by construction the
    /// number of parts a replace will rewrite.
    pub count: usize,
}

/// Every node in the selection, subtrees included, in document order.
fn subtree(editor: &Editor, roots: &[NodeId]) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = roots.to_vec();
    while let Some(node) = stack.pop() {
        out.push(node);
        for child in editor.children(node) {
            stack.push(child);
        }
    }
    out
}

/// The selection's colours, most-used first; ties keep first-seen order so
/// the list is stable while a designer works down it.
#[must_use]
pub fn collect(editor: &Editor, roots: &[NodeId], theme: &Theme) -> Vec<ColourUse> {
    let mut out: Vec<ColourUse> = Vec::new();
    for node in subtree(editor, roots) {
        let Some(class) = editor.document().get(node, crate::layout::CLASS) else {
            continue;
        };
        for colour in uses(class, theme) {
            match out.iter_mut().find(|u| u.colour == colour) {
                Some(found) => found.count += 1,
                None => out.push(ColourUse { colour, count: 1 }),
            }
        }
    }
    out.sort_by_key(|u| core::cmp::Reverse(u.count));
    out
}

/// The commands that rebind every use of `from` across the selection to the
/// colour token `to`. One `Set` per node whose class actually changes;
/// nothing for the rest, so the history never carries a no-op.
#[must_use]
pub fn replace(
    editor: &Editor,
    roots: &[NodeId],
    from: &ColourRef,
    to: &str,
    theme: &Theme,
) -> Vec<Command> {
    let mut commands = Vec::new();
    for node in subtree(editor, roots) {
        let Some(class) = editor.document().get(node, crate::layout::CLASS) else {
            continue;
        };
        let moved = rebind(class, from, to, theme);
        if moved != class {
            commands.push(Command::Set {
                node,
                key: crate::layout::CLASS.to_string(),
                value: moved,
            });
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Place, ROOT};
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn theme() -> Theme {
        Theme::parse(
            r"
@theme {
  --color-accent: #006FEE;
  --color-accent-bright: #338EF7;
  --color-ink: #11181C;
}
",
        )
    }

    fn add(editor: &mut Editor, parent: NodeId, class: &str) -> NodeId {
        editor
            .run(Command::Insert {
                parent,
                place: Place::Last,
                props: vec![(crate::layout::CLASS.to_string(), class.to_string())],
            })
            .expect("insert")
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an insert")
    }

    #[test]
    fn collection_spans_the_subtree_and_counts_every_part() {
        let mut editor = Editor::new(1);
        let frame = add(&mut editor, ROOT, "flex bg-accent");
        add(&mut editor, frame, "text-accent hover:bg-accent");
        add(&mut editor, frame, "bg-[#17C964]");

        let theme = theme();
        let found = collect(&editor, &[frame], &theme);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].colour.token.as_deref(), Some("accent"));
        assert_eq!(found[0].count, 3, "root, child text, child hover");
        assert_eq!(found[1].colour.token, None);
        assert_eq!(found[1].count, 1);
    }

    #[test]
    fn replace_rewrites_exactly_the_counted_uses() {
        let mut editor = Editor::new(1);
        let frame = add(&mut editor, ROOT, "flex bg-accent p-4");
        let child = add(&mut editor, frame, "text-accent hover:bg-accent");
        let other = add(&mut editor, frame, "bg-ink");

        let theme = theme();
        let found = collect(&editor, &[frame], &theme);
        let accent = found
            .iter()
            .find(|u| u.colour.token.as_deref() == Some("accent"))
            .expect("accent listed");

        let commands = replace(&editor, &[frame], &accent.colour, "accent-bright", &theme);
        assert_eq!(
            commands.len(),
            2,
            "only the nodes that change: {commands:?}"
        );
        for command in commands {
            editor.run(command).expect("apply");
        }
        assert_eq!(
            editor.document().get(frame, crate::layout::CLASS),
            Some("flex bg-accent-bright p-4"),
        );
        assert_eq!(
            editor.document().get(child, crate::layout::CLASS),
            Some("text-accent-bright hover:bg-accent-bright"),
        );
        assert_eq!(
            editor.document().get(other, crate::layout::CLASS),
            Some("bg-ink"),
            "an unrelated colour is untouched",
        );
    }
}
