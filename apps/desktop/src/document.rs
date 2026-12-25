//! The document D-16 is drawn from.
//!
//! A fixture still — nothing opens a file yet — but a fixture of the right
//! *kind*: a real [`Editor`] holding a real document, built by running real
//! commands. Nothing here reaches into the `Document`, because nothing can
//! (`crates/client`). If a layer in the design cannot be expressed as a command,
//! that is the command set being wrong and this is where it shows.
//!
//! What it replaces was a `&[(&str, u8, bool)]` constant: labels, indents and a
//! hardcoded selected flag, with no node behind any of it. The inspector sat
//! next to it printing a different layer's name, and nothing could have noticed.
//!
//! The content is D-16's artboard (`0013-v1-screens.md`), layer for layer.

use client::tree::{Kind, NAME, TAG};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};

/// The actor this shell edits as.
///
/// 1 rather than 0 deliberately: `crates/sync` applies optimistically as actor
/// 0 and the room assigns from 1 (D-062), so a local editor that called itself
/// 0 would be permanently outranked on every tie-break.
const ACTOR: u32 = 1;

/// One layer in the seed, with the depth it sits at.
struct Seed {
    depth: u8,
    name: &'static str,
    kind: Kind,
}

/// D-16's layer tree, exactly as the artboard draws it.
///
/// Ten rows. The fixture this replaces had nine and omitted `Button · Primary`
/// — the one row the artboard marks selected.
const LAYERS: &[Seed] = &[
    Seed {
        depth: 0,
        name: "Checkout page",
        kind: Kind::Frame,
    },
    Seed {
        depth: 1,
        name: "Header",
        kind: Kind::Frame,
    },
    Seed {
        depth: 2,
        name: "Logo",
        kind: Kind::Text,
    },
    Seed {
        depth: 2,
        name: "Nav",
        kind: Kind::Frame,
    },
    Seed {
        depth: 1,
        name: "Order summary",
        kind: Kind::Frame,
    },
    Seed {
        depth: 2,
        name: "Heading",
        kind: Kind::Text,
    },
    Seed {
        depth: 2,
        name: "LineItem",
        kind: Kind::Instance,
    },
    Seed {
        depth: 2,
        name: "Totals",
        kind: Kind::Frame,
    },
    Seed {
        depth: 1,
        name: "Button · Primary",
        kind: Kind::Instance,
    },
    Seed {
        depth: 1,
        name: "Trust badges",
        kind: Kind::Frame,
    },
];

/// The layer the artboard shows selected.
const SELECTED: &str = "Button · Primary";

/// Properties the inspector reads. Authored like any others, so editing one is
/// a `Set` and undoing it is free.
const PROPS: &[(&str, &str)] = &[
    ("prop:x", "0"),
    ("prop:y", "0"),
    ("prop:gap", "8"),
    ("prop:padding", "20"),
    ("prop:opacity", "100%"),
    ("prop:radius", "8"),
    ("prop:fill", "2563EB"),
];

/// The seeded editor, with the artboard's layer selected.
#[must_use]
pub(crate) fn seeded() -> Editor {
    build(true)
}

/// The same document with nothing selected — D-15.
#[must_use]
pub(crate) fn seeded_unselected() -> Editor {
    build(false)
}

fn build(select: bool) -> Editor {
    let mut editor = Editor::new(ACTOR);

    // `stack[d]` is the node currently open at depth `d`, so a seed row attaches
    // to whatever is above it. A flat list with depths is how the design file
    // reads, and turning it into a tree here keeps the table readable.
    let mut stack: Vec<NodeId> = Vec::new();
    let mut selected = None;

    for layer in LAYERS {
        let depth = usize::from(layer.depth);
        stack.truncate(depth);
        let parent = stack.last().copied().unwrap_or(ROOT);

        let mut props = vec![
            (NAME.to_string(), layer.name.to_string()),
            (TAG.to_string(), layer.kind.tag().to_string()),
        ];
        if layer.name == SELECTED {
            props.extend(
                PROPS
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
            );
        }

        let applied = editor
            .run(Command::Insert {
                parent,
                place: Place::Last,
                props,
            })
            // The seed is a constant and the command set is closed: a refusal
            // here means one of the two changed under the other, which is a
            // bug to fix rather than a case to handle.
            .expect("the seed must be expressible as commands");

        let node = applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an insert produces an InsertNode");

        if layer.name == SELECTED {
            selected = Some(node);
        }
        stack.push(node);
    }

    if let Some(node) = selected
        && select
    {
        editor.selection_mut().select(node);
    }

    // The seed is setup, not something the user did. Leaving it on the stack
    // would let one undo delete the document.
    editor.clear_history();
    editor
}

/// The inspector's rows for a node, in the order the artboard lists them.
///
/// Returns the keys as well as the labels, because the inspector is about to
/// become editable and an edit needs the key to write to.
#[must_use]
pub(crate) fn inspector_fields(
    editor: &Editor,
    node: NodeId,
) -> Vec<(&'static str, &'static str, String)> {
    const ROWS: &[(&str, &str)] = &[
        ("prop:x", "X"),
        ("prop:y", "Y"),
        ("prop:gap", "Gap"),
        ("prop:padding", "Padding"),
        ("prop:opacity", "Opacity"),
        ("prop:radius", "Radius"),
        ("prop:fill", "Fill"),
    ];
    ROWS.iter()
        .map(|(key, label)| {
            let value = editor.document().get(node, key).unwrap_or("—").to_string();
            (*key, *label, value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use client::tree;

    #[test]
    fn the_seed_matches_the_artboards_layer_tree() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        assert_eq!(
            rows.len(),
            LAYERS.len(),
            "ten layers, as the artboard draws"
        );
        for (row, seed) in rows.iter().zip(LAYERS) {
            assert_eq!(row.label, seed.name);
            assert_eq!(row.depth, seed.depth, "{}", seed.name);
            assert_eq!(row.kind, seed.kind, "{}", seed.name);
        }
    }

    #[test]
    fn the_artboards_selected_layer_is_the_selected_one() {
        // The fixture this replaces selected `Order summary` while the
        // inspector printed `Button · Primary`. A document cannot disagree
        // with itself that way.
        let editor = seeded();
        let rows = tree::rows(&editor);
        let selected: Vec<_> = rows.iter().filter(|r| r.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].label, SELECTED);
        assert_eq!(editor.selection().len(), 1);
    }

    #[test]
    fn the_seed_leaves_nothing_to_undo() {
        // Otherwise the first undo a user presses deletes the document.
        assert!(!seeded().history().can_undo());
    }

    #[test]
    fn the_selected_node_carries_the_inspectors_properties() {
        let editor = seeded();
        let node = editor.selection().key().expect("a selection");
        let fields = inspector_fields(&editor, node);
        assert_eq!(fields.len(), 7);
        assert!(
            fields.iter().all(|(_, _, value)| value != "—"),
            "every field the artboard shows must have a value: {fields:?}"
        );
    }

    #[test]
    fn a_node_without_properties_shows_a_placeholder_rather_than_blank() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        let plain = rows.iter().find(|r| r.label == "Nav").expect("Nav");
        let fields = inspector_fields(&editor, plain.node);
        assert!(fields.iter().all(|(_, _, value)| value == "—"));
    }
}
