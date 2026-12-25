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
mod sync_tests;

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
mod presence_tests;
