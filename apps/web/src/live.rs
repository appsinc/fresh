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
use docwire::Cursor;
use sync::{Announcer, Link, Presence, Status, Transport};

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
///
/// `Debug` by hand because the wake callback is a trait object with no
/// `Debug`, and what a reader wants to know about it is whether it is set —
/// a `Live` with no wake is a tab that will stop updating.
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
    /// This editor's own presence, and the throttle on announcing it.
    announcer: Announcer,
    /// Asks the host for a frame when a message lands.
    ///
    /// Kept here rather than only on the transport because a reconnect builds
    /// a **new** transport, and one that cannot wake the host is a tab that
    /// silently stops updating from the moment it reconnects.
    #[cfg(target_arch = "wasm32")]
    wake: Option<sync::Wake>,
    /// The document area's rect in **window points**, `[x, y, w, h]`, learned
    /// from layout. Zero-sized until it has been laid out once.
    surface: [f32; 4],
}

/// The logical document surface, in points.
///
/// **Cursors travel in document space, not window points.** Two editors with
/// different window sizes have to agree about where a cursor is, and a window
/// is not a document. 1440 × 900 is the artboard size the whole design system
/// is drawn to (`0013-design-conventions.md`), so it is the natural extent for
/// a shell that does not yet pan or zoom.
///
/// When there is a viewport, this constant stops being the answer and the
/// shell's own transform becomes it. The seam is [`Live::to_document`] and
/// [`Live::to_screen`], which is why they exist rather than the conversion
/// being inlined at the two call sites.
pub(crate) const DOC: [f32; 2] = [1440.0, 900.0];

impl core::fmt::Debug for Live {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut s = f.debug_struct("Live");
        s.field("link", &self.link)
            .field("revision", &self.revision)
            .field("url", &self.url)
            .field("was_open", &self.was_open)
            .field("retry_at", &self.retry_at)
            .field("attempts", &self.attempts)
            .field("announcer", &self.announcer)
            .field("surface", &self.surface);
        #[cfg(target_arch = "wasm32")]
        s.field("wake", &self.wake.is_some());
        s.finish_non_exhaustive()
    }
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
            announcer: Announcer::new("Editor"),
            #[cfg(target_arch = "wasm32")]
            wake: None,
            surface: [0.0; 4],
        }
    }

    /// Give the host something to be woken by.
    ///
    /// **The editor is only live once this is set.** Messages arrive on the
    /// browser's event loop and an idle host has no reason to run, so without
    /// it the socket is drained only when something else causes a frame — and
    /// the symptom is a tab that updates the instant you touch it and never
    /// otherwise. That looks like a network fault and is not one.
    #[cfg(target_arch = "wasm32")]
    pub fn woken_by(&mut self, wake: sync::Wake) {
        self.link.transport_mut().on_message(wake.clone());
        self.wake = Some(wake);
    }

    /// What this editor calls itself.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.announcer.set_name(name);
    }

    #[must_use]
    pub fn name(&self) -> &str {
        self.announcer.name()
    }

    /// Tell the shell where the document area is, from layout.
    pub const fn measured(&mut self, rect: [f32; 4]) {
        self.surface = rect;
    }

    /// The document area in window points.
    #[must_use]
    pub const fn surface(&self) -> [f32; 4] {
        self.surface
    }

    /// A pointer position in the document area's own points, as document
    /// space.
    ///
    /// Rounded rather than truncated: truncation biases every cursor up and
    /// left by half a point, which is not visible but is wrong, and rounding
    /// costs nothing.
    #[must_use]
    pub fn to_document(&self, x: f32, y: f32, w: f32, h: f32) -> Option<Cursor> {
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some(Cursor::new(
            (x / w * DOC[0]).round() as i32,
            (y / h * DOC[1]).round() as i32,
        ))
    }

    /// A document-space cursor as a position inside the document area.
    ///
    /// Window points, because that is what Rune's `anchored_rect` takes.
    ///
    /// `None` until the area has been laid out, because placing a cursor
    /// against a surface of unknown size would put every peer in the corner
    /// for one frame — a visible twitch on join.
    #[must_use]
    pub fn to_screen(&self, cursor: Cursor) -> Option<(f32, f32)> {
        let [x, y, w, h] = self.surface;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some((
            x + cursor.x as f32 / DOC[0] * w,
            y + cursor.y as f32 / DOC[1] * h,
        ))
    }

    /// Move this editor's pointer. Does not send — [`Live::tick`] decides when.
    pub const fn point(&mut self, cursor: Option<Cursor>) {
        self.announcer.point(cursor);
    }

    /// Who else is in the file.
    #[must_use]
    pub const fn peers(&self) -> &Presence {
        self.link.peers()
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
                // Say hello without waiting out a heartbeat: a peer nobody can
                // see for three seconds after they reconnect looks broken.
                self.announcer.resend();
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

        // Presence, both ways. The announcer decides whether this tick is one
        // that talks; most are not, because most ticks are a still pointer.
        if let Some((name, cursor, following)) = self.announcer.due(now) {
            self.link.announce(&name, cursor, following);
        }
        let expired = self.link.tick(now);

        let landed = self.receive() + expired;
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
            Ok(mut wire) => {
                // The new socket needs the same wake as the old one, or the
                // tab goes quiet from here on.
                if let Some(wake) = self.wake.clone() {
                    wire.on_message(wake);
                }
                *self.link.transport_mut() = wire;
            }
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
                // `Others` reaches every connection except the sender, and in
                // a one-client exchange that is nobody. The presence tests
                // below drive two clients, where it is observable.
                let (Reply::Direct(m) | Reply::Broadcast(m)) = reply else {
                    continue;
                };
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod presence_tests {
    use super::*;
    use sync::{Reply, Room};

    fn open() -> Live {
        let mut live = Live::new(crate::document::seeded(), Loopback::open());
        live.connect();
        live
    }

    /// Carry presence both ways between two editors through one room.
    fn exchange(live: &mut Live, room: &mut Room, actor: u32, others: &mut [(&mut Live, u32)]) {
        for message in live.outbound() {
            for reply in room.serve(actor, message) {
                match reply {
                    Reply::Direct(m) => live.pump([m]),
                    Reply::Broadcast(m) => {
                        live.pump([m.clone()]);
                        for (other, _) in others.iter_mut() {
                            other.pump([m.clone()]);
                        }
                    }
                    // Everyone except the sender — which is what makes a
                    // cursor appear in the other tab and not in this one.
                    Reply::Others(m) => {
                        for (other, _) in others.iter_mut() {
                            other.pump([m.clone()]);
                        }
                    }
                }
            }
        }
    }

    /// **The headline.** Moving the pointer in one editor moves a cursor in
    /// the other.
    #[test]
    fn a_pointer_in_one_editor_appears_in_the_other() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        a.set_name("Mira");
        b.set_name("Theo");
        let (actor_a, actor_b) = (room.join(), room.join());

        a.point(Some(Cursor::new(720, 450)));
        a.tick(0.0);
        exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);

        let seen: Vec<_> = b.peers().peers().collect();
        assert_eq!(seen.len(), 1, "B sees somebody");
        assert_eq!(seen[0].name, "Mira");
        assert_eq!(seen[0].cursor, Some(Cursor::new(720, 450)));
        assert!(a.peers().is_empty(), "and A does not see itself");
    }

    /// A cursor must land where the sender's pointer actually was, on a
    /// window of a different size. This is what document space is for.
    #[test]
    fn a_cursor_survives_two_different_window_sizes() {
        let sender = open();
        // A wide window: the pointer is at the middle of an 800x500 plate.
        let at = sender
            .to_document(400.0, 250.0, 800.0, 500.0)
            .expect("a position");
        assert_eq!(at, Cursor::new(720, 450), "the middle of the document");

        // A narrow one, laid out at a different size and offset.
        let mut viewer = open();
        viewer.measured([240.0, 36.0, 400.0, 300.0]);
        let (x, y) = viewer.to_screen(at).expect("a screen position");
        assert!(
            (x - (240.0 + 200.0)).abs() < 0.5 && (y - (36.0 + 150.0)).abs() < 0.5,
            "still the middle of the plate, not the middle of the window: {x},{y}"
        );
    }

    #[test]
    fn a_cursor_is_not_placed_before_the_surface_is_known() {
        let live = open();
        assert_eq!(
            live.to_screen(Cursor::new(0, 0)),
            None,
            "every peer in the corner for one frame is a visible twitch"
        );
    }

    #[test]
    fn a_pointer_outside_a_zero_sized_plate_is_not_a_position() {
        let live = open();
        assert_eq!(live.to_document(1.0, 1.0, 0.0, 0.0), None);
    }

    /// The conversion must not bias every cursor up and left.
    #[test]
    fn document_coordinates_round_rather_than_truncate() {
        let live = open();
        // 0.6 of a document point.
        let at = live
            .to_document(0.6, 0.6, DOC[0], DOC[1])
            .expect("a position");
        assert_eq!(at, Cursor::new(1, 1), "rounded, not floored");
    }

    #[test]
    fn a_peer_that_leaves_stops_being_drawn() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        a.set_name("Mira");
        let (actor_a, actor_b) = (room.join(), room.join());

        a.point(Some(Cursor::new(1, 1)));
        a.tick(0.0);
        exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
        assert_eq!(b.peers().len(), 1);

        for reply in room.leave(actor_a) {
            if let Reply::Others(m) = reply {
                b.pump([m]);
            }
        }
        assert!(b.peers().is_empty());
    }

    /// A tab that crashed never says goodbye.
    #[test]
    fn a_silent_peer_expires_on_a_tick() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        a.set_name("Mira");
        let (actor_a, actor_b) = (room.join(), room.join());
        a.point(Some(Cursor::new(1, 1)));
        a.tick(0.0);
        b.tick(0.0);
        exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
        assert_eq!(b.peers().len(), 1);

        b.tick(sync::presence::TIMEOUT + 0.1);
        assert!(b.peers().is_empty(), "gone without a goodbye");
    }

    /// Losing the link must not leave a room full of cursors on screen.
    #[test]
    fn going_offline_clears_the_other_cursors() {
        let mut room = Room::new();
        let (mut a, mut b) = (open(), open());
        a.set_name("Mira");
        let (actor_a, actor_b) = (room.join(), room.join());
        a.point(Some(Cursor::new(1, 1)));
        a.tick(0.0);
        exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
        assert_eq!(b.peers().len(), 1);

        b.link.transport_mut().disconnect();
        b.tick(1.0);
        assert!(
            b.peers().is_empty(),
            "their connection is gone, so drawing them is drawing a lie"
        );
    }

    /// Presence must never become an op, no matter how much the pointer moves.
    #[test]
    fn moving_the_pointer_never_queues_an_op() {
        let mut room = Room::new();
        let mut live = open();
        let actor = room.join();

        let mut now = 0.0;
        for i in 0..200 {
            now += 0.01;
            live.point(Some(Cursor::new(i, i)));
            live.tick(now);
            exchange(&mut live, &mut room, actor, &mut []);
        }

        assert!(live.link.pending().is_empty(), "nothing queued");
        assert!(room.log().is_empty(), "and nothing logged");
        assert_eq!(live.revision, 0, "and the document never changed");
    }

    /// An offline editor keeps working, and its cursor is simply not sent.
    #[test]
    fn an_offline_pointer_is_dropped_rather_than_queued() {
        let mut live = Live::new(crate::document::seeded(), Loopback::default());
        live.point(Some(Cursor::new(5, 5)));
        live.tick(0.0);

        assert!(live.outbound().is_empty(), "nothing went out");
        assert!(live.link.pending().is_empty(), "and nothing is waiting to");
        assert_eq!(live.status(), Status::Offline);
    }

    /// A peer nobody can see for three seconds after a reconnect looks broken.
    #[test]
    fn reconnecting_announces_without_waiting_for_a_heartbeat() {
        let mut live = Live::new(crate::document::seeded(), Loopback::open());
        live.tick(0.0);
        live.point(Some(Cursor::new(1, 1)));
        live.tick(0.1);
        live.outbound();

        live.link.transport_mut().disconnect();
        live.tick(1.0);
        live.link.transport_mut().reconnect();
        live.tick(1.1);

        let sent = live.outbound();
        assert!(
            sent.iter()
                .any(|m| matches!(m, docwire::ClientMessage::Presence { .. })),
            "said hello straight away: {sent:?}"
        );
    }
}
