//! Lowering for [`Command::Restructure`]: the one compound command.
//!
//! Split from `editor.rs` at the 800-line cap; a child module of `editor` so
//! it reaches the same private state `lower` does. The work here is keeping a
//! *shadow* of the tree while the steps are checked: ops are not applied
//! until the whole command is valid, so a move into a wrapper that only
//! exists two steps earlier has to be resolved against what the document
//! *will* hold, never what it holds now.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crdt::{FracIndex, NodeId, Op};

use super::{Editor, Lowered};
use crate::command::{NodeRef, Refusal, insert_ops};

/// What the shadow knows while steps are checked: where everything will be
/// once the steps so far have run.
struct Shadow {
    /// Ids minted for the inserts, in order.
    minted: Vec<NodeId>,
    /// Placements the steps have changed so far. The document answers
    /// anything not listed here.
    parents: BTreeMap<NodeId, NodeId>,
    /// The last child index under each parent the steps have appended to.
    tails: BTreeMap<NodeId, FracIndex>,
}

impl Shadow {
    fn resolve(&self, reference: NodeRef) -> Result<NodeId, Refusal> {
        match reference {
            NodeRef::Existing(id) => Ok(id),
            NodeRef::Inserted(index) => self
                .minted
                .get(index)
                .copied()
                .ok_or(Refusal::NoSuchNode(index as NodeId)),
        }
    }
}

/// Lower a restructure. See [`Command::Restructure`] for the contract.
///
/// [`Command::Restructure`]: crate::Command::Restructure
pub(super) fn lower(
    editor: &mut Editor,
    inserts: &[(NodeId, Vec<(String, String)>)],
    moves: &[(NodeRef, NodeRef)],
    sets: &[(NodeId, String, String)],
) -> Result<Lowered, Refusal> {
    if inserts.is_empty() && moves.is_empty() && sets.is_empty() {
        return Err(Refusal::Empty);
    }
    let mut shadow = Shadow {
        minted: Vec::with_capacity(inserts.len()),
        parents: BTreeMap::new(),
        tails: BTreeMap::new(),
    };
    let mut ops: Vec<Op> = Vec::new();
    // One inverse list per step, reversed at the end: undo puts properties
    // back, returns every moved node to where the command found it, and only
    // then removes the wrappers, which by that point are empty.
    let mut undo_steps: Vec<Vec<Op>> = Vec::new();

    for (parent, props) in inserts {
        if !editor.is_live(*parent) {
            return Err(Refusal::NoSuchNode(*parent));
        }
        let index = append(editor, &mut shadow, *parent);
        let node = editor.mint();
        let mut clock = editor.clock;
        ops.extend(insert_ops(node, *parent, index, props, || {
            clock += 1;
            crdt::Stamp::new(clock, editor.actor)
        }));
        editor.clock = clock;
        undo_steps.push(vec![Op::RemoveNode {
            node,
            stamp: editor.stamp(),
        }]);
        shadow.minted.push(node);
        shadow.parents.insert(node, *parent);
    }

    let mut moved: Vec<NodeId> = Vec::new();
    for (node_ref, parent_ref) in moves {
        let node = shadow.resolve(*node_ref)?;
        let parent = shadow.resolve(*parent_ref)?;
        if let NodeRef::Existing(id) = node_ref
            && !editor.is_live(*id)
        {
            return Err(Refusal::NoSuchNode(*id));
        }
        if let NodeRef::Existing(id) = parent_ref
            && !editor.is_live(*id)
        {
            return Err(Refusal::NoSuchNode(*id));
        }
        if node == parent || is_ancestor(editor, &shadow, node, parent) {
            return Err(Refusal::WouldCycle(node));
        }
        if moved.contains(&node) {
            return Err(Refusal::MovedTwice(node));
        }
        moved.push(node);
        let index = append(editor, &mut shadow, parent);
        let stamp = editor.stamp();
        ops.push(Op::MoveNode {
            node,
            parent,
            index,
            stamp,
        });
        // A node that existed goes back to where the command found it; a
        // wrapper needs no return trip, because the inverse removes it.
        if matches!(node_ref, NodeRef::Existing(_)) {
            let (old_parent, old_index) =
                editor.placement_of(node).ok_or(Refusal::NoSuchNode(node))?;
            undo_steps.push(vec![Op::MoveNode {
                node,
                parent: old_parent,
                index: old_index,
                stamp,
            }]);
        } else {
            undo_steps.push(Vec::new());
        }
        shadow.parents.insert(node, parent);
    }

    for (node, key, value) in sets {
        if !editor.is_live(*node) {
            return Err(Refusal::NoSuchNode(*node));
        }
        let prior = editor
            .document
            .get(*node, key)
            .map(ToOwned::to_owned)
            .unwrap_or_default();
        let stamp = editor.stamp();
        ops.push(Op::SetProperty {
            node: *node,
            key: key.clone(),
            value: value.clone(),
            stamp,
        });
        undo_steps.push(vec![Op::SetProperty {
            node: *node,
            key: key.clone(),
            value: prior,
            stamp,
        }]);
    }

    let inverse: Vec<Op> = undo_steps.into_iter().rev().flatten().collect();
    Ok((ops, inverse, Vec::new()))
}

/// The index that appends under `parent`, given everything appended so far.
fn append(editor: &Editor, shadow: &mut Shadow, parent: NodeId) -> FracIndex {
    let tail = shadow.tails.get(&parent).cloned().or_else(|| {
        editor
            .children(parent)
            .last()
            .and_then(|last| editor.placement_of(*last))
            .map(|(_, index)| index)
    });
    let index = FracIndex::between(tail.as_ref(), None);
    shadow.tails.insert(parent, index.clone());
    index
}

/// Whether `ancestor` sits at or above `node` once the steps so far have
/// run: the shadow's placements first, the document for the rest.
fn is_ancestor(editor: &Editor, shadow: &Shadow, ancestor: NodeId, node: NodeId) -> bool {
    let mut current = node;
    let bound = editor.document.nodes().len() + shadow.minted.len() + 1;
    for _ in 0..bound {
        if current == ancestor {
            return true;
        }
        current = match shadow.parents.get(&current) {
            Some(parent) => *parent,
            None => match editor.placement_of(current) {
                Some((parent, _)) => parent,
                None => return false,
            },
        };
    }
    false
}
