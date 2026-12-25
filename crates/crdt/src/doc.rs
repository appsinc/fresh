//! The document: a map of nodes, each a bag of last-writer-wins properties, plus
//! a tombstone set and a parent/order relation.
//!
//! Merge is **commutative, associative and idempotent** by construction: every
//! op carries a [`Stamp`], and applying an op only ever keeps the larger stamp.
//! That is what makes replaying ops in any order converge, which is the property
//! the suite in `tests/` actually checks.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::frac::FracIndex;
use crate::op::{NodeId, Op, Stamp};

/// Where a node sits: under whom, and in what order among its siblings.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placement {
    parent: NodeId,
    index: FracIndex,
    stamp: Stamp,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// `node -> key -> (value, stamp)`. The stamp is what decides a conflict.
    props: BTreeMap<NodeId, BTreeMap<String, (String, Stamp)>>,
    placement: BTreeMap<NodeId, Placement>,
    /// Removed nodes, with the stamp that removed them. Tombstones, not erasure:
    /// a concurrent edit arriving late must not resurrect a deleted node.
    removed: BTreeMap<NodeId, Stamp>,
}

impl Document {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply one op. Order-independent: the same set of ops in any order yields
    /// the same document.
    pub fn apply(&mut self, op: &Op) {
        let stamp = op.stamp();

        // **A tombstone is permanent.** Once a node is removed, every op on it is
        // ignored regardless of stamp.
        //
        // The obvious alternative — let a later-stamped edit through — is not
        // convergent, and the property suite found it immediately: applying
        // `[insert@5, remove@0]` in one order wipes the node, and in the other
        // the insert is blocked but a later edit re-adds state the first order
        // had erased. Two replicas, same ops, different documents, nobody told.
        //
        // Permanence makes the result depend only on *whether* a remove exists
        // in the set, which is order-independent by construction.
        //
        // The cost is real and recorded: **undo cannot resurrect a removed
        // node.** Re-creating one means a new `NodeId`, or a fifth op — and a
        // fifth op is a decision, not a convenience (D-035).
        if self.removed.contains_key(&op.node()) {
            if let Op::RemoveNode { node, .. } = op {
                // Keep the largest stamp so two concurrent removes agree.
                let keep = self.removed.get(node).is_none_or(|prior| stamp > *prior);
                if keep {
                    self.removed.insert(*node, stamp);
                }
            }
            return;
        }

        match op {
            Op::SetProperty {
                node, key, value, ..
            } => {
                let entry = self.props.entry(*node).or_default();
                // Tie-break on the value, not just the stamp. Two writes sharing a
                // stamp are pathological — an actor's lamport is monotonic — but
                // merge has to be total, and "whichever arrived first" is not a
                // rule, it is an accident. The property suite found this.
                let incoming = (stamp, value.as_str());
                match entry.get(key) {
                    Some((prior_value, prior_stamp))
                        if (*prior_stamp, prior_value.as_str()) >= incoming => {}
                    _ => {
                        entry.insert(key.clone(), (value.clone(), stamp));
                    }
                }
            }
            Op::InsertNode {
                node,
                parent,
                index,
                ..
            }
            | Op::MoveNode {
                node,
                parent,
                index,
                ..
            } => {
                // Same reasoning: compare the whole placement, so two equally
                // stamped placements resolve identically on every replica.
                let incoming = (stamp, *parent, index);
                match self.placement.get(node) {
                    Some(prior) if (prior.stamp, prior.parent, &prior.index) >= incoming => {}
                    _ => {
                        self.placement.insert(
                            *node,
                            Placement {
                                parent: *parent,
                                index: index.clone(),
                                stamp,
                            },
                        );
                    }
                }
            }
            Op::RemoveNode { node, .. } => {
                self.removed.insert(*node, stamp);
                self.placement.remove(node);
                self.props.remove(node);
            }
        }
    }

    pub fn apply_all<'a>(&mut self, ops: impl IntoIterator<Item = &'a Op>) {
        for op in ops {
            self.apply(op);
        }
    }

    #[must_use]
    pub fn get(&self, node: NodeId, key: &str) -> Option<&str> {
        self.props.get(&node)?.get(key).map(|(v, _)| v.as_str())
    }

    #[must_use]
    pub fn is_removed(&self, node: NodeId) -> bool {
        self.removed.contains_key(&node)
    }

    /// Children of `parent`, in fractional-index order. Ties break on node id so
    /// two replicas that genuinely assigned the same index still agree.
    #[must_use]
    pub fn children(&self, parent: NodeId) -> Vec<NodeId> {
        let mut kids: Vec<(&FracIndex, NodeId)> = self
            .placement
            .iter()
            .filter(|(_, p)| p.parent == parent)
            .map(|(id, p)| (&p.index, *id))
            .collect();
        kids.sort_unstable();
        kids.into_iter().map(|(_, id)| id).collect()
    }

    #[must_use]
    pub fn nodes(&self) -> BTreeSet<NodeId> {
        self.placement.keys().copied().collect()
    }

    /// Where a node sits: its parent and its fractional index.
    ///
    /// Needed to build the inverse of a move, and to re-create a subtree when a
    /// delete is undone. Both have to be read *before* the edit, because the
    /// document keeps only what is currently true.
    #[must_use]
    pub fn placement(&self, node: NodeId) -> Option<(NodeId, FracIndex)> {
        self.placement
            .get(&node)
            .map(|p| (p.parent, p.index.clone()))
    }

    /// Every property on a node, by key, without the stamps.
    ///
    /// The stamps are deliberately not exposed: they are merge's business, and a
    /// caller that could read one would be tempted to reason about ordering
    /// itself rather than letting `apply` decide.
    #[must_use]
    pub fn properties(&self, node: NodeId) -> Vec<(String, String)> {
        self.props.get(&node).map_or_else(Vec::new, |keys| {
            keys.iter()
                .map(|(key, (value, _))| (key.clone(), value.clone()))
                .collect()
        })
    }
}
