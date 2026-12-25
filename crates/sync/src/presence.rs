//! Who else is in the file, and where their pointer is.
//!
//! # Presence is not CRDT state
//!
//! Everything else in this crate exists to make sure an edit is never lost.
//! Presence is the opposite: a cursor position is worthless three seconds
//! after it was true, so losing one is a non-event and **keeping** one is the
//! bug. Three consequences, each of which is a test:
//!
//! - a presence message is **never queued**. Offline, it is dropped
//! - the room **never writes it to the op log**
//! - a peer who stops talking **expires**, because a tab that was closed by
//!   the operating system, lost its network, or crashed never says goodbye
//!
//! The explicit leave exists anyway, because waiting out an expiry is the
//! difference between a tool that feels alive and one that feels laggy. Expiry
//! is the backstop, not the mechanism.
//!
//! # Colour is derived, never negotiated
//!
//! Two editors must agree about who is orange without exchanging a message
//! about it. So a peer's colour is a pure function of the actor the room
//! assigned them, which every observer already has.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use docwire::{Cursor, Peer};

/// How long a peer may go unheard before its cursor is dropped, in seconds.
///
/// Long enough to ride out a stalled frame or a slow network — the shell
/// announces far more often than this — and short enough that a cursor left
/// behind by a closed laptop is gone before anyone wonders who it is.
pub const TIMEOUT: f64 = 10.0;

/// Somebody else in the file, with the last time we heard from them.
#[derive(Debug, Clone, PartialEq)]
pub struct Present {
    pub actor: u32,
    pub name: String,
    pub cursor: Option<Cursor>,
    pub following: Option<u32>,
    /// Host clock, in seconds, when this peer was last heard from.
    pub last_seen: f64,
}

impl Present {
    /// The index into a presence palette for this peer.
    ///
    /// **A pure function of the actor**, so every editor in the room agrees
    /// about who is which colour without a message being spent on it. The
    /// caller owns the palette — `crates/sync` has no business knowing what a
    /// colour is — and only needs to keep its length stable.
    #[must_use]
    pub const fn colour(&self, palette_len: usize) -> usize {
        colour_for(self.actor, palette_len)
    }
}

/// The palette slot for an actor.
///
/// Actors start at 1 (D-062), so subtracting one puts the first editor at slot
/// zero and makes a two-colour palette alternate rather than giving the first
/// two editors the same colour.
#[must_use]
pub const fn colour_for(actor: u32, palette_len: usize) -> usize {
    if palette_len == 0 {
        return 0;
    }
    (actor.saturating_sub(1) as usize) % palette_len
}

/// Everyone else, as this editor currently understands it.
///
/// Never contains this editor: the room does not echo an editor's own
/// presence back, because a client draws every peer it is told about and its
/// own would be a second cursor chasing the real one.
#[derive(Debug, Clone, Default)]
pub struct Presence {
    peers: BTreeMap<u32, Present>,
}

impl Presence {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record what a peer just said about itself.
    pub fn saw(&mut self, peer: Peer, now: f64) {
        self.peers.insert(
            peer.actor,
            Present {
                actor: peer.actor,
                name: peer.name,
                cursor: peer.cursor,
                following: peer.following,
                last_seen: now,
            },
        );
    }

    /// A peer's connection closed.
    pub fn left(&mut self, actor: u32) -> bool {
        self.peers.remove(&actor).is_some()
    }

    /// Drop anyone unheard for longer than [`TIMEOUT`], and say how many went.
    ///
    /// Returns a count rather than nothing so a caller knows whether the view
    /// changed, which is what it repaints on.
    pub fn expire(&mut self, now: f64) -> usize {
        let before = self.peers.len();
        self.peers.retain(|_, p| now - p.last_seen < TIMEOUT);
        before - self.peers.len()
    }

    /// Everyone, in a stable order.
    ///
    /// Ordered by actor, which is join order, so an avatar stack does not
    /// reshuffle itself every time somebody moves a pointer.
    pub fn peers(&self) -> impl Iterator<Item = &Present> {
        self.peers.values()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    /// Everyone with a pointer actually over the document.
    ///
    /// A peer with no cursor is still *here* — they belong in the avatar stack
    /// and the count — they simply have nothing to draw on the canvas.
    pub fn cursors(&self) -> impl Iterator<Item = (&Present, Cursor)> {
        self.peers.values().filter_map(|p| p.cursor.map(|c| (p, c)))
    }

    #[must_use]
    pub fn get(&self, actor: u32) -> Option<&Present> {
        self.peers.get(&actor)
    }

    /// Forget everyone.
    ///
    /// Used when the link drops: every peer we knew about was known through a
    /// connection that no longer exists, and keeping their cursors on screen
    /// would show a room that is not there. The reconnect is told who is here.
    pub fn clear(&mut self) {
        self.peers.clear();
    }
}

/// This editor's own presence, and whether it is worth sending again.
///
/// **The throttle is here rather than in the shell** because every shell would
/// otherwise have to reinvent it, and a shell that forgot would send a message
/// per pointer sample — which on a trackpad is hundreds a second.
#[derive(Debug, Clone)]
pub struct Announcer {
    name: String,
    cursor: Option<Cursor>,
    following: Option<u32>,
    /// When the last message went out, on the host clock.
    last_sent: Option<f64>,
    /// What was in it, so an unchanged cursor is not re-sent.
    last_cursor: Option<Cursor>,
    interval: f64,
}

/// How often a moving pointer is announced, in seconds.
///
/// 20 a second. Below the frame rate, above the rate at which a person
/// perceives a cursor as lagging, and two orders of magnitude below what a
/// trackpad produces.
pub const INTERVAL: f64 = 0.05;

/// How often presence is re-announced when nothing is moving, in seconds.
///
/// A peer who sits still must not expire, and the only thing that stops that
/// is a message. Comfortably inside [`TIMEOUT`] so one lost heartbeat is not a
/// disappearing cursor.
pub const HEARTBEAT: f64 = 3.0;

impl Announcer {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            cursor: None,
            following: None,
            last_sent: None,
            last_cursor: None,
            interval: INTERVAL,
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    #[must_use]
    pub const fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    /// Move this editor's pointer. Does not send: [`Announcer::due`] decides.
    pub const fn point(&mut self, cursor: Option<Cursor>) {
        self.cursor = cursor;
    }

    pub const fn follow(&mut self, actor: Option<u32>) {
        self.following = actor;
    }

    #[must_use]
    pub const fn following(&self) -> Option<u32> {
        self.following
    }

    /// Whether to announce now, and what to say.
    ///
    /// Three reasons to send: the pointer moved and the throttle has elapsed,
    /// the heartbeat is due, or nothing has ever been sent. Anything else is
    /// silence, which is the common case while a person is typing.
    pub fn due(&mut self, now: f64) -> Option<(String, Option<Cursor>, Option<u32>)> {
        let send = match self.last_sent {
            None => true,
            Some(then) => {
                let moved = self.cursor != self.last_cursor;
                let elapsed = now - then;
                (moved && elapsed >= self.interval) || elapsed >= HEARTBEAT
            }
        };
        if !send {
            return None;
        }
        self.last_sent = Some(now);
        self.last_cursor = self.cursor;
        Some((self.name.to_string(), self.cursor, self.following))
    }

    /// Forget what was sent, so the next tick announces unconditionally.
    ///
    /// Called on reconnect: the room that heard the last message is gone, and
    /// a peer who waits out a heartbeat before saying hello is a peer nobody
    /// can see for three seconds.
    pub const fn resend(&mut self) {
        self.last_sent = None;
        self.last_cursor = None;
    }
}

/// The peers an editor knows about, as a list a view can draw.
#[must_use]
pub fn snapshot(presence: &Presence) -> Vec<Present> {
    presence.peers().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn peer(actor: u32, name: &str) -> Peer {
        Peer {
            actor,
            name: name.to_string(),
            cursor: Some(Cursor::new(10, 20)),
            following: None,
        }
    }

    #[test]
    fn a_peer_is_remembered_and_can_be_replaced() {
        let mut p = Presence::new();
        p.saw(peer(1, "Mira"), 0.0);
        assert_eq!(p.len(), 1);

        p.saw(
            Peer {
                cursor: Some(Cursor::new(99, 99)),
                ..peer(1, "Mira")
            },
            1.0,
        );
        assert_eq!(p.len(), 1, "the same actor is one peer, not two");
        assert_eq!(p.get(1).and_then(|x| x.cursor), Some(Cursor::new(99, 99)));
    }

    #[test]
    fn a_peer_that_leaves_is_gone_at_once() {
        let mut p = Presence::new();
        p.saw(peer(1, "Mira"), 0.0);
        assert!(p.left(1));
        assert!(p.is_empty());
        assert!(!p.left(1), "leaving twice is not an event");
    }

    /// A tab closed by the operating system never says goodbye.
    #[test]
    fn a_peer_that_stops_talking_expires() {
        let mut p = Presence::new();
        p.saw(peer(1, "Mira"), 0.0);
        p.saw(peer(2, "Theo"), 0.0);

        assert_eq!(p.expire(TIMEOUT - 0.1), 0, "not yet");
        assert_eq!(p.len(), 2);

        p.saw(peer(2, "Theo"), TIMEOUT - 0.1);
        assert_eq!(p.expire(TIMEOUT + 0.1), 1, "only the silent one");
        assert_eq!(p.len(), 1);
        assert!(p.get(2).is_some(), "Theo kept talking");
    }

    /// Both editors must agree about who is orange without a message about it.
    #[test]
    fn colour_is_a_pure_function_of_the_actor() {
        assert_eq!(colour_for(1, 4), colour_for(1, 4));
        assert_ne!(
            colour_for(1, 4),
            colour_for(2, 4),
            "the first two editors differ"
        );
        assert_eq!(colour_for(5, 4), colour_for(1, 4), "and it wraps");
    }

    /// Actors start at 1 (D-062). An off-by-one here would give the first two
    /// editors the same colour in a two-colour palette.
    #[test]
    fn the_first_actor_takes_the_first_slot() {
        assert_eq!(colour_for(1, 2), 0);
        assert_eq!(colour_for(2, 2), 1);
        assert_eq!(
            colour_for(0, 2),
            0,
            "and an unassigned actor does not panic"
        );
        assert_eq!(colour_for(1, 0), 0, "nor does an empty palette");
    }

    /// A peer with no pointer over the document is still in the room.
    #[test]
    fn a_peer_without_a_cursor_is_still_present() {
        let mut p = Presence::new();
        p.saw(
            Peer {
                cursor: None,
                ..peer(1, "Mira")
            },
            0.0,
        );
        assert_eq!(p.len(), 1, "in the count and the avatar stack");
        assert_eq!(p.cursors().count(), 0, "with nothing to draw on the canvas");
    }

    #[test]
    fn peers_come_back_in_join_order() {
        let mut p = Presence::new();
        p.saw(peer(3, "Cass"), 0.0);
        p.saw(peer(1, "Mira"), 0.0);
        p.saw(peer(2, "Theo"), 0.0);
        let names: Vec<&str> = p.peers().map(|x| x.name.as_str()).collect();
        assert_eq!(
            names,
            ["Mira", "Theo", "Cass"],
            "so an avatar stack does not reshuffle when somebody twitches"
        );
    }

    #[test]
    fn dropping_the_link_forgets_everyone() {
        let mut p = Presence::new();
        p.saw(peer(1, "Mira"), 0.0);
        p.clear();
        assert!(p.is_empty(), "their connection is gone, so they are");
    }

    // --- the announcer -----------------------------------------------------

    #[test]
    fn the_first_announcement_goes_out_immediately() {
        let mut a = Announcer::new("Me");
        assert!(a.due(0.0).is_some(), "nobody can see a silent peer");
    }

    /// A trackpad produces hundreds of samples a second. Each one must not be
    /// a message.
    #[test]
    fn a_moving_pointer_is_throttled() {
        let mut a = Announcer::new("Me");
        a.due(0.0);

        let mut sent = 0;
        let mut now = 0.0;
        // One second of samples at 200Hz.
        for i in 0..200 {
            now += 0.005;
            a.point(Some(Cursor::new(i, i)));
            if a.due(now).is_some() {
                sent += 1;
            }
        }
        assert!(
            (18..=21).contains(&sent),
            "about twenty a second, not two hundred: {sent}"
        );
    }

    #[test]
    fn a_pointer_that_has_not_moved_is_not_re_announced() {
        let mut a = Announcer::new("Me");
        a.point(Some(Cursor::new(1, 1)));
        a.due(0.0);

        assert!(a.due(0.0 + INTERVAL * 2.0).is_none(), "nothing changed");
    }

    /// A peer who sits still must not expire. The heartbeat is the only thing
    /// stopping that.
    #[test]
    fn a_still_pointer_still_beats_before_it_would_expire() {
        let mut a = Announcer::new("Me");
        a.point(Some(Cursor::new(1, 1)));
        a.due(0.0);

        assert!(a.due(HEARTBEAT + 0.01).is_some(), "a heartbeat went out");
        // Two heartbeats must fit inside the timeout, or one lost message is a
        // disappearing cursor. `const` so it is checked at compile time rather
        // than asserted at run time — clippy is right that an assertion on two
        // constants proves nothing about a running program.
        const _: () = assert!(HEARTBEAT * 2.0 < TIMEOUT);
    }

    #[test]
    fn a_reconnect_announces_without_waiting_for_the_heartbeat() {
        let mut a = Announcer::new("Me");
        a.point(Some(Cursor::new(1, 1)));
        a.due(0.0);
        assert!(a.due(0.01).is_none());

        a.resend();
        assert!(
            a.due(0.02).is_some(),
            "the room that heard the last one is gone"
        );
    }

    #[test]
    fn leaving_the_document_is_announced_as_a_change() {
        let mut a = Announcer::new("Me");
        a.point(Some(Cursor::new(1, 1)));
        a.due(0.0);

        a.point(None);
        let (_, cursor, _) = a.due(INTERVAL).expect("an absent pointer is news");
        assert_eq!(cursor, None);
    }
}
