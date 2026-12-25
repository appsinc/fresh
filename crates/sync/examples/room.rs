//! A document room for local development, over a real WebSocket.
//!
//! ```sh
//! cargo run -p sync --example room          # ws://127.0.0.1:8810
//! cargo run -p sync --example room -- 9000  # another port
//! ```
//!
//! # What this is, and what it is not
//!
//! The behaviour is [`sync::Room`] — the contract `apps/api`'s `DocRoom`
//! implements, held in one place so this server, `tests/socket.rs` and the
//! editor's tests cannot drift from each other. **This file is only the socket**:
//! accept, decode, hand to the room, fan the answer out.
//!
//! **It is not the Durable Object.** The deployed path to one is
//! `GET /files/:id/document`, which authenticates through `apps/auth` and reads
//! a file row from Postgres — a stack that has never run against real
//! infrastructure (`0028-auth-deployment`, blocked three rounds) and which
//! `apps/api` owns rather than path C. So the client half is proven over a real
//! socket here, and the client against the deployed route is not proven at all.
//! Saying which is which is the point of this comment.

// **Native only, and the gate has to be here.** `just test-wasm` builds this
// crate for `wasm32`, examples included, and `tokio` is a native-only
// dev-dependency — so without this the whole suite fails to compile on a target
// this file was never meant to run on. An empty `main` is what an example needs
// to still be an example there.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
use native::main;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::Arc;

    use docwire::{ClientMessage, ServerMessage};
    use futures_util::{SinkExt, StreamExt};
    use sync::{Reply, Room};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::{Mutex, broadcast};
    use tokio_tungstenite::tungstenite::Message;

    #[tokio::main]
    pub(crate) async fn main() {
        let port: u16 = std::env::args()
            .nth(1)
            .and_then(|a| a.parse().ok())
            .unwrap_or(8810);
        let address = format!("127.0.0.1:{port}");

        let listener = TcpListener::bind(&address)
            .await
            .unwrap_or_else(|e| panic!("cannot bind {address}: {e}"));

        let room = Arc::new(Mutex::new(Room::new()));
        // Every connection subscribes; a send reaches all of them including the
        // sender, which is what makes the echo that acknowledges an op.
        // `(skip, payload)`: a presence broadcast carries the actor it came
        // from so that connection can ignore its own, which is what makes
        // `Reply::Others` expressible over one channel.
        let (fanout, _) = broadcast::channel::<(Option<u32>, String)>(256);

        eprintln!("room: ws://{address}  (DocRoom's contract, not the Durable Object)");

        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let room = Arc::clone(&room);
            let fanout = fanout.clone();
            tokio::spawn(async move {
                if let Err(e) = serve(stream, room, fanout).await {
                    eprintln!("room: connection ended: {e}");
                }
            });
        }
    }

    type Failure = Box<dyn std::error::Error + Send + Sync>;

    async fn serve(
        stream: TcpStream,
        room: Arc<Mutex<Room>>,
        fanout: broadcast::Sender<(Option<u32>, String)>,
    ) -> Result<(), Failure> {
        let websocket = tokio_tungstenite::accept_async(stream).await?;
        let (mut sink, mut source) = websocket.split();

        // Assigned on connect and never taken from a message, so a client cannot
        // forge another editor's writes and win a last-writer-wins tie-break.
        let actor = room.lock().await.join();
        eprintln!("room: actor {actor} joined");

        // **The departure has to happen however the loop ends.** Every `?`
        // below returns from this function, and a socket erroring is the
        // *normal* way a closing tab shows up — "sending after closing" is
        // what a browser gives you when it has gone. An early return that
        // skipped the leave left the peer's cursor on every other screen until
        // the ten-second expiry, which is exactly the lag the explicit leave
        // exists to avoid.
        //
        // `tests/socket.rs` has the same shape and happened to use `break`
        // rather than `?`, which is why its closed-tab test passed while this
        // was broken. A test double that differs from the thing it doubles is
        // a test that proves something else.
        let outcome = pump(&mut sink, &mut source, &room, &fanout, actor).await;

        for reply in room.lock().await.leave(actor) {
            if let Ok(payload) = serde_json::to_string(reply.message()) {
                let _ = fanout.send((Some(actor), payload));
            }
        }

        eprintln!("room: actor {actor} left");
        outcome
    }

    /// The connection, until it ends. Any exit is a departure.
    async fn pump<S, R>(
        sink: &mut S,
        source: &mut R,
        room: &Arc<Mutex<Room>>,
        fanout: &broadcast::Sender<(Option<u32>, String)>,
        actor: u32,
    ) -> Result<(), Failure>
    where
        S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
        R: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
    {
        let mut inbox = fanout.subscribe();

        loop {
            tokio::select! {
                // Anything the room broadcast, including this connection's own
                // accepted ops — the echo is what acknowledges them.
                received = inbox.recv() => {
                    match received {
                        Ok((skip, _)) if skip == Some(actor) => {
                            // Our own presence. An editor draws every cursor it
                            // is told about, so this would be a second cursor
                            // chasing the real one.
                        }
                        Ok((_, text)) => sink.send(Message::Text(text)).await?,
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            eprintln!("room: actor {actor} lagged {n} messages");
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                frame = source.next() => {
                    let Some(frame) = frame else { break };
                    let Message::Text(text) = frame? else {
                        // Binary frames are not part of the protocol, and `DocRoom`
                        // says so on its side too.
                        say(sink, &refusal("expected a text frame")).await?;
                        continue;
                    };

                    let incoming: ClientMessage = match serde_json::from_str(&text) {
                        Ok(message) => message,
                        Err(e) => {
                            say(sink, &refusal(&e.to_string())).await?;
                            continue;
                        }
                    };

                    for reply in room.lock().await.serve(actor, incoming) {
                        let payload = serde_json::to_string(reply.message())?;
                        match reply {
                            Reply::Direct(_) => sink.send(Message::Text(payload)).await?,
                            // Broadcast rather than reply: every editor learns about
                            // an edit the same way, and the sender's own echo is
                            // what tells it the room has the op.
                            Reply::Broadcast(_) => { let _ = fanout.send((None, payload)); }
                            Reply::Others(_) => { let _ = fanout.send((Some(actor), payload)); }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    fn refusal(reason: &str) -> ServerMessage {
        ServerMessage::Error {
            reason: reason.to_owned(),
        }
    }

    async fn say<S>(sink: &mut S, message: &ServerMessage) -> Result<(), Failure>
    where
        S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
    {
        sink.send(Message::Text(serde_json::to_string(message)?))
            .await
            .map_err(Into::into)
    }
}
