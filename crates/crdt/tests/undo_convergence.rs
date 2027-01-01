//! Convergence property tests with per-actor undo (D-035).
//!
//! Uses a deterministic xorshift64 PRNG so no extra test crates are needed and
//! every failure reproduces identically from its seed.

use crdt::{Actor, Document, FracIndex, NodeId, Op, Stamp};

const KEYS: [&str; 4] = ["class", "fill", "w", "h"];
const VALUES: [&str; 4] = ["a", "b", "c", "d"];
const ROOT: NodeId = 0;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.gen_range(i + 1);
            items.swap(i, j);
        }
    }
}

#[derive(Clone)]
enum UndoAction {
    RestoreProp {
        node: NodeId,
        key: String,
        prior: Option<String>,
    },
    RestorePlacement {
        node: NodeId,
        parent: NodeId,
        index: FracIndex,
    },
    RemoveInserted {
        node: NodeId,
    },
    RecreateRemoved {
        parent: NodeId,
        index: FracIndex,
        props: Vec<(String, String)>,
    },
}

struct Replica {
    actor: Actor,
    lamport: u64,
    doc: Document,
    undo_stack: Vec<UndoAction>,
    outbox: Vec<Op>,
}

impl Replica {
    fn new(actor: Actor) -> Self {
        Self {
            actor,
            lamport: 0,
            doc: Document::new(),
            undo_stack: Vec::new(),
            outbox: Vec::new(),
        }
    }

    fn next_stamp(&mut self) -> Stamp {
        self.lamport += 1;
        Stamp::new(self.lamport, self.actor)
    }

    fn apply_local(&mut self, op: Op, undo: Option<UndoAction>) {
        self.doc.apply(&op);
        if let Some(action) = undo {
            self.undo_stack.push(action);
        }
        self.outbox.push(op);
    }

    fn apply_remote(&mut self, op: &Op) {
        self.doc.apply(op);
        self.lamport = self.lamport.max(op.stamp().lamport);
        // Remote ops never touch `self.undo_stack`.
    }

    fn undo_one(&mut self, next_node_id: &mut NodeId) -> Vec<Op> {
        let Some(action) = self.undo_stack.pop() else {
            return Vec::new();
        };
        let mut emitted = Vec::new();
        match action {
            UndoAction::RestoreProp { node, key, prior } => {
                let op = Op::SetProperty {
                    node,
                    key,
                    value: prior.unwrap_or_default(),
                    stamp: self.next_stamp(),
                };
                self.doc.apply(&op);
                self.outbox.push(op.clone());
                emitted.push(op);
            }
            UndoAction::RestorePlacement {
                node,
                parent,
                index,
            } => {
                let op = Op::MoveNode {
                    node,
                    parent,
                    index,
                    stamp: self.next_stamp(),
                };
                self.doc.apply(&op);
                self.outbox.push(op.clone());
                emitted.push(op);
            }
            UndoAction::RemoveInserted { node } => {
                let op = Op::RemoveNode {
                    node,
                    stamp: self.next_stamp(),
                };
                self.doc.apply(&op);
                self.outbox.push(op.clone());
                emitted.push(op);
            }
            UndoAction::RecreateRemoved {
                parent,
                index,
                props,
            } => {
                // Tombstones are permanent (D-035): undoing a delete re-creates
                // under a fresh id rather than resurrecting the removed node.
                let fresh = *next_node_id;
                *next_node_id += 1;
                let insert = Op::InsertNode {
                    node: fresh,
                    parent,
                    index,
                    stamp: self.next_stamp(),
                };
                self.doc.apply(&insert);
                self.outbox.push(insert.clone());
                emitted.push(insert);
                for (key, value) in props {
                    let set = Op::SetProperty {
                        node: fresh,
                        key,
                        value,
                        stamp: self.next_stamp(),
                    };
                    self.doc.apply(&set);
                    self.outbox.push(set.clone());
                    emitted.push(set);
                }
            }
        }
        emitted
    }
}

fn nth_index(slot: usize) -> FracIndex {
    let mut idx = FracIndex::middle();
    for _ in 0..slot {
        idx = FracIndex::between(Some(&idx), None);
    }
    idx
}

fn run_seed(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut replicas = [Replica::new(1), Replica::new(2), Replica::new(3)];
    let mut all_ops: Vec<Op> = Vec::new();
    let mut next_node_id: NodeId = 10;

    // Seed three shared root-level nodes so concurrent edits and undos collide often.
    for id in 1u64..=3 {
        let insert = Op::InsertNode {
            node: id,
            parent: ROOT,
            index: nth_index(id as usize),
            stamp: Stamp::new(id, 1),
        };
        for r in &mut replicas {
            r.apply_remote(&insert);
        }
        all_ops.push(insert);
    }

    for _step in 0..48 {
        let who = rng.gen_range(replicas.len());
        let roll = rng.gen_range(100);

        if roll < 28 {
            // Per-actor undo: never reverts another actor's concurrent writes.
            let emitted = replicas[who].undo_one(&mut next_node_id);
            all_ops.extend(emitted);
        } else if roll < 60 {
            // SetProperty on a small shared set of nodes and keys to force conflicts.
            let node = 1 + rng.gen_range(4) as u64;
            let key = KEYS[rng.gen_range(KEYS.len())].to_string();
            let value = VALUES[rng.gen_range(VALUES.len())].to_string();
            let prior = replicas[who].doc.get(node, &key).map(ToOwned::to_owned);
            let op = Op::SetProperty {
                node,
                key: key.clone(),
                value,
                stamp: replicas[who].next_stamp(),
            };
            all_ops.push(op.clone());
            replicas[who].apply_local(op, Some(UndoAction::RestoreProp { node, key, prior }));
        } else if roll < 76 {
            // InsertNode with fresh id.
            let node = next_node_id;
            next_node_id += 1;
            let parent = if rng.gen_range(2) == 0 {
                ROOT
            } else {
                1 + rng.gen_range(3) as u64
            };
            let index = nth_index(rng.gen_range(5));
            let op = Op::InsertNode {
                node,
                parent,
                index,
                stamp: replicas[who].next_stamp(),
            };
            all_ops.push(op.clone());
            replicas[who].apply_local(op, Some(UndoAction::RemoveInserted { node }));
        } else if roll < 90 {
            // MoveNode among existing live nodes.
            let node = 1 + rng.gen_range(3) as u64;
            if let Some((prior_parent, prior_index)) = replicas[who].doc.placement(node) {
                let parent = ROOT;
                let index = nth_index(rng.gen_range(6));
                let op = Op::MoveNode {
                    node,
                    parent,
                    index,
                    stamp: replicas[who].next_stamp(),
                };
                all_ops.push(op.clone());
                replicas[who].apply_local(
                    op,
                    Some(UndoAction::RestorePlacement {
                        node,
                        parent: prior_parent,
                        index: prior_index,
                    }),
                );
            }
        } else {
            // RemoveNode on a live node, keeping prior state so undo recreates under a fresh id.
            let live: Vec<NodeId> = replicas[who].doc.nodes().into_iter().collect();
            if !live.is_empty() {
                let node = live[rng.gen_range(live.len())];
                let placement = replicas[who].doc.placement(node);
                let props = replicas[who].doc.properties(node);
                let op = Op::RemoveNode {
                    node,
                    stamp: replicas[who].next_stamp(),
                };
                all_ops.push(op.clone());
                let undo = placement.map(|(parent, index)| UndoAction::RecreateRemoved {
                    parent,
                    index,
                    props,
                });
                replicas[who].apply_local(op, undo);
            }
        }

        // Periodically deliver a random subset of pending outbox ops to peers.
        if rng.gen_range(3) == 0 {
            let from = rng.gen_range(replicas.len());
            let mut batch = core::mem::take(&mut replicas[from].outbox);
            rng.shuffle(&mut batch);
            for (idx, r) in replicas.iter_mut().enumerate() {
                if idx != from {
                    for op in &batch {
                        r.apply_remote(op);
                    }
                }
            }
        }
    }

    // Final gossip: drain every outbox to every other replica.
    let remaining: Vec<Vec<Op>> = replicas
        .iter_mut()
        .map(|r| core::mem::take(&mut r.outbox))
        .collect();
    for (from, batch) in remaining.iter().enumerate() {
        for (idx, r) in replicas.iter_mut().enumerate() {
            if idx != from {
                for op in batch {
                    r.apply_remote(op);
                }
            }
        }
    }

    assert_eq!(
        replicas[0].doc, replicas[1].doc,
        "seed {seed}: replica 0 and 1 diverged"
    );
    assert_eq!(
        replicas[1].doc, replicas[2].doc,
        "seed {seed}: replica 1 and 2 diverged"
    );

    // Replay all ops in 5 distinct shuffled orders and assert identical state.
    for shuffle_idx in 0..5u64 {
        let mut shuffled = all_ops.clone();
        let mut srng = Rng::new(seed.wrapping_mul(31).wrapping_add(shuffle_idx + 7));
        srng.shuffle(&mut shuffled);

        let mut replayed = Document::new();
        replayed.apply_all(&shuffled);
        assert_eq!(
            replayed, replicas[0].doc,
            "seed {seed}, shuffle {shuffle_idx}: shuffled replay diverged"
        );

        // Redelivery must be idempotent.
        replayed.apply_all(&shuffled);
        assert_eq!(
            replayed, replicas[0].doc,
            "seed {seed}, shuffle {shuffle_idx}: redelivery changed state"
        );
    }
}

#[test]
fn three_replicas_with_interleaved_undo_converge_across_many_seeds() {
    for seed in 1..=64u64 {
        run_seed(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    }
}

#[test]
fn actor_a_undo_never_erases_actor_b_concurrent_different_key() {
    let mut a = Replica::new(1);
    let mut b = Replica::new(2);

    let insert = Op::InsertNode {
        node: 1,
        parent: ROOT,
        index: FracIndex::middle(),
        stamp: Stamp::new(1, 1),
    };
    a.apply_remote(&insert);
    b.apply_remote(&insert);

    let a_fill = Op::SetProperty {
        node: 1,
        key: "fill".into(),
        value: "red".into(),
        stamp: a.next_stamp(),
    };
    a.apply_local(
        a_fill.clone(),
        Some(UndoAction::RestoreProp {
            node: 1,
            key: "fill".into(),
            prior: None,
        }),
    );

    let a_w = Op::SetProperty {
        node: 1,
        key: "w".into(),
        value: "100".into(),
        stamp: a.next_stamp(),
    };
    a.apply_local(
        a_w.clone(),
        Some(UndoAction::RestoreProp {
            node: 1,
            key: "w".into(),
            prior: None,
        }),
    );

    // Actor B concurrently writes a different key on the same node.
    let b_h = Op::SetProperty {
        node: 1,
        key: "h".into(),
        value: "200".into(),
        stamp: b.next_stamp(),
    };
    b.apply_local(b_h.clone(), None);

    // Actor A undoes both of its own edits before seeing B.
    let mut next_id = 10;
    let undo_ops_1 = a.undo_one(&mut next_id);
    let undo_ops_2 = a.undo_one(&mut next_id);

    let mut ops = vec![insert, a_fill, a_w, b_h];
    ops.extend(undo_ops_1);
    ops.extend(undo_ops_2);

    let mut fwd = Document::new();
    fwd.apply_all(&ops);

    let mut rev = Document::new();
    rev.apply_all(ops.iter().rev());

    assert_eq!(fwd, rev);
    assert_eq!(fwd.get(1, "h"), Some("200"), "B's concurrent key survives");
    assert_eq!(fwd.get(1, "fill"), Some(""), "A's fill was undone");
    assert_eq!(fwd.get(1, "w"), Some(""), "A's width was undone");
}

#[test]
fn actor_a_undo_never_erases_actor_b_newer_lww_same_key() {
    let mut a = Replica::new(1);
    let mut b = Replica::new(2);

    let insert = Op::InsertNode {
        node: 1,
        parent: ROOT,
        index: FracIndex::middle(),
        stamp: Stamp::new(1, 1),
    };
    a.apply_remote(&insert);
    b.apply_remote(&insert);

    // Actor A sets fill=red at lamport 2.
    let a_set = Op::SetProperty {
        node: 1,
        key: "fill".into(),
        value: "red".into(),
        stamp: a.next_stamp(),
    };
    a.apply_local(
        a_set.clone(),
        Some(UndoAction::RestoreProp {
            node: 1,
            key: "fill".into(),
            prior: None,
        }),
    );

    // Actor A undoes at lamport 3 while offline.
    let mut next_id = 10;
    let a_undo = a.undo_one(&mut next_id);

    // Actor B writes a newer LWW value at lamport 10.
    b.lamport = 9;
    let b_set = Op::SetProperty {
        node: 1,
        key: "fill".into(),
        value: "blue".into(),
        stamp: b.next_stamp(),
    };
    b.apply_local(b_set.clone(), None);

    let mut ops = vec![insert, a_set, b_set];
    ops.extend(a_undo);

    let mut fwd = Document::new();
    fwd.apply_all(&ops);

    let mut rev = Document::new();
    rev.apply_all(ops.iter().rev());

    assert_eq!(fwd, rev);
    assert_eq!(
        fwd.get(1, "fill"),
        Some("blue"),
        "B's newer LWW write must survive A's earlier undo stamp"
    );
}

#[test]
fn undo_delete_recreates_under_fresh_id_without_resurrecting_tombstone() {
    let mut a = Replica::new(1);
    let insert = Op::InsertNode {
        node: 10,
        parent: ROOT,
        index: FracIndex::middle(),
        stamp: a.next_stamp(),
    };
    a.apply_local(insert.clone(), None);

    let set = Op::SetProperty {
        node: 10,
        key: "prop:name".into(),
        value: "Card".into(),
        stamp: a.next_stamp(),
    };
    a.apply_local(set.clone(), None);

    let placement = a.doc.placement(10).expect("placed");
    let props = a.doc.properties(10);
    let remove = Op::RemoveNode {
        node: 10,
        stamp: a.next_stamp(),
    };
    a.apply_local(
        remove.clone(),
        Some(UndoAction::RecreateRemoved {
            parent: placement.0,
            index: placement.1,
            props,
        }),
    );

    let mut next_id = 20;
    let recreated = a.undo_one(&mut next_id);

    let mut all = vec![insert, set, remove];
    all.extend(recreated);

    let mut fwd = Document::new();
    fwd.apply_all(&all);
    let mut rev = Document::new();
    rev.apply_all(all.iter().rev());

    assert_eq!(fwd, rev);
    assert!(fwd.is_removed(10), "original tombstone remains permanent");
    assert!(!fwd.is_removed(20), "recreated node is live");
    assert_eq!(fwd.get(20, "prop:name"), Some("Card"));
}
