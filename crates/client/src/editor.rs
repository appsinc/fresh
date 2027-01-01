//! The editor: one document, one actor, one way in.
//!
//! Every mutation arrives as a [`Command`], is checked against the document it
//! will run on, and lowers to ops. The document is private — there is no method
//! that hands out a mutable reference to it — so "all edits go through commands"
//! is a fact about the type rather than a convention a caller has to keep.
//!
//! Ops from elsewhere arrive through [`Editor::receive`], which applies them and
//! records nothing. That single asymmetry is what makes undo presence-aware.

use alloc::vec;
use alloc::vec::Vec;

use crdt::{Actor, Document, FracIndex, Lamport, NodeId, Op, Stamp};

use crate::command::{Command, Place, Refusal, coalesces, index_for, insert_ops};
use crate::history::{Entry, History};
use crate::selection::Selection;

/// What an edit changed, for the caller to react to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// The ops that went into the document. Hand these to sync.
    pub ops: Vec<Op>,
    /// Nodes re-created under new ids, old to new.
    pub remap: Vec<(NodeId, NodeId)>,
}

/// What a command lowers to: the ops to apply, the ops that undo them, and any
/// ids that had to be re-minted.
type Lowered = (Vec<Op>, Vec<Op>, Vec<(NodeId, NodeId)>);

/// The whole client-side editing state.
#[derive(Debug)]
pub struct Editor {
    document: Document,
    actor: Actor,
    clock: Lamport,
    /// The next node id this actor will mint.
    ///
    /// Ids are `(counter << 32) | actor`, so two actors inserting at the same
    /// moment cannot collide — and they cannot, because the actor occupies the
    /// low bits of every id either of them can produce.
    next: u64,
    selection: Selection,
    history: History,
}

impl Editor {
    #[must_use]
    pub fn new(actor: Actor) -> Self {
        Self {
            document: Document::new(),
            actor,
            clock: 0,
            next: 1,
            selection: Selection::new(),
            history: History::new(),
        }
    }

    #[must_use]
    pub const fn actor(&self) -> Actor {
        self.actor
    }

    /// Read-only access. There is deliberately no mutable counterpart: the only
    /// way to change the document is a command.
    #[must_use]
    pub const fn document(&self) -> &Document {
        &self.document
    }

    #[must_use]
    pub const fn selection(&self) -> &Selection {
        &self.selection
    }

    pub const fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    #[must_use]
    pub const fn history(&self) -> &History {
        &self.history
    }

    /// Forget the undo stack, keeping the document.
    ///
    /// For seeding: a document built by running commands has every one of them
    /// on the stack, so without this the first undo a user presses starts
    /// deleting content they never created.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// A stamp from this actor, one lamport further on.
    fn stamp(&mut self) -> Stamp {
        self.clock += 1;
        Stamp::new(self.clock, self.actor)
    }

    /// A node id nobody else can mint.
    fn mint(&mut self) -> NodeId {
        let id = (self.next << 32) | u64::from(self.actor);
        self.next += 1;
        id
    }

    /// Whether a node is present and not removed.
    #[must_use]
    pub fn is_live(&self, node: NodeId) -> bool {
        node == ROOT || (!self.document.is_removed(node) && self.document.nodes().contains(&node))
    }

    /// Children of a node, in document order.
    #[must_use]
    pub fn children(&self, parent: NodeId) -> Vec<NodeId> {
        self.document.children(parent)
    }

    /// Ops that arrived from somebody else.
    ///
    /// Applied, and **never recorded**. This is the whole of presence-aware
    /// undo: our stack cannot contain a collaborator's op because nothing on
    /// this path touches it.
    pub fn receive<'a>(&mut self, ops: impl IntoIterator<Item = &'a Op>) {
        for op in ops {
            // Keep our lamport ahead of anything we have seen, so our next edit
            // sorts after it rather than mysteriously losing to it.
            self.clock = self.clock.max(op.stamp().lamport);
            // **And our counter ahead of any id we already minted.** A session
            // that reopens a document it wrote earlier starts its counter at
            // one, so the ids it is about to mint are the ids already in the
            // document -- and an `InsertNode` carrying an existing id does not
            // fail, it replaces. That destroyed a real file: the page a
            // migration created took the first frame's id, and with it the
            // frame's tag, name, class and the theme variables on it.
            self.observe(op.node());
            self.document.apply(op);
        }
        self.prune_selection();
    }

    /// Push the id counter past `node` when it is one of ours.
    ///
    /// Only ours: another actor occupies the low bits of every id it can
    /// produce, so its counter can never collide with this one's, and jumping
    /// for it would waste the range for nothing.
    fn observe(&mut self, node: NodeId) {
        if node & 0xFFFF_FFFF == u64::from(self.actor) {
            self.next = self.next.max((node >> 32) + 1);
        }
    }

    /// Run a command.
    ///
    /// # Errors
    /// A [`Refusal`] when the command does not make sense against this document.
    /// Nothing is applied and nothing is recorded in that case.
    pub fn run(&mut self, command: Command) -> Result<Applied, Refusal> {
        let before = self.selection.clone();
        let (ops, inverse, remap) = self.lower(&command)?;

        self.document.apply_all(&ops);
        self.selection.remap(&remap);
        self.prune_selection();

        let entry = Entry {
            command,
            ops: ops.clone(),
            inverse,
            selection: before,
            remap: remap.clone(),
        };
        // A continuous gesture folds into the step it continues.
        let merged = self
            .history
            .peek_undo()
            .is_some_and(|last| coalesces(&last.command, &entry.command));
        if merged {
            self.history.coalesce_into_last(entry);
        } else {
            self.history.record(entry);
        }

        Ok(Applied { ops, remap })
    }

    /// Undo this actor's most recent edit.
    ///
    /// Returns `None` when there is nothing to undo. The ops returned are new
    /// ops with new stamps — there is no rewind, because a replica that
    /// un-applied an op locally would diverge from one that never saw it.
    pub fn undo(&mut self) -> Option<Applied> {
        let entry = self.history.pop_undo()?;

        // The inverse was built against the ids that existed when the edit was
        // made. A remove's inverse re-creates under fresh ids, so it is rebuilt
        // here rather than replayed.
        let (ops, remap) = self.restamp(&entry.inverse);

        // Snapshot anything this undo is about to destroy, *before* it does.
        //
        // Redoing an insert must restore the node as it was when the undo took
        // it, not as it was when it was first created. Replaying the original
        // insert ops loses every property written since — including ones a
        // collaborator wrote, which is how their work would disappear into our
        // undo stack.
        let restore = self.snapshot_removals(&ops);
        self.document.apply_all(&ops);

        self.selection = entry.selection.clone();
        self.selection.remap(&remap);
        self.prune_selection();

        // Every *other* entry still names the ids this undo replaced. Rewrite
        // the whole of history before pushing, or a later redo inserts a child
        // under a tombstone.
        self.history.remap_all(&remap, |ops| rewrite(ops, &remap));

        let redo_ops = if restore.is_empty() {
            rewrite(&entry.ops, &remap)
        } else {
            // The capture carries everything the undo removed: the subtree,
            // its properties, its placements. What it cannot carry is the
            // part of the original command that touched *other* nodes: a
            // class write on a surviving frame, a reorder of a sibling
            // (`Command::Restructure` does both beside its inserts). Keep
            // those, and drop only the ops the capture supersedes.
            let captured: Vec<NodeId> = restore
                .iter()
                .filter_map(|op| match op {
                    Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
                .collect();
            let mut redo = restore;
            redo.extend(
                rewrite(&entry.ops, &remap)
                    .into_iter()
                    .filter(|op| !captured.contains(&op.node())),
            );
            redo
        };
        let redo_inverse = rewrite(&entry.inverse, &remap);
        self.history.pushed_redo(Entry {
            ops: redo_ops,
            inverse: redo_inverse,
            remap: remap.clone(),
            ..entry
        });

        Some(Applied { ops, remap })
    }

    /// Redo the most recently undone edit.
    pub fn redo(&mut self) -> Option<Applied> {
        let entry = self.history.pop_redo()?;
        let (ops, remap) = self.restamp(&entry.ops);
        // Same reasoning in the other direction: redoing a delete has to be
        // undoable back to the state the delete actually took.
        let restore = self.snapshot_removals(&ops);
        self.document.apply_all(&ops);

        self.selection.remap(&remap);
        self.prune_selection();

        self.history.remap_all(&remap, |ops| rewrite(ops, &remap));

        let undo_ops = rewrite(&entry.ops, &remap);
        let undo_inverse = if restore.is_empty() {
            rewrite(&entry.inverse, &remap)
        } else {
            restore
        };
        self.history.pushed_undo(Entry {
            ops: undo_ops,
            inverse: undo_inverse,
            remap: remap.clone(),
            ..entry
        });

        Some(Applied { ops, remap })
    }

    /// Give a set of ops fresh stamps, and fresh ids where the old ones are
    /// tombstoned.
    ///
    /// The second half is the consequence of permanence: an `InsertNode` naming
    /// a removed node is ignored by the document, so re-creating means minting.
    fn restamp(&mut self, ops: &[Op]) -> (Vec<Op>, Vec<(NodeId, NodeId)>) {
        let mut remap: Vec<(NodeId, NodeId)> = Vec::new();

        // First pass: anything being inserted whose id is already tombstoned
        // needs a new one, and so does everything beneath it.
        for op in ops {
            if let Op::InsertNode { node, .. } = op
                && self.document.is_removed(*node)
            {
                let fresh = self.mint();
                remap.push((*node, fresh));
            }
        }

        let translate = |id: NodeId| -> NodeId {
            remap
                .iter()
                .find(|(old, _)| *old == id)
                .map_or(id, |(_, new)| *new)
        };

        let mut out = Vec::with_capacity(ops.len());
        for op in ops {
            self.clock += 1;
            let stamp = Stamp::new(self.clock, self.actor);
            out.push(match op {
                Op::SetProperty {
                    node, key, value, ..
                } => Op::SetProperty {
                    node: translate(*node),
                    key: key.clone(),
                    value: value.clone(),
                    stamp,
                },
                Op::InsertNode {
                    node,
                    parent,
                    index,
                    ..
                } => Op::InsertNode {
                    node: translate(*node),
                    parent: translate(*parent),
                    index: index.clone(),
                    stamp,
                },
                Op::MoveNode {
                    node,
                    parent,
                    index,
                    ..
                } => Op::MoveNode {
                    node: translate(*node),
                    parent: translate(*parent),
                    index: index.clone(),
                    stamp,
                },
                Op::RemoveNode { node, .. } => Op::RemoveNode {
                    node: translate(*node),
                    stamp,
                },
            });
        }
        (out, remap)
    }

    /// Check a command and produce what it lowers to.
    fn lower(&mut self, command: &Command) -> Result<Lowered, Refusal> {
        match command {
            Command::Set { node, key, value } => {
                if !self.is_live(*node) {
                    return Err(Refusal::NoSuchNode(*node));
                }
                // The inverse has to be built now: the document keeps only the
                // current value, so after the write the old one is gone.
                let prior = self
                    .document
                    .get(*node, key)
                    .map(alloc::borrow::ToOwned::to_owned);
                let stamp = self.stamp();
                let ops = vec![Op::SetProperty {
                    node: *node,
                    key: key.clone(),
                    value: value.clone(),
                    stamp,
                }];
                let inverse = match prior {
                    Some(prior) => vec![Op::SetProperty {
                        node: *node,
                        key: key.clone(),
                        value: prior,
                        stamp,
                    }],
                    // The key did not exist. There is no op for "unset", so the
                    // honest inverse is the empty string — recorded here rather
                    // than hidden, because it is a real limitation of a four-op
                    // set and a fifth op is a decision (D-035).
                    None => vec![Op::SetProperty {
                        node: *node,
                        key: key.clone(),
                        value: alloc::string::String::new(),
                        stamp,
                    }],
                };
                Ok((ops, inverse, Vec::new()))
            }

            Command::SetMany { sets } => {
                if sets.is_empty() {
                    return Err(Refusal::Empty);
                }
                // All or nothing: a batch that half-applied would leave a
                // selection the user believes they edited together in two
                // different states, and the inverse below could not honestly
                // describe what happened.
                for (node, _, _) in sets {
                    if !self.is_live(*node) {
                        return Err(Refusal::NoSuchNode(*node));
                    }
                }
                let mut ops = Vec::with_capacity(sets.len());
                let mut inverse = Vec::with_capacity(sets.len());
                for (node, key, value) in sets {
                    // The same bargain as `Set`: a key that did not exist
                    // inverts to the empty string, recorded rather than
                    // hidden (D-035).
                    let prior = self
                        .document
                        .get(*node, key)
                        .map(alloc::borrow::ToOwned::to_owned)
                        .unwrap_or_default();
                    let stamp = self.stamp();
                    ops.push(Op::SetProperty {
                        node: *node,
                        key: key.clone(),
                        value: value.clone(),
                        stamp,
                    });
                    inverse.push(Op::SetProperty {
                        node: *node,
                        key: key.clone(),
                        value: prior,
                        stamp,
                    });
                }
                Ok((ops, inverse, Vec::new()))
            }

            Command::Insert {
                parent,
                place,
                props,
            } => {
                if !self.is_live(*parent) {
                    return Err(Refusal::NoSuchNode(*parent));
                }
                let siblings = self.sibling_indices(*parent);
                let index = index_for(place, &siblings).ok_or(match place {
                    Place::Before(id) | Place::After(id) => Refusal::NotASibling(*id),
                    _ => Refusal::Empty,
                })?;
                let node = self.mint();
                let mut clock = self.clock;
                let ops = insert_ops(node, *parent, index, props, || {
                    clock += 1;
                    Stamp::new(clock, self.actor)
                });
                self.clock = clock;
                let inverse = vec![Op::RemoveNode {
                    node,
                    stamp: self.stamp(),
                }];
                Ok((ops, inverse, Vec::new()))
            }

            Command::Remove { nodes } => {
                if nodes.is_empty() {
                    return Err(Refusal::Empty);
                }
                for node in nodes {
                    if !self.is_live(*node) {
                        return Err(Refusal::NoSuchNode(*node));
                    }
                }
                // The inverse re-creates the whole subtree, which means reading
                // it before it is gone.
                let mut inverse = Vec::new();
                for node in nodes {
                    self.capture(*node, &mut inverse);
                }
                // Remove the whole subtree, deepest first. `RemoveNode`
                // tombstones exactly the node it names, so removing only the
                // root of a subtree leaves every descendant live with its
                // placement pointing at a tombstone — unreachable from the
                // document and still answering `is_live`, which is how a
                // deleted frame's children stay selectable.
                let mut doomed = Vec::new();
                for node in nodes {
                    self.subtree(*node, &mut doomed);
                }
                let mut ops = Vec::new();
                for node in doomed.iter().rev() {
                    ops.push(Op::RemoveNode {
                        node: *node,
                        stamp: self.stamp(),
                    });
                }
                Ok((ops, inverse, Vec::new()))
            }

            Command::Move {
                node,
                parent,
                place,
            } => {
                if !self.is_live(*node) {
                    return Err(Refusal::NoSuchNode(*node));
                }
                if !self.is_live(*parent) {
                    return Err(Refusal::NoSuchNode(*parent));
                }
                if *node == *parent || self.is_ancestor(*node, *parent) {
                    return Err(Refusal::WouldCycle(*node));
                }
                let siblings = self.sibling_indices(*parent);
                let index = index_for(place, &siblings).ok_or(match place {
                    Place::Before(id) | Place::After(id) => Refusal::NotASibling(*id),
                    _ => Refusal::Empty,
                })?;
                let (old_parent, old_index) =
                    self.placement_of(*node).ok_or(Refusal::NoSuchNode(*node))?;
                let stamp = self.stamp();
                let ops = vec![Op::MoveNode {
                    node: *node,
                    parent: *parent,
                    index,
                    stamp,
                }];
                let inverse = vec![Op::MoveNode {
                    node: *node,
                    parent: old_parent,
                    index: old_index,
                    stamp,
                }];
                Ok((ops, inverse, Vec::new()))
            }

            Command::Restructure {
                inserts,
                moves,
                sets,
            } => restructure::lower(self, inserts, moves, sets),
        }
    }

    /// Ops that would re-create whatever `ops` is about to remove.
    ///
    /// Read before the removal lands, because afterwards the document keeps
    /// only a tombstone and there is nothing left to capture. Only nodes named
    /// by a `RemoveNode` in `ops` are captured: a child moved out of a wrapper
    /// before the wrapper is removed (as in `Command::Restructure`'s inverse)
    /// is still under the wrapper at snapshot time, so capturing the whole
    /// subtree would emit spurious `InsertNode` and stale `SetProperty` ops
    /// for live nodes on redo.
    fn snapshot_removals(&self, ops: &[Op]) -> Vec<Op> {
        let mut removed: Vec<NodeId> = Vec::new();
        for op in ops {
            if let Op::RemoveNode { node, .. } = op
                && self.is_live(*node)
                && !removed.contains(node)
            {
                removed.push(*node);
            }
        }
        let mut out = Vec::new();
        for &node in &removed {
            let parent_removed = self
                .placement_of(node)
                .is_some_and(|(parent, _)| removed.contains(&parent));
            if !parent_removed {
                self.capture_in(node, &removed, &mut out);
            }
        }
        out
    }

    /// A node and every descendant, parents before children.
    fn subtree(&self, node: NodeId, out: &mut Vec<NodeId>) {
        out.push(node);
        for child in self.document.children(node) {
            self.subtree(child, out);
        }
    }

    /// Ops that would re-create `node` and everything under it.
    fn capture(&self, node: NodeId, out: &mut Vec<Op>) {
        let Some((parent, index)) = self.placement_of(node) else {
            return;
        };
        let placeholder = Stamp::new(0, self.actor);
        out.push(Op::InsertNode {
            node,
            parent,
            index,
            stamp: placeholder,
        });
        for (key, value) in self.properties(node) {
            out.push(Op::SetProperty {
                node,
                key,
                value,
                stamp: placeholder,
            });
        }
        for child in self.document.children(node) {
            self.capture(child, out);
        }
    }

    /// Ops that would re-create `node`, recursing only into children also
    /// listed in `include`.
    fn capture_in(&self, node: NodeId, include: &[NodeId], out: &mut Vec<Op>) {
        let Some((parent, index)) = self.placement_of(node) else {
            return;
        };
        let placeholder = Stamp::new(0, self.actor);
        out.push(Op::InsertNode {
            node,
            parent,
            index,
            stamp: placeholder,
        });
        for (key, value) in self.properties(node) {
            out.push(Op::SetProperty {
                node,
                key,
                value,
                stamp: placeholder,
            });
        }
        for child in self.document.children(node) {
            if include.contains(&child) {
                self.capture_in(child, include, out);
            }
        }
    }

    /// Every property on a node.
    ///
    /// `Document` exposes `get` by key rather than an iterator, so the keys come
    /// from the document's own view of the node.
    fn properties(&self, node: NodeId) -> Vec<(alloc::string::String, alloc::string::String)> {
        self.document.properties(node)
    }

    fn placement_of(&self, node: NodeId) -> Option<(NodeId, FracIndex)> {
        self.document.placement(node)
    }

    fn sibling_indices(&self, parent: NodeId) -> Vec<(NodeId, FracIndex)> {
        self.document
            .children(parent)
            .into_iter()
            .filter_map(|child| self.placement_of(child).map(|(_, index)| (child, index)))
            .collect()
    }

    /// Whether `ancestor` is at or above `node`.
    fn is_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = node;
        // Bounded by the node count, so a corrupt placement cannot spin here.
        for _ in 0..self.document.nodes().len().saturating_add(1) {
            if current == ancestor {
                return true;
            }
            match self.placement_of(current) {
                Some((parent, _)) => current = parent,
                None => return false,
            }
        }
        false
    }

    fn prune_selection(&mut self) {
        let live: Vec<NodeId> = self
            .selection
            .nodes()
            .iter()
            .copied()
            .filter(|node| self.is_live(*node))
            .collect();
        self.selection.set(live);
    }
}

/// The document root. Not a node anyone can remove.
pub const ROOT: NodeId = 0;

/// Rewrite the node ids in a set of ops through a mapping.
fn rewrite(ops: &[Op], remap: &[(NodeId, NodeId)]) -> Vec<Op> {
    if remap.is_empty() {
        return ops.to_vec();
    }
    let translate = |id: NodeId| -> NodeId {
        remap
            .iter()
            .find(|(old, _)| *old == id)
            .map_or(id, |(_, new)| *new)
    };
    ops.iter()
        .map(|op| match op {
            Op::SetProperty {
                node,
                key,
                value,
                stamp,
            } => Op::SetProperty {
                node: translate(*node),
                key: key.clone(),
                value: value.clone(),
                stamp: *stamp,
            },
            Op::InsertNode {
                node,
                parent,
                index,
                stamp,
            } => Op::InsertNode {
                node: translate(*node),
                parent: translate(*parent),
                index: index.clone(),
                stamp: *stamp,
            },
            Op::MoveNode {
                node,
                parent,
                index,
                stamp,
            } => Op::MoveNode {
                node: translate(*node),
                parent: translate(*parent),
                index: index.clone(),
                stamp: *stamp,
            },
            Op::RemoveNode { node, stamp } => Op::RemoveNode {
                node: translate(*node),
                stamp: *stamp,
            },
        })
        .collect()
}

#[path = "restructure.rs"]
mod restructure;

#[cfg(test)]
#[path = "editor_id_tests.rs"]
mod editor_id_tests;

#[cfg(test)]
#[path = "batch_tests.rs"]
mod batch_tests;

#[cfg(test)]
#[path = "restructure_tests.rs"]
mod restructure_tests;
