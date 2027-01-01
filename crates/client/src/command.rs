//! What a user can do to a document.
//!
//! **A closed set, and the only way the document changes.** Nothing reaches into
//! the [`crdt::Document`] directly — not the UI, not MCP, not sync — because
//! three paths into one document diverge the first time one of them forgets a
//! rule the others keep. One path means one place to be correct.
//!
//! A command is *intent*; an [`crdt::Op`] is the recorded fact. Lowering is where
//! the two meet: a command is checked against the document it will run on, and
//! either refuses or produces ops that are already valid. That ordering matters
//! — an op that cannot be applied has no business being in a history entry.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crdt::{FracIndex, NodeId, Op, Stamp};

/// Where a new or moved node goes among its siblings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Last child of the parent.
    Last,
    /// First child of the parent.
    First,
    /// Directly before an existing sibling.
    Before(NodeId),
    /// Directly after an existing sibling.
    After(NodeId),
}

/// One user intent.
///
/// Every variant maps onto the op set `0004-jsx-subset.md` fixes at four. A
/// command that cannot be expressed in those four is a command we do not have,
/// and adding a fifth op is a decision recorded in `0000-decisions.md` (D-035)
/// rather than a convenience taken here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Set one property. The inspector, a rename and a text edit are all this.
    Set {
        node: NodeId,
        key: String,
        value: String,
    },
    /// Set a property on several nodes at once: the inspector writing through
    /// a multi-selection. One command, so the whole write is **one undo step**
    /// that restores every node together; N separate `Set`s would take N
    /// presses to unwind a single gesture.
    ///
    /// Each entry carries its own value because a class rewrite merges into
    /// each node's *own* class list: two nodes given `gap-6` keep their
    /// different paddings. Lowers to one `SetProperty` per entry, so the op
    /// set stays at four (D-035) and merge semantics are unchanged.
    SetMany { sets: Vec<(NodeId, String, String)> },
    /// Create a node under a parent, with its initial properties.
    Insert {
        parent: NodeId,
        place: Place,
        props: Vec<(String, String)>,
    },
    /// Remove nodes and their subtrees.
    ///
    /// **Permanent.** A tombstone cannot be lifted (D-035), so undo re-creates
    /// rather than restores — see [`crate::history`].
    Remove { nodes: Vec<NodeId> },
    /// Reparent or reorder. Identity survives, which is why this is not
    /// remove-then-insert.
    Move {
        node: NodeId,
        parent: NodeId,
        place: Place,
    },
    /// One structural rewrite as **one history step**: new wrapper frames,
    /// reparents and reorders, and property writes, together. Convert to
    /// auto layout is this (0047): the wrappers, the child moves and the
    /// class writes must undo as a whole, because no person performed them
    /// separately.
    ///
    /// Everything lands *appended*: each insert becomes the last child of
    /// its parent, each move appends under its target, in the order listed.
    /// A caller wanting a specific final order lists the moves in it.
    /// Lowers to the same four ops as everything else (D-035).
    Restructure {
        /// New frames: `(parent, props)`, each appended under an existing
        /// parent. [`NodeRef::Inserted`] names them by position here.
        inserts: Vec<(NodeId, Vec<(String, String)>)>,
        /// `(node, new parent)`, applied in order, each appended last. A
        /// node may move at most once: the inverse returns it to where the
        /// command found it, and a second move would make that a lie.
        moves: Vec<(NodeRef, NodeRef)>,
        /// Property writes on existing nodes; a new frame's properties
        /// travel in its insert instead.
        sets: Vec<(NodeId, String, String)>,
    },
}

/// A node a [`Command::Restructure`] refers to: one the document already
/// holds, or one the command itself inserts, by position in its `inserts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRef {
    Existing(NodeId),
    Inserted(usize),
}

/// Why a command could not run.
///
/// Refusing is not an error path to be apologised for: a command checked against
/// the document before it produces ops is a command that cannot put the document
/// in a state merge has to be clever about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The node does not exist, or was removed.
    NoSuchNode(NodeId),
    /// The sibling named by [`Place`] is not a child of the parent.
    NotASibling(NodeId),
    /// Moving a node under itself or its own descendant. The result would be a
    /// cycle with no root, which is not a tree and cannot be drawn.
    WouldCycle(NodeId),
    /// A [`Command::Restructure`] that moves one node twice. The inverse
    /// returns each node to where the command found it, and a second move
    /// would make that inverse a lie.
    MovedTwice(NodeId),
    /// A command that would do nothing.
    Empty,
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoSuchNode(id) => write!(f, "node {id} does not exist"),
            Self::NotASibling(id) => write!(f, "node {id} is not a child of that parent"),
            Self::WouldCycle(id) => write!(f, "node {id} cannot contain itself"),
            Self::MovedTwice(id) => write!(f, "node {id} is moved twice in one command"),
            Self::Empty => write!(f, "this command would do nothing"),
        }
    }
}

/// Pick a fractional index for a placement among `siblings`.
///
/// Fractional indexing from day one (D-010): inserting between two nodes must
/// not renumber anything, or every concurrent insert becomes a conflict.
#[must_use]
pub fn index_for(place: &Place, siblings: &[(NodeId, FracIndex)]) -> Option<FracIndex> {
    let at = |i: usize| siblings.get(i).map(|(_, index)| index);
    match place {
        Place::First => Some(FracIndex::between(None, at(0))),
        Place::Last => Some(FracIndex::between(
            at(siblings.len().saturating_sub(1)),
            None,
        )),
        Place::Before(id) => {
            let position = siblings.iter().position(|(sibling, _)| sibling == id)?;
            let low = position.checked_sub(1).and_then(at);
            Some(FracIndex::between(low, at(position)))
        }
        Place::After(id) => {
            let position = siblings.iter().position(|(sibling, _)| sibling == id)?;
            Some(FracIndex::between(at(position), at(position + 1)))
        }
    }
}

/// Build the ops for a [`Command::Insert`] once the id and index are chosen.
#[must_use]
pub fn insert_ops(
    node: NodeId,
    parent: NodeId,
    index: FracIndex,
    props: &[(String, String)],
    mut stamp: impl FnMut() -> Stamp,
) -> Vec<Op> {
    let mut ops = vec![Op::InsertNode {
        node,
        parent,
        index,
        stamp: stamp(),
    }];
    for (key, value) in props {
        ops.push(Op::SetProperty {
            node,
            key: key.clone(),
            value: value.clone(),
            stamp: stamp(),
        });
    }
    ops
}

/// Whether two commands are the same continuous gesture.
///
/// Typing a layer name is dozens of `Set`s on one key and has to be **one** undo
/// step — `0008-collaboration.md` calls a commit per keystroke a useless log,
/// and the same is true of a history stack. Two `Set`s coalesce when they touch
/// the same node and key; nothing else ever does, because a merged insert or
/// remove would make undo mean something the user did not watch happen.
#[must_use]
pub fn coalesces(previous: &Command, next: &Command) -> bool {
    match (previous, next) {
        (
            Command::Set {
                node: a, key: ak, ..
            },
            Command::Set {
                node: b, key: bk, ..
            },
        ) => a == b && ak == bk,
        // A multi-select scrub is the same gesture as a single-field scrub:
        // it coalesces while it keeps touching the same nodes and keys, in
        // the same order. A selection change breaks the run, exactly like
        // focusing a different field does.
        (Command::SetMany { sets: a }, Command::SetMany { sets: b }) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|((an, ak, _), (bn, bk, _))| an == bn && ak == bk)
        }
        _ => false,
    }
}

/// A short description, for a tooltip or an undo menu entry.
#[must_use]
pub fn describe(command: &Command) -> String {
    match command {
        Command::Set { key, .. } => {
            let mut out = String::from("Set ");
            out.push_str(key);
            out
        }
        Command::SetMany { sets } => match sets.first() {
            Some((_, key, _)) => alloc::format!("Set {key} on {} nodes", sets.len()),
            None => String::from("Set nothing"),
        },
        Command::Insert { .. } => "Insert".to_string(),
        Command::Remove { nodes } if nodes.len() == 1 => "Delete".to_string(),
        Command::Remove { .. } => "Delete nodes".to_string(),
        Command::Move { .. } => "Move".to_string(),
        Command::Restructure { .. } => "Add auto layout".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn siblings() -> Vec<(NodeId, FracIndex)> {
        let a = FracIndex::middle();
        let b = FracIndex::between(Some(&a), None);
        let c = FracIndex::between(Some(&b), None);
        vec![(1, a), (2, b), (3, c)]
    }

    #[test]
    fn placing_first_sorts_before_every_sibling() {
        let siblings = siblings();
        let index = index_for(&Place::First, &siblings).expect("a first index");
        assert!(index < siblings[0].1, "{index:?} must precede the first");
    }

    #[test]
    fn placing_last_sorts_after_every_sibling() {
        let siblings = siblings();
        let index = index_for(&Place::Last, &siblings).expect("a last index");
        assert!(index > siblings[2].1, "{index:?} must follow the last");
    }

    #[test]
    fn placing_between_two_siblings_renumbers_nothing() {
        // The whole reason for fractional indexing (D-010): a new index is found
        // *between* the existing ones, so no concurrent insert has to be
        // rewritten and no two actors fight over a position.
        let siblings = siblings();
        let index = index_for(&Place::After(1), &siblings).expect("an index");
        assert!(index > siblings[0].1);
        assert!(index < siblings[1].1);
        // And the neighbours are untouched, which is the claim that matters.
        assert_eq!(siblings, self::siblings());
    }

    #[test]
    fn placing_relative_to_a_stranger_has_no_index() {
        assert!(index_for(&Place::Before(99), &siblings()).is_none());
        assert!(index_for(&Place::After(99), &siblings()).is_none());
    }

    #[test]
    fn placing_into_an_empty_parent_works_for_every_place() {
        for place in [Place::First, Place::Last] {
            assert!(index_for(&place, &[]).is_some(), "{place:?} into nothing");
        }
    }

    #[test]
    fn typing_on_one_key_coalesces_and_nothing_else_does() {
        let typing = |value: &str| Command::Set {
            node: 1,
            key: "prop:name".into(),
            value: value.into(),
        };
        assert!(coalesces(&typing("He"), &typing("Hea")));

        // A different key is a different gesture, even on the same node.
        let other = Command::Set {
            node: 1,
            key: "class".into(),
            value: "flex".into(),
        };
        assert!(!coalesces(&typing("He"), &other));

        // A different node is a different gesture.
        let elsewhere = Command::Set {
            node: 2,
            key: "prop:name".into(),
            value: "x".into(),
        };
        assert!(!coalesces(&typing("He"), &elsewhere));

        // Structural commands never merge: undo has to replay what the user
        // watched happen, one step at a time.
        let remove = Command::Remove { nodes: vec![1] };
        assert!(!coalesces(&remove, &remove));
        assert!(!coalesces(&typing("He"), &remove));
    }

    #[test]
    fn a_refusal_reads_as_a_sentence() {
        assert_eq!(Refusal::NoSuchNode(7).to_string(), "node 7 does not exist");
        assert_eq!(
            Refusal::WouldCycle(3).to_string(),
            "node 3 cannot contain itself"
        );
    }
}
