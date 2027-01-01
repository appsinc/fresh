//! That reopening a document cannot overwrite the nodes already in it.
//!
//! An id is `(counter << 32) | actor`. A fresh [`Editor`] starts its counter
//! at one, so a document whose nodes *this* actor minted in an earlier session
//! holds ids this one is about to mint again — and an `InsertNode` carrying an
//! id that already exists does not fail, it replaces.

use super::*;
use crate::command::{Command, Place};

fn node_of(applied: &Applied) -> NodeId {
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert makes a node")
}

/// A document reopened by the actor that wrote it keeps every node.
///
/// **This destroyed a real file.** Opening one and letting it migrate itself
/// minted the page's id as `(1 << 32) | actor`, which was the first frame's,
/// so the frame's tag, name, class and the theme variables on it were all
/// replaced by the page's. The layers under it survived only because they are
/// children rather than the node itself.
#[test]
fn reopening_a_document_does_not_re_mint_its_ids() {
    // A session that writes two nodes.
    let mut first = Editor::new(1);
    let frame = node_of(
        &first
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![("tag".to_owned(), "div".to_owned())],
            })
            .expect("a frame"),
    );
    let text = node_of(
        &first
            .run(Command::Insert {
                parent: frame,
                place: Place::Last,
                props: vec![("tag".to_owned(), "#text".to_owned())],
            })
            .expect("a text layer"),
    );
    // A later session, same actor, replaying what the first one wrote.
    let mut second = Editor::new(1);
    second.receive(&[
        Op::InsertNode {
            node: frame,
            parent: ROOT,
            index: crdt::FracIndex::middle(),
            stamp: Stamp::new(1, 1),
        },
        Op::SetProperty {
            node: frame,
            key: "tag".to_owned(),
            value: "div".to_owned(),
            stamp: Stamp::new(2, 1),
        },
        Op::InsertNode {
            node: text,
            parent: frame,
            index: crdt::FracIndex::middle(),
            stamp: Stamp::new(3, 1),
        },
    ]);

    let fresh = node_of(
        &second
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![("tag".to_owned(), "#page".to_owned())],
            })
            .expect("a page"),
    );

    assert_ne!(fresh, frame, "the new node took the frame's id");
    assert_ne!(fresh, text, "the new node took the text layer's id");
    assert_eq!(
        second.document().get(frame, "tag"),
        Some("div"),
        "and the frame is still a frame",
    );
}

/// Another actor's ids never move our counter: they cannot collide with ours.
#[test]
fn another_actors_ids_leave_our_counter_alone() {
    let mut editor = Editor::new(1);
    editor.receive(&[Op::InsertNode {
        // Counter 9, actor 2.
        node: (9 << 32) | 2,
        parent: ROOT,
        index: crdt::FracIndex::middle(),
        stamp: Stamp::new(1, 2),
    }]);
    let ours = node_of(
        &editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![("tag".to_owned(), "div".to_owned())],
            })
            .expect("a node"),
    );
    assert_eq!(ours >> 32, 1, "our counter did not jump for somebody else");
}
