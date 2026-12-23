//! The op set. **Closed** — a fifth variant is a decision, not a convenience
//! (D-035).

use alloc::string::String;

use crate::frac::FracIndex;

/// Stable node identity. Survives moves, which is why ordering can be a separate
/// concern from identity.
pub type NodeId = u64;

/// Monotonic per-actor counter. Not a wall clock: clocks disagree and skew
/// silently, and a merge that depends on them is a merge that is wrong on one
/// machine only.
pub type Lamport = u64;

/// Who made the change. Breaks ties deterministically.
pub type Actor = u32;

/// `(lamport, actor)`. Total order, which is what makes last-writer-wins
/// well-defined rather than "whoever arrived last".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub lamport: Lamport,
    pub actor: Actor,
}

impl Stamp {
    #[must_use]
    pub const fn new(lamport: Lamport, actor: Actor) -> Self {
        Self { lamport, actor }
    }
}

/// The complete set of mutations a design document accepts.
///
/// Adding to this is a decision recorded in `0000-decisions.md`, because every
/// variant is something merge has to be correct about forever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Set one property on one node. Last writer wins, by [`Stamp`].
    SetProperty {
        node: NodeId,
        key: String,
        value: String,
        stamp: Stamp,
    },
    /// Attach a node under a parent at a fractional position.
    InsertNode {
        node: NodeId,
        parent: NodeId,
        index: FracIndex,
        stamp: Stamp,
    },
    /// Detach a node. Tombstoned, not erased: a concurrent edit to a removed node
    /// must not resurrect it.
    RemoveNode { node: NodeId, stamp: Stamp },
    /// Reparent or reorder. Separate from insert because identity survives a move.
    MoveNode {
        node: NodeId,
        parent: NodeId,
        index: FracIndex,
        stamp: Stamp,
    },
}

impl Op {
    #[must_use]
    pub const fn stamp(&self) -> Stamp {
        match self {
            Self::SetProperty { stamp, .. }
            | Self::InsertNode { stamp, .. }
            | Self::RemoveNode { stamp, .. }
            | Self::MoveNode { stamp, .. } => *stamp,
        }
    }

    #[must_use]
    pub const fn node(&self) -> NodeId {
        match self {
            Self::SetProperty { node, .. }
            | Self::InsertNode { node, .. }
            | Self::RemoveNode { node, .. }
            | Self::MoveNode { node, .. } => *node,
        }
    }
}
