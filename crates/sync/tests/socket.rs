//! Two clients converge over a **real** socket.
//!
//! Everything else in this crate's suite runs both ends in one process through
//! `Loopback`, which is the right way to test a queue and the wrong way to
//! claim a network works. This file puts a TCP listener, a WebSocket handshake,
//! JSON framing and two separate connections between the two clients, so what
//! converges has actually been serialised, sent, received and decoded.
//!
//! The room is [`sync::Room`] — the same contract `examples/room.rs` serves and
//! `apps/api`'s `DocRoom` implements. The clients are [`sync::Link`], the same
//! queue `apps/web` edits through. What is new here, and only here, is the wire.
//!
//! **Not proven by this file:** the browser's `SocketTransport` (`web_sys`
//! cannot run natively — two browser tabs are its proof) and the deployed
//! `GET /files/:id/document` route, which needs auth and Postgres.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crdt::{Document, Op, Stamp};
use docwire::Cursor;
use docwire::{ClientMessage, ServerMessage};
use futures_util::{SinkExt, StreamExt};
use sync::{Link, OPTIMISTIC_ACTOR, Reply, Room, SendError, Status, Transport};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, broadcast, mpsc};
use tokio_tungstenite::tungstenite::Message;

/// A real `Transport` over a native WebSocket.
///
/// `Transport::poll` is deliberately synchronous: the browser fills a buffer
/// from a `message` callback and the editor drains it on a frame. This mirrors
/// that shape with a reader task filling the buffer instead of a callback,
/// which is why `Link` needs no async variant to be exercised over a real
/// socket.
#[derive(Debug)]
struct Wire {
    outbound: mpsc::UnboundedSender<Message>,
    inbox: Arc<std::sync::Mutex<Vec<ServerMessage>>>,
    open: Arc<AtomicBool>,
    /// The reader and writer tasks. Held so dropping this transport actually
    /// closes the connection — mirroring `SocketTransport`, which closes its
    /// browser socket on drop so a peer's cursor goes when their tab does.
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Wire {
    async fn connect(port: u16) -> Self {
        let (stream, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
            .await
            .expect("the room is listening");
        let (mut sink, mut source) = stream.split();

        let inbox = Arc::new(std::sync::Mutex::new(Vec::new()));
        let open = Arc::new(AtomicBool::new(true));
        let (outbound, mut queued) = mpsc::unbounded_channel::<Message>();

        let writer_open = Arc::clone(&open);
        let writer = tokio::spawn(async move {
            while let Some(message) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    writer_open.store(false, Ordering::SeqCst);
                    break;
                }
            }
        });

        let reader_inbox = Arc::clone(&inbox);
        let reader_open = Arc::clone(&open);
        let reader = tokio::spawn(async move {
            while let Some(Ok(frame)) = source.next().await {
                if let Message::Text(text) = frame
                    && let Ok(message) = serde_json::from_str::<ServerMessage>(&text)
                {
                    reader_inbox.lock().expect("inbox").push(message);
                }
            }
            reader_open.store(false, Ordering::SeqCst);
        });

        Self {
            outbound,
            inbox,
            open,
            tasks: vec![writer, reader],
        }
    }

    /// Drop the link from the client's side, as a lost network would.
    ///
    /// The socket itself stays up: this is the client deciding it is offline,
    /// which is what a `Link` sees when a send fails. A tab *closing* is
    /// `Drop`, below, and the room learns about that one.
    fn cut(&self) {
        self.open.store(false, Ordering::SeqCst);
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.open.store(false, Ordering::SeqCst);
        // Aborting the reader drops its half of the stream, which closes the
        // connection, which is how the room finds out the tab has gone.
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Transport for Wire {
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    fn send(&mut self, message: &ClientMessage) -> Result<(), SendError> {
        if !self.is_open() {
            return Err(SendError::Closed);
        }
        let text = serde_json::to_string(message).map_err(|e| SendError::Failed(e.to_string()))?;
        self.outbound
            .send(Message::Text(text))
            .map_err(|_| SendError::Closed)
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        core::mem::take(&mut *self.inbox.lock().expect("inbox"))
    }
}

/// An editor: a document and a link to the room.
struct Client {
    doc: Document,
    link: Link<Wire>,
    lamport: u64,
}

impl Client {
    async fn join(port: u16) -> Self {
        let mut link = Link::new(Wire::connect(port).await);
        link.connected();
        Self {
            doc: Document::new(),
            link,
            lamport: 0,
        }
    }

    /// Edit locally first, then queue — the order that makes offline normal.
    fn set(&mut self, node: u64, key: &str, value: &str) {
        self.lamport += 1;
        let op = Op::SetProperty {
            node,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: Stamp::new(self.lamport, OPTIMISTIC_ACTOR),
        };
        self.doc.apply(&op);
        self.link.record(core::slice::from_ref(&op));
    }

    /// Take whatever the socket delivered and apply it.
    fn drain(&mut self) -> usize {
        let ops = self.link.receive();
        let landed = ops.len();
        for op in &ops {
            self.doc.apply(op);
            // A remote op can carry a higher Lamport than anything local. Not
            // advancing past it would make the next local edit lose a tie-break
            // it should win, which looks like an edit that silently did nothing.
            self.lamport = self.lamport.max(op.stamp().lamport);
        }
        landed
    }

    fn get(&self, node: u64, key: &str) -> Option<&str> {
        self.doc.get(node, key)
    }
}

/// Give the socket time to carry what was sent, then apply it.
///
/// Polling rather than a fixed sleep: a loopback socket is fast but not
/// instant, and a test that waits a flat 50ms is a test that is flaky on a
/// loaded machine and slow on an idle one.
async fn settle(clients: &mut [&mut Client]) {
    // Same trap as `settle_presence`: an empty first poll means "not yet", not
    // "done". Quiet has to hold for several passes in a row before it counts.
    let mut quiet_run = 0;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let mut quiet = true;
        for client in clients.iter_mut() {
            if client.drain() > 0 {
                quiet = false;
            }
            if !client.link.pending().is_empty() {
                quiet = false;
            }
        }
        quiet_run = if quiet { quiet_run + 1 } else { 0 };
        if quiet_run >= QUIET_PASSES {
            return;
        }
    }
    panic!("the room never settled");
}

/// Start a room on an ephemeral port and return it.
async fn room() -> (u16, Arc<Mutex<Room>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let room = Arc::new(Mutex::new(Room::new()));
    // `(skip, payload)` — the actor a presence broadcast came from, so that
    // connection can ignore its own. See `examples/room.rs`, which does the
    // same thing for the same reason.
    let (fanout, _) = broadcast::channel::<(Option<u32>, String)>(256);

    let served = Arc::clone(&room);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let room = Arc::clone(&served);
            let fanout = fanout.clone();
            tokio::spawn(connection(stream, room, fanout));
        }
    });

    (port, room)
}

/// One connection. The socket only — the behaviour is `Room`'s.
///
/// **The departure runs however the loop ends.** `examples/room.rs` once used
/// `?` inside its loop and returned before announcing a leave, so a tab
/// closing — which arrives as a socket error, not a clean end — left its
/// cursor on every other screen until the expiry. This file used `break`
/// everywhere and passed while that was broken: a test double that differs
/// from the thing it doubles proves something else. The structure is now the
/// same in both, so the next version of that mistake fails here.
async fn connection(
    stream: TcpStream,
    room: Arc<Mutex<Room>>,
    fanout: broadcast::Sender<(Option<u32>, String)>,
) {
    let Ok(websocket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (mut sink, mut source) = websocket.split();
    let actor = room.lock().await.join();
    let mut inbox = fanout.subscribe();

    let gone = {
        let room = Arc::clone(&room);
        let fanout = fanout.clone();
        move || (room, fanout)
    };

    loop {
        tokio::select! {
            received = inbox.recv() => {
                let Ok((skip, text)) = received else { break };
                if skip == Some(actor) { continue }
                if sink.send(Message::Text(text)).await.is_err() { break }
            }
            frame = source.next() => {
                let Some(Ok(Message::Text(text))) = frame else { break };
                let Ok(incoming) = serde_json::from_str::<ClientMessage>(&text) else { continue };
                for reply in room.lock().await.serve(actor, incoming) {
                    let payload = serde_json::to_string(reply.message()).expect("encodable");
                    match reply {
                        Reply::Direct(_) => {
                            if sink.send(Message::Text(payload)).await.is_err() { return }
                        }
                        Reply::Broadcast(_) => { let _ = fanout.send((None, payload)); }
                        Reply::Others(_) => { let _ = fanout.send((Some(actor), payload)); }
                    }
                }
            }
        }
    }

    // The tab closed. Say so, rather than leaving a cursor behind until the
    // other clients' expiry notices.
    let (room, fanout) = gone();
    for reply in room.lock().await.leave(actor) {
        if let Ok(payload) = serde_json::to_string(reply.message()) {
            let _ = fanout.send((Some(actor), payload));
        }
    }
}

const NAME: &str = "prop:name";
const NODE: u64 = 1;

/// **The headline.** Two clients, one room, one document, over a real socket.
#[tokio::test]
async fn an_edit_in_one_client_reaches_the_other_over_the_wire() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;

    a.set(NODE, NAME, "From A");
    settle(&mut [&mut a, &mut b]).await;

    assert_eq!(b.get(NODE, NAME), Some("From A"), "it crossed the wire");
    assert_eq!(a.get(NODE, NAME), b.get(NODE, NAME), "and they agree");
    assert!(a.link.pending().is_empty(), "the echo acknowledged it");
    assert_eq!(a.link.status(), Status::Synced);
}

/// The room's actor supersedes the optimistic one, so the two clients agree on
/// *whose* edit it was and not merely on the value (D-062).
#[tokio::test]
async fn the_rooms_actor_replaces_the_optimistic_one() {
    let (port, room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;

    a.set(NODE, NAME, "Stamped");
    settle(&mut [&mut a, &mut b]).await;

    let log = room.lock().await.log().to_vec();
    assert_eq!(log.len(), 1, "one op, once");
    assert_ne!(
        log[0].actor, OPTIMISTIC_ACTOR,
        "the room assigned its own actor"
    );
    assert_eq!(
        a.doc.get(NODE, NAME),
        room.lock().await.document().get(NODE, NAME),
        "the client agrees with the room"
    );
}

/// Both edit the same property, one of them offline. The CRDT decides, both
/// clients and the room reach the same answer, and nothing is lost.
#[tokio::test]
async fn two_clients_editing_the_same_property_converge_after_a_disconnection() {
    let (port, room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;
    settle(&mut [&mut a, &mut b]).await;

    // B loses the network and keeps working. Offline is normal operation.
    b.link.transport().cut();
    b.link.disconnected();
    b.set(NODE, NAME, "From B");
    assert_eq!(b.link.status(), Status::Offline);
    assert_eq!(b.link.pending().len(), 1, "the edit is held, not dropped");
    assert_eq!(b.get(NODE, NAME), Some("From B"), "and visible locally");

    a.set(NODE, NAME, "From A");
    settle(&mut [&mut a]).await;

    // B comes back on a fresh socket and flushes what it queued.
    let mut rejoined = Client::join(port).await;
    rejoined.doc = core::mem::replace(&mut b.doc, Document::new());
    rejoined.lamport = b.lamport;
    for op in b.link.pending() {
        rejoined.link.record(core::slice::from_ref(
            &op.clone().into_op(OPTIMISTIC_ACTOR).expect("decodes"),
        ));
    }
    settle(&mut [&mut a, &mut rejoined]).await;
    settle(&mut [&mut a, &mut rejoined]).await;

    let settled = a.get(NODE, NAME).map(ToOwned::to_owned);
    assert_eq!(
        settled.as_deref(),
        rejoined.get(NODE, NAME),
        "both clients agree"
    );
    assert_eq!(
        settled.as_deref(),
        room.lock().await.document().get(NODE, NAME),
        "and so does the room"
    );
    assert!(
        settled.as_deref() == Some("From A") || settled.as_deref() == Some("From B"),
        "one edit wins rather than a merge of the two strings: {settled:?}"
    );
    assert_eq!(room.lock().await.log().len(), 2, "neither edit was dropped");
}

/// A client that joins after the fact is told how the document got there.
#[tokio::test]
async fn a_late_client_is_given_the_whole_log() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    a.set(NODE, NAME, "Already here");
    a.set(NODE, "prop:fill", "#ff0000");
    settle(&mut [&mut a]).await;

    // Joining sends `Sync`, which is answered with the whole log.
    let mut late = Client::join(port).await;
    settle(&mut [&mut late]).await;

    assert_eq!(late.get(NODE, NAME), Some("Already here"));
    assert_eq!(late.get(NODE, "prop:fill"), Some("#ff0000"));
}

/// Three clients, interleaved edits to different properties — the case where a
/// broadcast that reached only the sender would still look like it worked.
#[tokio::test]
async fn three_clients_all_see_each_others_edits() {
    let (port, room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;
    let mut c = Client::join(port).await;
    settle(&mut [&mut a, &mut b, &mut c]).await;

    a.set(NODE, "prop:name", "A's name");
    settle(&mut [&mut a, &mut b, &mut c]).await;
    b.set(NODE, "prop:fill", "B's fill");
    settle(&mut [&mut a, &mut b, &mut c]).await;
    c.set(NODE, "prop:width", "C's width");
    settle(&mut [&mut a, &mut b, &mut c]).await;

    for (who, client) in [("a", &a), ("b", &b), ("c", &c)] {
        assert_eq!(client.get(NODE, "prop:name"), Some("A's name"), "{who}");
        assert_eq!(client.get(NODE, "prop:fill"), Some("B's fill"), "{who}");
        assert_eq!(client.get(NODE, "prop:width"), Some("C's width"), "{who}");
    }
    assert_eq!(room.lock().await.log().len(), 3);
}

// --- presence ---------------------------------------------------------------

impl Client {
    /// Say where this editor's pointer is.
    fn point(&mut self, name: &str, at: Option<(i32, i32)>) -> bool {
        self.link
            .announce(name, at.map(|(x, y)| Cursor::new(x, y)), None)
    }

    fn peer_names(&self) -> Vec<String> {
        self.link.peers().peers().map(|p| p.name.clone()).collect()
    }
}

/// Wait until every client has drained whatever the socket delivered.
///
/// **"Nothing arrived" is not "everything arrived".** This polled for 5ms and
/// treated an empty receive as settled — so on a machine slow enough that the
/// first message had not landed yet, it returned immediately and declared
/// success, and the assertion that followed saw an empty peer list. It failed
/// that way inside an emulated container and would fail the same way on a
/// loaded runner; the speed of the machine was deciding whether the test
/// passed.
///
/// So quiet only counts once something has actually been delivered, and it has
/// to stay quiet for several consecutive passes. A run where nothing ever
/// arrives now exhausts the budget and the caller's assertion fails loudly,
/// rather than passing on a technicality.
const QUIET_PASSES: u32 = 3;

async fn settle_presence(clients: &mut [&mut Client]) {
    let mut delivered = false;
    let mut quiet_run = 0;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let mut quiet = true;
        for client in clients.iter_mut() {
            if !client.link.receive().is_empty() {
                quiet = false;
                delivered = true;
            }
        }
        quiet_run = if quiet { quiet_run + 1 } else { 0 };
        if delivered && quiet_run >= QUIET_PASSES {
            return;
        }
    }
}

/// **The headline for this slice.** Two editors, one room, each seeing the
/// other's cursor — over a real socket.
#[tokio::test]
async fn two_editors_see_each_others_cursors() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;
    a.link.tick(0.0);
    b.link.tick(0.0);

    assert!(a.point("Mira", Some((120, 40))));
    assert!(b.point("Theo", Some((300, 200))));
    settle_presence(&mut [&mut a, &mut b]).await;

    assert_eq!(a.peer_names(), ["Theo"], "A sees B");
    assert_eq!(b.peer_names(), ["Mira"], "B sees A");

    let (_, cursor) = a.link.peers().cursors().next().expect("a cursor");
    assert_eq!(cursor, Cursor::new(300, 200), "where B actually is");
}

/// An editor draws every cursor it is told about, so its own would be a second
/// cursor chasing the real one.
#[tokio::test]
async fn an_editor_never_receives_its_own_cursor() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    a.link.tick(0.0);

    for i in 0..5 {
        a.point("Mira", Some((i, i)));
    }
    settle_presence(&mut [&mut a]).await;

    assert!(a.link.peers().is_empty(), "alone in the room");
}

/// The invariant, over the wire this time: a design file's history must never
/// fill up with mouse positions.
#[tokio::test]
async fn cursors_crossing_the_wire_never_reach_the_op_log() {
    let (port, room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;

    for i in 0..50 {
        a.point("Mira", Some((i, i)));
        b.point("Theo", Some((-i, i)));
    }
    settle_presence(&mut [&mut a, &mut b]).await;

    assert!(room.lock().await.log().is_empty(), "not one op");

    // And an edit still works alongside it.
    a.set(NODE, NAME, "An edit");
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(room.lock().await.log().len(), 1, "exactly the edit");
}

/// Closing a tab must take its cursor with it, immediately.
#[tokio::test]
async fn a_closed_tab_takes_its_cursor_with_it() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;
    a.link.tick(0.0);

    b.point("Theo", Some((1, 1)));
    settle_presence(&mut [&mut a, &mut b]).await;
    assert_eq!(a.peer_names(), ["Theo"]);

    // B's tab closes.
    drop(b);
    settle_presence(&mut [&mut a]).await;

    assert!(
        a.link.peers().is_empty(),
        "gone when the tab went, not ten seconds later"
    );
}

/// A newcomer opens into a room that already has people in it.
#[tokio::test]
async fn a_late_editor_is_told_who_is_already_here() {
    let (port, _room) = room().await;
    let mut a = Client::join(port).await;
    let mut b = Client::join(port).await;
    a.point("Mira", Some((5, 5)));
    b.point("Theo", Some((6, 6)));
    settle_presence(&mut [&mut a, &mut b]).await;

    // C joins, which sends `Sync`.
    let mut c = Client::join(port).await;
    c.link.tick(0.0);
    settle_presence(&mut [&mut c]).await;

    let mut names = c.peer_names();
    names.sort();
    assert_eq!(
        names,
        ["Mira", "Theo"],
        "not an empty room that fills in as people twitch"
    );
}
