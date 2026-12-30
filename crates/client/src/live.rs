//! The document, live: one `Editor`, one connection, and the state machine
//! between them.
//!
//! Holds the `Editor` — one document, with selection, history and command
//! validation attached — and a [`sync::Link`], which owns the outbound queue
//! and the socket but no document of its own. Two documents in one app is a
//! divergence waiting to be found by a user.
//!
//! **Every edit takes the same path**: run the command, apply locally, record
//! the ops for the room. There is no privileged channel, which is the same rule
//! that governs MCP (D-020).

use alloc::string::String;
use alloc::vec::Vec;

use docwire::Cursor;
use sync::{Announcer, Link, Presence, Reopen, Status, Transport};

use crate::{Command, Editor};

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
/// `Debug` by hand because `Editor` is large and a dump of the whole document
/// is not what anybody reading a log wants; what they want is where the link
/// is and how many edits have landed.
pub struct Live<T: Transport + Reopen> {
    pub editor: Editor,
    pub link: Link<T>,
    /// Edits applied since the last redraw, so a caller knows to repaint.
    pub revision: u64,
    /// Ops that arrived from the room and have not been handed on yet.
    arrived: Vec<crdt::Op>,
    /// Where the room is, kept so a dropped socket can be reopened.
    url: String,
    /// What `is_open` said last tick, to catch the edge.
    was_open: bool,
    /// When to try reopening, in the host clock's seconds.
    retry_at: Option<f64>,
    /// Consecutive failed attempts, for the backoff.
    attempts: u32,
    /// Why the last attempt could not be started, when there was a reason.
    last_reopen: Option<String>,
    /// This editor's own presence, and the throttle on announcing it.
    announcer: Announcer,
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

impl<T: Transport + Reopen + core::fmt::Debug> core::fmt::Debug for Live<T> {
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
        s.finish_non_exhaustive()
    }
}

impl<T: Transport + Reopen> Live<T> {
    /// A document and the link it is edited over.
    ///
    /// `url` is what the status strip shows and what a log line names. The
    /// transport knows how to dial itself again, so this is a label rather
    /// than a mechanism — `Loopback` passes "loopback" and means it.
    #[must_use]
    pub fn new(editor: Editor, wire: T, url: impl Into<String>) -> Self {
        let was_open = wire.is_open();
        let url = url.into();
        Self {
            editor,
            link: Link::new(wire),
            revision: 0,
            arrived: Vec::new(),
            url,
            was_open,
            retry_at: None,
            attempts: 0,
            last_reopen: None,
            announcer: Announcer::new("Editor"),
            surface: [0.0; 4],
        }
    }

    /// The transport, for the one thing only a shell can do: hand it
    /// something to wake the host with.
    ///
    /// **The editor is only live once that is set.** Messages arrive on the
    /// host's own event loop — a browser callback, a socket thread — and an
    /// idle UI has no reason to run, so without a wake the inbox is drained
    /// only when something *else* causes a frame. The symptom is a document
    /// that updates the instant you touch it and never otherwise, which reads
    /// as a network fault and is not one.
    ///
    /// The wake survives a reconnect because the transport carries it, not
    /// because a caller remembers to re-attach it (`sync::Reopen`).
    pub const fn transport_mut(&mut self) -> &mut T {
        self.link.transport_mut()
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

    /// This editor's own pointer, as last given to [`Live::point`].
    #[must_use]
    pub const fn cursor(&self) -> Option<Cursor> {
        self.announcer.cursor()
    }

    /// Follow another editor, or stop (D-48). Travels with the next
    /// announcement, so the followed editor can show who is watching.
    pub const fn follow(&mut self, actor: Option<u32>) {
        self.announcer.follow(actor);
    }

    /// Who this editor is following, if anyone.
    #[must_use]
    pub const fn following(&self) -> Option<u32> {
        self.announcer.following()
    }

    /// Whether presence changed since the last ask — the repaint edge for
    /// cursors and the avatar stack. Taking it clears it.
    pub const fn take_presence_dirty(&mut self) -> bool {
        self.link.take_presence_dirty()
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

    /// Try the room again, keeping the queue.
    ///
    /// The queue lives in `Link` rather than in the transport, which is exactly
    /// why a socket can be thrown away and replaced without losing an edit. How
    /// a particular transport dials again is its own business (`sync::Reopen`)
    /// — that is what lets one state machine serve a browser socket, a desktop
    /// socket and the in-process loopback the tests run on.
    fn reopen(&mut self) {
        self.last_reopen = self.link.transport_mut().reopen().err();
    }

    /// Why the last reconnection attempt could not even be started.
    #[must_use]
    pub fn last_reopen(&self) -> Option<&str> {
        self.last_reopen.as_deref()
    }

    /// Run a command locally and queue what it produced.
    ///
    /// Returns whether anything changed, which is what a caller redraws on. A
    /// refusal is not an error here: the command set checks itself against the
    /// document before producing ops, so a refusal means the gesture did not
    /// apply, not that something broke.
    pub fn edit(&mut self, command: Command) -> bool {
        self.run(command).is_ok()
    }

    /// The same, for a caller that needs what the command produced.
    ///
    /// A gesture that re-creates a subtree gets fresh ids back and has to move
    /// the selection onto them, so the `Applied` cannot be swallowed. **Going
    /// through here rather than through `editor.run` is what puts the ops on
    /// the wire** — an edit applied to the document and not recorded is an edit
    /// only this machine will ever see.
    ///
    /// # Errors
    /// The command's own refusal, unchanged.
    pub fn run(&mut self, command: Command) -> Result<crate::editor::Applied, crate::Refusal> {
        let applied = self.editor.run(command)?;
        self.link.record(&applied.ops);
        self.revision += 1;
        Ok(applied)
    }

    /// Undo, and queue the ops that undoing produced.
    ///
    /// Undo is not a rewind of the room's log — it is new ops that happen to
    /// reverse old ones (D-035), so they travel like any other edit.
    pub fn undo(&mut self) -> Option<crate::editor::Applied> {
        let applied = self.editor.undo()?;
        self.link.record(&applied.ops);
        self.revision += 1;
        Some(applied)
    }

    /// Redo, with the same reasoning as [`Live::undo`].
    pub fn redo(&mut self) -> Option<crate::editor::Applied> {
        let applied = self.editor.redo()?;
        self.link.record(&applied.ops);
        self.revision += 1;
        Some(applied)
    }

    /// Ops made locally but not by a command: the shell's own MCP server.
    ///
    /// Already stamped and already in the agent's log, so they are *applied*
    /// rather than re-run — re-running them as commands would mint a second
    /// set with new stamps. They are recorded all the same, because an agent's
    /// edit is an edit: D-020 says local MCP is never a privileged path around
    /// the CRDT, and a path that skipped the queue would be exactly that.
    pub fn incorporate(&mut self, ops: &[crdt::Op]) {
        if ops.is_empty() {
            return;
        }
        self.editor.receive(ops);
        self.link.record(ops);
        self.revision += 1;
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
        let landed = ops.len();
        self.arrived.extend(ops);
        landed
    }

    /// Ops that arrived from the room since this was last called.
    ///
    /// **A shell with a local MCP mount has to see these.** An agent reads the
    /// document from an op log of its own, and a log that never hears about a
    /// collaborator's edit is a second, quietly stale copy of the same file
    /// (D-020). Draining rather than peeking, because they are delivered once.
    pub fn drain_arrived(&mut self) -> Vec<crdt::Op> {
        core::mem::take(&mut self.arrived)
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

impl Live<sync::Loopback> {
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
mod fixture;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod sync_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod presence_tests;
