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
        tokio::spawn(async move {
            while let Some(message) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    writer_open.store(false, Ordering::SeqCst);
                    break;
                }
            }
        });

        let reader_inbox = Arc::clone(&inbox);
        let reader_open = Arc::clone(&open);
        tokio::spawn(async move {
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
        }
    }

    /// Drop the link from the client's side, as a lost network would.
    fn cut(&self) {
        self.open.store(false, Ordering::SeqCst);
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
        if quiet {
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
    let (fanout, _) = broadcast::channel::<String>(256);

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
async fn connection(stream: TcpStream, room: Arc<Mutex<Room>>, fanout: broadcast::Sender<String>) {
    let Ok(websocket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (mut sink, mut source) = websocket.split();
    let actor = room.lock().await.join();
    let mut inbox = fanout.subscribe();

    loop {
        tokio::select! {
            received = inbox.recv() => {
                let Ok(text) = received else { break };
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
                        Reply::Broadcast(_) => { let _ = fanout.send(payload); }
                    }
                }
            }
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
