//! **The deliverable** (D-035).
//!
//! A CRDT bug is data loss, and it is silent: two editors drift apart and neither
//! is told. Example-based tests cannot find that, because the failing interleaving
//! is never the one you thought to write down. So convergence is asserted over
//! randomly generated op sets and random orderings.
//!
//! Nothing else in `crates/crdt` ships until this is green.

use crdt::{Document, FracIndex, Op, Stamp};
use proptest::prelude::*;

/// Small domains on purpose. Collisions are the interesting case — a generator
/// that rarely produces two writes to the same property proves almost nothing.
fn op_strategy() -> impl Strategy<Value = Op> {
    let node = 0u64..4;
    let actor = 0u32..3;
    let lamport = 0u64..6;
    let key = prop::sample::select(vec!["fill", "w", "h"]);
    let value = prop::sample::select(vec!["a", "b", "c"]);

    prop_oneof![
        (node.clone(), key, value, lamport.clone(), actor.clone()).prop_map(
            |(node, key, value, lamport, actor)| Op::SetProperty {
                node,
                key: key.to_string(),
                value: value.to_string(),
                stamp: Stamp::new(lamport, actor),
            }
        ),
        (
            node.clone(),
            node.clone(),
            0usize..4,
            lamport.clone(),
            actor.clone()
        )
            .prop_map(|(n, parent, slot, lamport, actor)| Op::InsertNode {
                node: n,
                parent: parent + 100,
                index: nth_index(slot),
                stamp: Stamp::new(lamport, actor),
            }),
        (
            node.clone(),
            node.clone(),
            0usize..4,
            lamport.clone(),
            actor.clone()
        )
            .prop_map(|(n, parent, slot, lamport, actor)| Op::MoveNode {
                node: n,
                parent: parent + 100,
                index: nth_index(slot),
                stamp: Stamp::new(lamport, actor),
            }),
        (node, lamport, actor).prop_map(|(node, lamport, actor)| Op::RemoveNode {
            node,
            stamp: Stamp::new(lamport, actor),
        }),
    ]
}

fn nth_index(slot: usize) -> FracIndex {
    let mut idx = FracIndex::middle();
    for _ in 0..slot {
        idx = FracIndex::between(Some(&idx), None);
    }
    idx
}

proptest! {
    /// **Commutativity.** Two replicas that saw the same ops in different orders
    /// must hold the same document. This is the property that, if broken, loses
    /// someone's work without telling them.
    #[test]
    fn any_ordering_converges(ops in prop::collection::vec(op_strategy(), 0..24), seed in any::<u64>()) {
        let mut a = Document::new();
        a.apply_all(&ops);

        let mut shuffled = ops.clone();
        deterministic_shuffle(&mut shuffled, seed);

        let mut b = Document::new();
        b.apply_all(&shuffled);

        prop_assert_eq!(a, b, "same ops, different order, different document");
    }

    /// **Idempotence.** Networks redeliver. Applying an op twice must change
    /// nothing, or a retry silently corrupts the document.
    #[test]
    fn redelivery_changes_nothing(ops in prop::collection::vec(op_strategy(), 0..24)) {
        let mut once = Document::new();
        once.apply_all(&ops);

        let mut twice = Document::new();
        twice.apply_all(&ops);
        twice.apply_all(&ops);

        prop_assert_eq!(once, twice, "applying the same ops twice changed the document");
    }

    /// **Associativity.** Merging in batches must equal merging all at once —
    /// which is what an offline client reconnecting actually does.
    #[test]
    fn batching_does_not_matter(
        first in prop::collection::vec(op_strategy(), 0..12),
        second in prop::collection::vec(op_strategy(), 0..12),
    ) {
        let mut batched = Document::new();
        batched.apply_all(&first);
        batched.apply_all(&second);

        let all: Vec<Op> = first.iter().chain(second.iter()).cloned().collect();
        let mut at_once = Document::new();
        at_once.apply_all(&all);

        prop_assert_eq!(batched, at_once, "batching changed the result");
    }

    /// A tombstone must survive a concurrent edit that arrives later. Without
    /// this, a deleted node reappears — the classic resurrection bug.
    #[test]
    fn deletion_is_not_undone_by_a_late_edit(lamport in 0u64..5, actor in 0u32..3) {
        let remove = Op::RemoveNode { node: 1, stamp: Stamp::new(4, 2) };
        let edit = Op::SetProperty {
            node: 1,
            key: "fill".into(),
            value: "red".into(),
            stamp: Stamp::new(lamport, actor),
        };

        let mut a = Document::new();
        a.apply(&remove);
        a.apply(&edit);

        let mut b = Document::new();
        b.apply(&edit);
        b.apply(&remove);

        prop_assert!(a.is_removed(1));
        prop_assert_eq!(a, b);
    }

    /// Fractional indices must always admit an insertion between two siblings.
    /// If this fails, concurrent reordering has no safe position to use.
    #[test]
    fn an_index_always_fits_between(steps in 1usize..24) {
        let mut low = FracIndex::middle();
        let high = FracIndex::between(Some(&low), None);
        prop_assert!(low < high);

        for _ in 0..steps {
            let mid = FracIndex::between(Some(&low), Some(&high));
            prop_assert!(low < mid, "{:?} !< {:?}", low.as_str(), mid.as_str());
            prop_assert!(mid < high, "{:?} !< {:?}", mid.as_str(), high.as_str());
            low = mid;
        }
    }
}

/// A shuffle we can reproduce from a seed. `proptest` shrinks failures, and a
/// shrunk case is useless if the shuffle differs on replay.
fn deterministic_shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed | 1;
    for i in (1..items.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(i, (state % (i as u64 + 1)) as usize);
    }
}

proptest! {
    /// Indices grow as peers insert between neighbours. `rebalance` spreads them
    /// evenly again — one coordinated rewrite, traded against unbounded growth.
    #[test]
    fn rebalance_stays_ordered(count in 1usize..40) {
        let spread = crdt::rebalance(count);
        prop_assert_eq!(spread.len(), count);
        for pair in spread.windows(2) {
            prop_assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0].as_str(), pair[1].as_str());
        }
    }
}
