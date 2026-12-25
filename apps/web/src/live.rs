//! The document, live.
//!
//! Holds the `Editor` — one document, with selection, history and command
//! validation attached — and a [`sync::Link`], which owns the outbound queue
//! and the socket but no document of its own. Two documents in one app is a
//! divergence waiting to be found by a user.
//!
//! **Every edit takes the same path**: run the command, apply locally, record
//! the ops for the room. There is no privileged channel, which is the same rule
//! that governs MCP (D-020).

use client::{Command, Editor};
use sync::{Link, Status, Transport};

#[cfg(not(target_arch = "wasm32"))]
use sync::Loopback;
#[cfg(target_arch = "wasm32")]
use sync::SocketTransport;

/// The transport this build uses.
///
/// A browser gets a real socket. A native build — which exists so the logic
/// below is testable with `cargo test` rather than only in a browser — gets the
/// in-process `Loopback`, which is the same `Transport` the offline suite uses.
#[cfg(target_arch = "wasm32")]
pub(crate) type Wire = SocketTransport;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Wire = Loopback;

/// How long to wait before the first reconnection attempt, in seconds.
const FIRST_RETRY: f64 = 0.5;
/// The longest the shell will wait between attempts.
///
/// A design tool is left open on a second monitor for hours. Backing off to
/// minutes would mean a laptop waking from sleep sits disconnected long after
/// the network came back, which reads as the document being broken.
const LONGEST_RETRY: f64 = 8.0;

/// A document and its connection.
#[derive(Debug)]
pub struct Live {
    pub editor: Editor,
    pub link: Link<Wire>,
    /// Edits applied since the last redraw, so a caller knows to repaint.
    pub revision: u64,
    /// Where the room is, kept so a dropped socket can be reopened.
    url: String,
    /// What `is_open` said last tick, to catch the edge.
    was_open: bool,
    /// When to try reopening, in the host clock's seconds.
    retry_at: Option<f64>,
    /// Consecutive failed attempts, for the backoff.
    attempts: u32,
}

impl Live {
    #[must_use]
    pub fn new(editor: Editor, wire: Wire) -> Self {
        let was_open = wire.is_open();
        let url = wire_url(&wire);
        Self {
            editor,
            link: Link::new(wire),
            revision: 0,
            url,
            was_open,
            retry_at: None,
            attempts: 0,
        }
    }

    /// Open the room: ask for its state, then flush anything queued.
    pub fn connect(&mut self) {
        self.link.connected();
    }

    /// One tick of the connection, given the host clock in seconds.
    ///
    /// Returns how many remote ops landed, which is what the caller repaints
    /// on. Four things happen here, in order:
    ///
    /// 1. **The open edge.** A browser socket is *constructed* in one turn and
    ///    *opens* in a later one, so the `Sync` that asks for the document
    ///    cannot be sent at construction — it would be refused as closed and
    ///    the tab would sit there having never asked for the log. Watching
    ///    `is_open` for the transition is what sends it at the right moment,
    ///    and it needs no `onopen` callback to do it.
    /// 2. **The close edge.** The queue stands and a retry is scheduled.
    /// 3. **The retry**, once its deadline passes.
    /// 4. **The drain**, then a flush of anything the drain unblocked.
    pub fn tick(&mut self, now: f64) -> usize {
        let open = self.link.transport().is_open();
        if open != self.was_open {
            self.was_open = open;
            if open {
                self.attempts = 0;
                self.retry_at = None;
                // Asks for the log and re-sends the queue. Re-sending an op the
                // room already has is harmless — applying the same op twice is
                // the same document, which is what the CRDT is for.
                self.link.connected();
            } else {
                self.link.disconnected();
                self.retry_at = Some(now + FIRST_RETRY);
            }
        }

        if let Some(deadline) = self.retry_at
            && now >= deadline
        {
            self.attempts = self.attempts.saturating_add(1);
            // Doubling, capped. The cap matters more than the curve: see
            // `LONGEST_RETRY`.
            let wait = (FIRST_RETRY * 2f64.powi(self.attempts.min(8) as i32)).min(LONGEST_RETRY);
            self.retry_at = Some(now + wait);
            self.reopen();
        }

        let landed = self.receive();
        // The drain may have acknowledged ops and freed the queue, and a tick
        // that reconnected has a queue to send. Flushing after is what makes an
        // offline edit go out on its own rather than on the next keystroke.
        self.link.flush();
        landed
    }

    /// How many reconnection attempts have been made since the link was last up.
    #[must_use]
    pub const fn attempts(&self) -> u32 {
        self.attempts
    }

    /// Replace the transport with a fresh one, keeping the queue.
    ///
    /// The queue lives in `Link`, not in the transport, which is exactly why a
    /// socket can be thrown away and replaced without losing an edit.
    #[cfg(target_arch = "wasm32")]
    fn reopen(&mut self) {
        // Close the old one first. Dropping it leaves a half-open socket until
        // the browser collects it, and the room goes on fanning broadcasts at a
        // connection nobody is reading — which it reports as "sending after
        // closing", holding an actor id for an editor that has already left.
        self.link.transport().close();
        match Wire::open(&self.url) {
            Ok(wire) => *self.link.transport_mut() = wire,
            Err(e) => web_sys::console::warn_1(&alloc_format(&format!(
                "fresh: cannot reopen {}: {e}",
                self.url
            ))),
        }
    }

    /// Natively there is no socket to rebuild, so the loopback is simply opened
    /// again. The state machine above is the same either way, which is what
    /// makes it testable with `cargo test`.
    #[cfg(not(target_arch = "wasm32"))]
    fn reopen(&mut self) {
        self.link.transport_mut().reconnect();
    }

    /// Run a command locally and queue what it produced.
    ///
    /// Returns whether anything changed, which is what a caller redraws on. A
    /// refusal is not an error here: the command set checks itself against the
    /// document before producing ops, so a refusal means the gesture did not
    /// apply, not that something broke.
    pub fn edit(&mut self, command: Command) -> bool {
        let Ok(applied) = self.editor.run(command) else {
            return false;
        };
        self.link.record(&applied.ops);
        self.revision += 1;
        true
    }

    /// Take whatever arrived and apply it to the document.
    ///
    /// Returns how many ops landed. **The room's ops go to the same `Editor`
    /// the keyboard edits** — a remote edit is not a different kind of edit.
    pub fn receive(&mut self) -> usize {
        let ops = self.link.receive();
        if ops.is_empty() {
            return 0;
        }
        self.editor.receive(&ops);
        self.revision += 1;
        ops.len()
    }

    #[must_use]
    pub const fn status(&self) -> Status {
        self.link.status()
    }

    /// Where the room is.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// What the status strip says.
    #[must_use]
    pub fn status_label(&self) -> &'static str {
        match self.status() {
            Status::Offline => "offline",
            Status::Syncing => "syncing",
            Status::Synced => "synced",
            Status::Conflict => "conflict",
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Live {
    /// Drive the loopback by hand, for the tests below.
    pub fn pump(&mut self, replies: impl IntoIterator<Item = docwire::ServerMessage>) {
        for reply in replies {
            self.link.transport_mut().deliver(reply);
        }
        self.receive();
    }

    /// What the client has sent and a room has not yet taken.
    pub fn outbound(&mut self) -> Vec<docwire::ClientMessage> {
        self.link.transport_mut().take_outbound()
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.link.transport().is_open()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use client::tree;
    use docwire::ServerMessage;
    use sync::{Reply, Room};

    /// The room is [`sync::Room`] — the same contract `crates/sync`'s socket
    /// test drives over a real WebSocket and `examples/room.rs` serves for
    /// development. These tests are about the **editor**: that an edit reaches
    /// the document, that a remote op lands in the editor the keyboard uses,
    /// and that the status strip says what the connection is doing.
    ///
    /// Carry everything this client sent to the room, and everything the room
    /// answered. Direct and broadcast both reach a single client; which is
    /// which is `room.rs`'s test, where it is observable.
    fn exchange(live: &mut Live, room: &mut Room, actor: u32) {
        for message in live.outbound() {
            for reply in room.serve(actor, message) {
                let (Reply::Direct(m) | Reply::Broadcast(m)) = reply;
                live.pump([m]);
            }
        }
    }

    fn open() -> Live {
        let mut live = Live::new(crate::document::seeded(), Loopback::open());
        live.connect();
        live
    }

    fn rename(live: &mut Live, to: &str) -> bool {
        let rows = tree::rows(&live.editor);
        let Some(row) = rows.iter().find(|r| r.selected) else {
            return false;
        };
        live.edit(Command::Set {
            node: row.node,
            key: tree::NAME.to_string(),
            value: to.to_string(),
        })
    }

    fn label_of(live: &Live, node: crdt::NodeId) -> Option<String> {
        tree::rows(&live.editor)
            .into_iter()
            .find(|r| r.node == node)
            .map(|r| r.label)
    }

    #[test]
    fn an_edit_applies_locally_and_queues() {
        let mut live = open();
        assert!(rename(&mut live, "Renamed"));
        assert!(
            tree::rows(&live.editor)
                .iter()
                .any(|r| r.label == "Renamed"),
            "the editor shows it immediately"
        );
        assert_eq!(live.link.pending().len(), 1, "and the room has not seen it");
    }

    /// **The headline.** Two clients, one room, one document.
    #[test]
    fn an_edit_in_one_client_reaches_the_other() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        let (actor_a, actor_b) = (room.join(), room.join());
        exchange(&mut a, &mut room, actor_a);
        exchange(&mut b, &mut room, actor_b);

        let node = tree::rows(&a.editor)
            .into_iter()
            .find(|r| r.selected)
            .expect("a selection")
            .node;

        assert!(rename(&mut a, "From A"));
        exchange(&mut a, &mut room, actor_a);

        // B asks the room for what it missed, as a tab that has been idle does.
        b.link.transport_mut().deliver(ServerMessage::Snapshot {
            ops: room.log().to_vec(),
        });
        b.receive();

        assert_eq!(
            label_of(&b, node).as_deref(),
            Some("From A"),
            "the other client sees it"
        );
        assert_eq!(label_of(&a, node), label_of(&b, node), "and they agree");
    }

    /// Both edit the same property while one is offline. The CRDT decides, and
    /// neither client re-invents the decision.
    #[test]
    fn two_clients_editing_the_same_property_converge() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        let (actor_a, actor_b) = (room.join(), room.join());
        exchange(&mut a, &mut room, actor_a);
        exchange(&mut b, &mut room, actor_b);

        let node = tree::rows(&a.editor)
            .into_iter()
            .find(|r| r.selected)
            .expect("a selection")
            .node;

        b.link.transport_mut().disconnect();
        b.link.disconnected();
        assert!(rename(&mut b, "From B"));
        assert_eq!(b.status(), Status::Offline, "and it still edits");

        assert!(rename(&mut a, "From A"));
        exchange(&mut a, &mut room, actor_a);

        b.link.transport_mut().reconnect();
        b.connect();
        exchange(&mut b, &mut room, actor_b);

        a.link.transport_mut().deliver(ServerMessage::Snapshot {
            ops: room.log().to_vec(),
        });
        a.receive();

        let settled = label_of(&a, node);
        assert_eq!(settled, label_of(&b, node), "both agree");
        assert!(
            settled.as_deref() == Some("From A") || settled.as_deref() == Some("From B"),
            "one edit wins rather than a merge of the strings: {settled:?}"
        );
        assert!(a.link.pending().is_empty() && b.link.pending().is_empty());
    }

    #[test]
    fn edits_made_offline_queue_and_flush_on_reconnect() {
        let mut room = Room::new();
        let mut live = Live::new(crate::document::seeded(), Loopback::default());
        assert_eq!(live.status(), Status::Offline);

        assert!(rename(&mut live, "Offline edit"));
        assert_eq!(live.link.pending().len(), 1);

        live.link.transport_mut().reconnect();
        live.connect();
        let actor = room.join();
        exchange(&mut live, &mut room, actor);

        assert!(live.link.pending().is_empty(), "the queue drained");
        assert_eq!(live.status(), Status::Synced);
        assert!(!room.log().is_empty(), "the room has the offline edit");
    }

    #[test]
    fn the_status_strip_says_what_the_connection_is_doing() {
        let mut live = Live::new(crate::document::seeded(), Loopback::default());
        assert_eq!(live.status_label(), "offline");

        live.link.transport_mut().reconnect();
        live.connect();
        assert_eq!(live.status_label(), "synced", "nothing queued, link open");

        assert!(rename(&mut live, "x"));
        assert_eq!(live.status_label(), "syncing", "work in flight");

        live.pump([ServerMessage::Error {
            reason: "refused".into(),
        }]);
        assert_eq!(live.status_label(), "conflict");
        assert_eq!(live.link.last_error(), Some("refused"));
    }

    /// A remote op must reach the same `Editor` the keyboard edits, or the two
    /// halves of the document drift apart.
    /// A socket is constructed in one turn and opens in a later one, so the
    /// `Sync` that asks for the document has to wait for the edge. A tab that
    /// missed it would sit on an empty document forever.
    #[test]
    fn the_document_is_asked_for_when_the_socket_opens_not_when_it_is_made() {
        let mut live = Live::new(crate::document::seeded(), Loopback::default());
        assert!(live.outbound().is_empty(), "nothing to send while closed");

        live.link.transport_mut().reconnect();
        let sent = {
            live.tick(0.0);
            live.outbound()
        };
        assert!(
            sent.iter()
                .any(|m| matches!(m, docwire::ClientMessage::Sync)),
            "the open edge asked for the log: {sent:?}"
        );
    }

    #[test]
    fn a_dropped_socket_is_reopened_and_the_queue_goes_out() {
        let mut room = Room::new();
        let mut live = Live::new(crate::document::seeded(), Loopback::open());
        live.tick(0.0);
        let actor = room.join();
        exchange(&mut live, &mut room, actor);

        live.link.transport_mut().disconnect();
        live.tick(1.0);
        assert_eq!(live.status(), Status::Offline, "the drop was noticed");

        // An edit made while the link is down is held, not lost.
        assert!(rename(&mut live, "While down"));
        assert_eq!(live.link.pending().len(), 1);

        // Before the deadline, nothing is attempted.
        live.tick(1.1);
        assert_eq!(live.attempts(), 0, "no thrashing on every frame");

        // After it, the socket comes back and the queue flushes on its own —
        // no keystroke required.
        live.tick(1.0 + FIRST_RETRY);
        live.tick(1.0 + FIRST_RETRY);
        exchange(&mut live, &mut room, actor);
        live.tick(2.0);

        assert_eq!(live.status(), Status::Synced);
        assert!(live.link.pending().is_empty(), "the held edit went out");
        assert_eq!(room.log().len(), 2, "and the room has it");
    }

    /// A room that is simply gone must not be retried every frame forever.
    #[test]
    fn repeated_failures_back_off_to_a_ceiling() {
        let mut live = Live::new(crate::document::seeded(), Loopback::open());
        live.tick(0.0);
        live.link.transport_mut().disconnect();
        live.tick(0.0);

        let mut waits = Vec::new();
        let mut now = 0.0;
        for _ in 0..8 {
            let before = live.attempts();
            // Walk the clock forward until the next attempt fires.
            let mut waited = 0.0;
            while live.attempts() == before {
                now += 0.1;
                waited += 0.1;
                // The loopback refuses to stay open, so every attempt fails.
                live.link.transport_mut().disconnect();
                live.tick(now);
            }
            waits.push(waited);
        }

        assert!(
            waits.windows(2).all(|w| w[1] >= w[0] - 0.2),
            "each wait is at least the last: {waits:?}"
        );
        assert!(
            waits.last().copied().unwrap_or_default() <= LONGEST_RETRY + 0.2,
            "and none exceeds the ceiling: {waits:?}"
        );
    }

    #[test]
    fn a_remote_op_lands_in_the_editor_the_keyboard_uses() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        let (actor_a, actor_b) = (room.join(), room.join());
        exchange(&mut a, &mut room, actor_a);
        exchange(&mut b, &mut room, actor_b);

        let before = b.revision;
        assert!(rename(&mut a, "Remote"));
        exchange(&mut a, &mut room, actor_a);
        b.link.transport_mut().deliver(ServerMessage::Ops {
            ops: room.log().to_vec(),
        });
        let landed = b.receive();

        assert!(landed > 0, "ops arrived");
        assert!(b.revision > before, "and the view is asked to repaint");
        assert!(
            tree::rows(&b.editor).iter().any(|r| r.label == "Remote"),
            "in the same editor the keyboard drives"
        );
    }
}

/// The URL a transport is pointed at.
///
/// A browser socket knows its own; the loopback has none to know, and the
/// native build never reopens by URL.
#[cfg(target_arch = "wasm32")]
fn wire_url(wire: &Wire) -> String {
    wire.url()
}

#[cfg(not(target_arch = "wasm32"))]
fn wire_url(_wire: &Wire) -> String {
    String::from("loopback")
}

#[cfg(target_arch = "wasm32")]
fn alloc_format(message: &str) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(message)
}
