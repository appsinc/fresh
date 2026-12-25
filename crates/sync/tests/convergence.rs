#![cfg(not(target_arch = "wasm32"))]
//! Convergence under arbitrary disconnection.
//!
//! `crates/crdt` proves that a random *ordering* of ops converges. That is the
//! merge. This proves the layer above it: that a random pattern of **going
//! offline, editing, and coming back** converges too — which is the thing a
//! user actually does, and the thing a queue can get wrong without the merge
//! ever being at fault.
//!
//! The failure this is looking for is not a merge bug. It is an op that the
//! queue dropped, sent twice in a way that mattered, or acknowledged when the
//! room never had it.
//!
//! Native only: `proptest` forks a process and writes a persistence file.

use crdt::{Document, Op, Stamp};
use docwire::{ClientMessage, ServerMessage, WireOp};
use proptest::prelude::*;
use sync::{Loopback, SyncClient};

/// `DocRoom`'s contract again — actors from 1, the log is the state.
#[derive(Debug, Default)]
struct Room {
    log: Vec<WireOp>,
    next_actor: u32,
}

impl Room {
    fn new() -> Self {
        Self {
            log: Vec::new(),
            next_actor: 1,
        }
    }

    fn join(&mut self) -> u32 {
        let actor = self.next_actor;
        self.next_actor += 1;
        actor
    }

    fn serve(&mut self, actor: u32, sent: Vec<ClientMessage>) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        for message in sent {
            match message {
                // The fixture room is a sync room; MCP frames belong to the
                // real one in apps/api and are not its business.
                ClientMessage::Mcp { .. } => {}
                ClientMessage::Sync => out.push(ServerMessage::Snapshot {
                    ops: self.log.clone(),
                }),
                ClientMessage::Ops { ops } => {
                    let accepted: Vec<WireOp> = ops
                        .into_iter()
                        .map(|mut op| {
                            op.actor = actor;
                            op
                        })
                        .collect();
                    self.log.extend(accepted.iter().cloned());
                    out.push(ServerMessage::Ops { ops: accepted });
                }
            }
        }
        out
    }

    fn document(&self) -> Document {
        let mut doc = Document::new();
        for wire in &self.log {
            if let Ok(op) = wire.clone().into_op(wire.actor) {
                doc.apply(&op);
            }
        }
        doc
    }
}

/// One thing a client does.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Edit node `n`, setting `class` to one of a small set of values.
    Edit { client: usize, node: u64, value: u8 },
    /// Lose the link, dropping anything in flight.
    Drop { client: usize },
    /// Get the link back and re-sync.
    Restore { client: usize },
    /// Exchange with the room.
    Pump { client: usize },
}

fn step_strategy(clients: usize) -> impl Strategy<Value = Step> {
    let c = 0..clients;
    prop_oneof![
        4 => (c.clone(), 1u64..4, 0u8..3)
            .prop_map(|(client, node, value)| Step::Edit { client, node, value }),
        1 => c.clone().prop_map(|client| Step::Drop { client }),
        2 => c.clone().prop_map(|client| Step::Restore { client }),
        4 => c.prop_map(|client| Step::Pump { client }),
    ]
}

const VALUES: [&str; 3] = ["flex", "grid", "block"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// **Every client ends up agreeing with the room**, whatever order they went
    /// offline, edited and came back in.
    #[test]
    fn any_pattern_of_disconnection_converges(
        steps in proptest::collection::vec(step_strategy(3), 1..60)
    ) {
        let mut room = Room::new();
        let mut clients: Vec<SyncClient<Loopback>> = (0..3)
            .map(|_| SyncClient::new(Loopback::open()))
            .collect();
        let actors: Vec<u32> = (0..3).map(|_| room.join()).collect();
        let mut lamports = [0u64; 3];

        for client in &mut clients {
            client.connected();
        }
        for (i, client) in clients.iter_mut().enumerate() {
            let sent = client.link_mut().take_outbound();
            for reply in room.serve(actors[i], sent) {
                client.link_mut().deliver(reply);
            }
            client.receive();
        }

        for step in steps {
            match step {
                Step::Edit { client, node, value } => {
                    lamports[client] += 1;
                    let text = VALUES[value as usize % VALUES.len()];
                    clients[client].edit(move |stamp: Stamp| Op::SetProperty {
                        node,
                        key: "class".to_string(),
                        value: text.to_string(),
                        stamp,
                    });
                }
                Step::Drop { client } => {
                    clients[client].link_mut().disconnect();
                    clients[client].disconnected();
                }
                Step::Restore { client } => {
                    clients[client].link_mut().reconnect();
                    clients[client].connected();
                }
                Step::Pump { client } => {
                    let sent = clients[client].link_mut().take_outbound();
                    for reply in room.serve(actors[client], sent) {
                        clients[client].link_mut().deliver(reply);
                    }
                    clients[client].receive();
                }
            }
        }

        // Everyone reconnects and drains, which is what "eventually" means.
        for _ in 0..3 {
            for (i, client) in clients.iter_mut().enumerate() {
                client.link_mut().reconnect();
                client.connected();
                let sent = client.link_mut().take_outbound();
                for reply in room.serve(actors[i], sent) {
                    client.link_mut().deliver(reply);
                }
                client.receive();
            }
        }

        let settled = room.document();
        for (i, client) in clients.iter().enumerate() {
            prop_assert!(
                client.pending().is_empty(),
                "client {i} still holds {} unsent ops after reconnecting",
                client.pending().len()
            );
            for node in 1..4u64 {
                prop_assert_eq!(
                    client.document().get(node, "class"),
                    settled.get(node, "class"),
                    "client {} disagrees with the room about node {}", i, node
                );
            }
        }
    }

    /// **No edit is ever lost.** Every op a client applied locally reaches the
    /// room, however many times the link dropped in between.
    #[test]
    fn no_edit_is_lost_across_disconnections(
        drops in proptest::collection::vec(any::<bool>(), 1..24)
    ) {
        let mut room = Room::new();
        let mut client = SyncClient::new(Loopback::open());
        client.connected();
        let actor = room.join();

        let mut expected = 0usize;
        for (i, drop) in drops.iter().enumerate() {
            if *drop {
                client.link_mut().disconnect();
                client.disconnected();
            } else {
                client.link_mut().reconnect();
                client.connected();
            }
            let node = (i as u64 % 3) + 1;
            client.edit(move |stamp: Stamp| Op::SetProperty {
                node,
                key: "class".to_string(),
                value: "flex".to_string(),
                stamp,
            });
            expected += 1;

            let sent = client.link_mut().take_outbound();
            for reply in room.serve(actor, sent) {
                client.link_mut().deliver(reply);
            }
            client.receive();
        }

        client.link_mut().reconnect();
        client.connected();
        let sent = client.link_mut().take_outbound();
        for reply in room.serve(actor, sent) {
            client.link_mut().deliver(reply);
        }
        client.receive();

        prop_assert!(client.pending().is_empty(), "the queue drained");
        prop_assert!(
            room.log.len() >= expected,
            "the room received at least every edit: {} logged for {} made",
            room.log.len(),
            expected
        );
    }
}
