//! High-volume offline editing and multi-cycle reconnect tests (0049).
//!
//! Proves that a week of offline editing (500+ queued ops across multiple
//! reconnect cycles, interleaved with concurrent peer edits and a dropped-ack
//! reconnect) drains cleanly with zero dropped edits and exact convergence.

use crdt::{FracIndex, NodeId, Op, Stamp};
use sync::{Loopback, Reply, Room, Status, SyncClient, Transport};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const ROOT: NodeId = 0;

fn nth_index(slot: usize) -> FracIndex {
    let mut idx = FracIndex::middle();
    for _ in 0..slot {
        idx = FracIndex::between(Some(&idx), None);
    }
    idx
}

/// Drive one client's outbound queue through `room`, fanning broadcasts to both
/// clients and direct replies back to the sender.
fn pump_from_a(
    room: &mut Room,
    actor_a: u32,
    a: &mut SyncClient<Loopback>,
    b: &mut SyncClient<Loopback>,
    deliver_acks_to_a: bool,
) {
    let sent = a.link_mut().take_outbound();
    for msg in sent {
        for reply in room.serve(actor_a, msg) {
            match reply {
                Reply::Direct(m) => {
                    if deliver_acks_to_a {
                        a.link_mut().deliver(m);
                    }
                }
                Reply::Broadcast(m) => {
                    if deliver_acks_to_a {
                        a.link_mut().deliver(m.clone());
                    }
                    if b.link().is_open() {
                        b.link_mut().deliver(m);
                    }
                }
                Reply::Others(m) => {
                    if b.link().is_open() {
                        b.link_mut().deliver(m);
                    }
                }
            }
        }
    }
    if deliver_acks_to_a {
        a.receive();
    }
    if b.link().is_open() {
        b.receive();
    }
}

fn pump_from_b(
    room: &mut Room,
    actor_b: u32,
    a: &mut SyncClient<Loopback>,
    b: &mut SyncClient<Loopback>,
) {
    let sent = b.link_mut().take_outbound();
    for msg in sent {
        for reply in room.serve(actor_b, msg) {
            match reply {
                Reply::Direct(m) => b.link_mut().deliver(m),
                Reply::Broadcast(m) => {
                    b.link_mut().deliver(m.clone());
                    if a.link().is_open() {
                        a.link_mut().deliver(m);
                    }
                }
                Reply::Others(m) => {
                    if a.link().is_open() {
                        a.link_mut().deliver(m);
                    }
                }
            }
        }
    }
    b.receive();
    if a.link().is_open() {
        a.receive();
    }
}

#[test]
fn week_of_offline_edits_across_reconnect_cycles_converges_with_zero_drops() {
    let mut room = Room::new();
    let actor_a = room.join();
    let actor_b = room.join();

    // A starts offline; B stays online all week.
    let mut a = SyncClient::new(Loopback::default());
    let mut b = SyncClient::new(Loopback::open());
    b.connected();
    pump_from_b(&mut room, actor_b, &mut a, &mut b);

    // Track every unique key/value written by A so we can assert none were lost.
    let mut a_node_count = 0usize;
    let mut a_total_ops = 0usize;
    let mut b_total_ops = 0usize;

    for day in 0..7usize {
        // Each day A queues 80 offline edits (560 total over the week).
        for step in 0..80usize {
            let seq = day * 80 + step;
            if step % 8 == 0 {
                let id = 1000 + seq as u64;
                let idx = nth_index(seq % 6);
                a.edit(move |stamp: Stamp| Op::InsertNode {
                    node: id,
                    parent: ROOT,
                    index: idx,
                    stamp,
                });
                a_node_count += 1;
            } else if step % 8 == 7 {
                let target = 1000 + (day * 80 + step - 7) as u64;
                let idx = nth_index((step + day) % 5);
                a.edit(move |stamp: Stamp| Op::MoveNode {
                    node: target,
                    parent: ROOT,
                    index: idx,
                    stamp,
                });
            } else {
                let target = 1000 + (day * 80 + (step / 8) * 8) as u64;
                let key = format!("a_prop_{}", step % 8);
                let val = format!("d{day}_s{step}");
                a.edit(move |stamp: Stamp| Op::SetProperty {
                    node: target,
                    key,
                    value: val,
                    stamp,
                });
            }
            a_total_ops += 1;
        }

        assert_eq!(a.status(), Status::Offline);
        assert!(
            !a.pending().is_empty(),
            "day {day}: offline queue must hold unsent edits"
        );

        // Online peer B makes 25 concurrent edits each day.
        for step in 0..25usize {
            let seq = day * 25 + step;
            if step % 5 == 0 {
                let id = 5000 + seq as u64;
                b.edit(move |stamp: Stamp| Op::InsertNode {
                    node: id,
                    parent: ROOT,
                    index: nth_index(step),
                    stamp,
                });
            } else {
                let target = 5000 + (day * 25 + (step / 5) * 5) as u64;
                let val = format!("b_d{day}_s{step}");
                b.edit(move |stamp: Stamp| Op::SetProperty {
                    node: target,
                    key: "peer".to_string(),
                    value: val,
                    stamp,
                });
            }
            b_total_ops += 1;
        }
        pump_from_b(&mut room, actor_b, &mut a, &mut b);

        // Reconnect cycles: day 1 drops acks mid-flight, days 3 and 5 sync cleanly.
        if day == 1 {
            a.link_mut().reconnect();
            a.connected();
            // Simulate socket drop before echoes reach A.
            pump_from_a(&mut room, actor_a, &mut a, &mut b, false);
            a.link_mut().disconnect();
            a.disconnected();
            assert!(!a.pending().is_empty(), "unacked edits must stay queued");
        } else if day == 3 || day == 5 {
            a.link_mut().reconnect();
            a.connected();
            pump_from_a(&mut room, actor_a, &mut a, &mut b, true);
            assert!(
                a.pending().is_empty(),
                "day {day}: queue must drain completely on reconnect"
            );
            assert_eq!(a.status(), Status::Synced);
            assert_eq!(a.document(), &room.document());
            a.link_mut().disconnect();
            a.disconnected();
        }
    }

    assert_eq!(a_total_ops, 560);
    assert_eq!(b_total_ops, 175);

    // Final reconnect and full drain for both clients.
    a.link_mut().reconnect();
    a.connected();
    pump_from_a(&mut room, actor_a, &mut a, &mut b, true);
    b.link_mut().reconnect();
    b.connected();
    pump_from_b(&mut room, actor_b, &mut a, &mut b);

    assert!(a.pending().is_empty(), "client A queue must be empty");
    assert!(b.pending().is_empty(), "client B queue must be empty");
    assert_eq!(a.status(), Status::Synced);
    assert_eq!(b.status(), Status::Synced);
    assert!(
        room.log().len() >= a_total_ops + b_total_ops,
        "room must have accepted every op"
    );

    let truth = room.document();
    assert_eq!(a.document(), &truth, "client A converged with room");
    assert_eq!(b.document(), &truth, "client B converged with room");

    // Verify every node inserted by A across all 7 days survived.
    let mut found_a_nodes = 0usize;
    for day in 0..7usize {
        for step in (0..80usize).step_by(8) {
            let id = 1000 + (day * 80 + step) as u64;
            assert!(truth.nodes().contains(&id), "missing A node {id}");
            found_a_nodes += 1;
        }
    }
    assert_eq!(found_a_nodes, a_node_count);

    // Verify peer B's latest writes survived.
    for day in 0..7usize {
        let last_id = 5000 + (day * 25 + 20) as u64;
        assert_eq!(
            truth.get(last_id, "peer"),
            Some(format!("b_d{day}_s24").as_str())
        );
    }
}

#[test]
fn single_massive_offline_burst_drains_cleanly_with_exact_op_count() {
    let mut room = Room::new();
    let actor_a = room.join();
    let actor_b = room.join();

    let mut a = SyncClient::new(Loopback::default());
    let mut b = SyncClient::new(Loopback::open());
    b.connected();
    pump_from_b(&mut room, actor_b, &mut a, &mut b);

    // Peer B edits 200 times while A is completely offline, flushing each online edit.
    for i in 0..200u64 {
        b.edit(move |stamp| Op::SetProperty {
            node: 1,
            key: format!("b_{i}"),
            value: format!("vb_{i}"),
            stamp,
        });
        pump_from_b(&mut room, actor_b, &mut a, &mut b);
    }

    // A queues 600 ops offline.
    for i in 0..600u64 {
        a.edit(move |stamp| Op::SetProperty {
            node: 1,
            key: format!("a_{i}"),
            value: format!("va_{i}"),
            stamp,
        });
    }
    assert_eq!(a.pending().len(), 600);
    assert_eq!(a.status(), Status::Offline);

    // Reconnect once and exchange.
    a.link_mut().reconnect();
    a.connected();
    pump_from_a(&mut room, actor_a, &mut a, &mut b, true);

    assert!(a.pending().is_empty());
    assert!(b.pending().is_empty());
    assert_eq!(a.status(), Status::Synced);
    assert_eq!(b.status(), Status::Synced);
    assert_eq!(room.log().len(), 800, "600 + 200 ops with zero drops");

    let truth = room.document();
    assert_eq!(a.document(), &truth);
    assert_eq!(b.document(), &truth);
    for i in 0..600u64 {
        assert_eq!(
            truth.get(1, &format!("a_{i}")),
            Some(format!("va_{i}").as_str())
        );
    }
    for i in 0..200u64 {
        assert_eq!(
            truth.get(1, &format!("b_{i}")),
            Some(format!("vb_{i}").as_str())
        );
    }
}
