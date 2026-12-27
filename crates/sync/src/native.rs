//! A real [`Transport`] over a native WebSocket.
//!
//! The browser half of this crate has had one since round three
//! ([`crate::socket`]); the desktop has had **none**, which is why
//! `apps/desktop` shipped an editor whose document existed only in memory. This
//! is that gap closed (D-086).
//!
//! # Why a thread, and not an executor
//!
//! `crates/sync` may not depend on `tokio` — the contract in its README, and
//! the reason [`Transport`] is poll-based rather than `async`. The shell that
//! owns this is Rune's event loop, and a second async runtime inside it buys
//! nothing for one socket. So the socket lives on one ordinary thread, exactly
//! as `apps/desktop`'s sign-in does, and the editor drains a buffer on a frame
//! — the same shape as the browser's `onmessage` callback filling an inbox.
//!
//! # Why one thread and not two
//!
//! A reader thread and a writer thread would need two handles to the socket.
//! Over plain TCP that is `try_clone`; over TLS it is not possible at all
//! without wrapping every write in a lock that the blocking reader would hold
//! for as long as it is blocked — which is a writer that never runs. So one
//! thread alternates: drain whatever the editor has queued, then wait briefly
//! on the socket. [`POLL`] is how long it waits, and therefore the worst case
//! an outgoing op can sit before it goes out.
//!
//! # Closing
//!
//! Dropping the transport asks the thread to close, and the thread does it
//! within [`POLL`]. It is deliberately **not** joined: a drop happens on the
//! UI thread, and a thread still inside a TLS handshake would block it for as
//! long as the connection takes to fail. The close still happens promptly;
//! it just does not happen *before* the drop returns.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use docwire::{ClientMessage, ServerMessage};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::transport::{Reopen, SendError, Transport};

/// How long the worker waits on the socket before looking at the outbound
/// queue again.
///
/// It is the latency a local edit can add before leaving the machine, so it is
/// small; it is also a syscall per interval on an idle connection, so it is not
/// smaller. Ten milliseconds is below a frame at 60Hz and costs a hundred
/// timed-out reads a second, which is nothing next to the render.
const POLL: Duration = Duration::from_millis(10);

/// Something to call when a frame arrives.
///
/// `Arc` and `Send + Sync`, unlike the browser's `Rc` equivalent: here the
/// waking happens on the socket thread and the host is on another. Still not
/// Rune's `Waker` — this crate does not depend on a UI framework, and the shell
/// adapts whatever its host provides.
pub type NativeWake = Arc<dyn Fn() + Send + Sync>;

/// What the socket thread writes and the editor reads.
#[derive(Default)]
struct Shared {
    inbox: Mutex<Vec<ServerMessage>>,
    /// Frames that arrived and could not be read. Kept rather than dropped: the
    /// only cause is the two ends disagreeing about the wire format, and that
    /// deserves a loud message rather than a silent counter.
    undecodable: Mutex<Vec<String>>,
    /// Open, in the sense `Transport::is_open` means: the handshake finished
    /// and the socket has not ended.
    open: AtomicBool,
    /// Why the link ended, when it ended for a reason worth telling somebody.
    failure: Mutex<Option<String>>,
    /// Set by `Drop`, read by the thread.
    shutdown: AtomicBool,
    wake: Mutex<Option<NativeWake>>,
}

impl Shared {
    /// Record the end of the link and wake the host so it redraws.
    fn finish(&self, failure: Option<String>) {
        self.open.store(false, Ordering::SeqCst);
        if let Some(reason) = failure
            && let Ok(mut slot) = self.failure.lock()
        {
            *slot = Some(reason);
        }
        self.wake();
    }

    fn wake(&self) {
        // Cloned out and the lock released before calling: the host is very
        // likely to come straight back round to `poll`, and a handler that
        // reached back in here would deadlock rather than panic.
        let wake = self.wake.lock().ok().and_then(|w| w.clone());
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// A link to a document's room over a native WebSocket.
pub struct NativeSocket {
    url: String,
    /// Kept so the link can be dialled again without the shell holding the
    /// credential on its behalf.
    bearer: Option<String>,
    outbound: Sender<Message>,
    shared: Arc<Shared>,
}

impl core::fmt::Debug for NativeSocket {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeSocket")
            .field("url", &self.url)
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl NativeSocket {
    /// Open a socket to `url`, sending `bearer` as the `Authorization` header.
    ///
    /// Returns as soon as the thread is *spawned*, not when the socket is open
    /// — the handshake, DNS and TLS all happen on that thread. Until it opens,
    /// `is_open` is false and sends are refused, which is the same state as
    /// being offline and is handled by the same code in [`crate::SyncClient`].
    ///
    /// **The header is why this exists in the shape it does.** A browser cannot
    /// set one on a WebSocket, which is why `apps/web` carries its token
    /// another way; a desktop client can, so `GET /files/:id/document`
    /// authorizes it exactly as it authorizes every other request.
    #[must_use]
    pub fn connect(url: &str, bearer: Option<&str>) -> Self {
        let shared = Arc::new(Shared::default());
        let (outbound, queued) = channel::<Message>();

        let worker = Arc::clone(&shared);
        let target = url.to_string();
        let credential = bearer.map(ToString::to_string);

        // Named, because a panic or a stack trace that says `<unnamed>` in a
        // product with one socket is a needless minute.
        let spawned = std::thread::Builder::new()
            .name("fresh-sync".to_string())
            .spawn(move || {
                let mut socket = match handshake(&target, credential.as_deref()) {
                    Ok(socket) => socket,
                    Err(reason) => {
                        worker.finish(Some(reason));
                        return;
                    }
                };
                worker.open.store(true, Ordering::SeqCst);
                worker.wake();

                let ending = pump(&mut socket, &queued, &worker);
                let _ = socket.close(None);
                worker.finish(ending);
            });

        if let Err(e) = spawned {
            shared.finish(Some(e.to_string()));
        }

        Self {
            url: url.to_string(),
            bearer: bearer.map(ToString::to_string),
            outbound,
            shared,
        }
    }

    /// A transport with no room to reach: the local-first default.
    ///
    /// **Not a test fixture.** A desktop editor opens before it knows which
    /// document it is for — at launch, signed out, or with the network down —
    /// and "no room yet" is the same state as "offline", which the queue
    /// already handles. Dialling a port that cannot answer would do the same
    /// job and leave a thread failing a connection nobody asked for.
    #[must_use]
    pub fn offline() -> Self {
        let (outbound, _queued) = channel::<Message>();
        Self {
            url: String::new(),
            bearer: None,
            outbound,
            shared: Arc::new(Shared::default()),
        }
    }

    /// Why the link ended, in words a person can act on.
    ///
    /// `None` while it is healthy, and also when it ended because we asked it
    /// to — a socket closed on purpose is not a failure to report.
    #[must_use]
    pub fn failure(&self) -> Option<String> {
        self.shared.failure.lock().ok().and_then(|f| f.clone())
    }

    /// Ask the host for a frame whenever a message lands.
    ///
    /// **This is what makes the editor live rather than merely connected.** The
    /// socket thread has no way to cause a repaint, and a UI host that is idle
    /// has no reason to run. Without this the inbox fills and is drained only
    /// the next time something *else* causes a frame — a mouse move, a
    /// keystroke, a resize. The symptom is a document that updates the instant
    /// you touch it and never otherwise, which is `apps/web`'s recorded bug and
    /// reads as a network problem when it is not.
    pub fn on_message(&mut self, wake: NativeWake) {
        if let Ok(mut slot) = self.shared.wake.lock() {
            *slot = Some(wake);
        }
    }

    /// Frames that arrived and could not be decoded.
    #[must_use]
    pub fn undecodable(&self) -> Vec<String> {
        self.shared
            .undecodable
            .lock()
            .map(|u| u.clone())
            .unwrap_or_default()
    }

    /// The socket's URL, for a status line.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Asking the thread to close is correctness, not tidiness: the room goes on
/// believing this editor is present until it hears otherwise.
impl Drop for NativeSocket {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
    }
}

/// Dialling again, with the wake carried across.
///
/// A fresh socket has a fresh inbox and therefore no callback, and a transport
/// that cannot wake the host is an editor that silently stops updating from
/// the moment it reconnects. Doing it here means no shell can forget.
impl Reopen for NativeSocket {
    fn reopen(&mut self) -> Result<(), String> {
        // Nothing to dial. An offline transport stays offline rather than
        // spending a thread per retry on an address that does not exist.
        if self.url.is_empty() {
            return Ok(());
        }
        let wake = self.shared.wake.lock().ok().and_then(|w| w.clone());
        let mut fresh = Self::connect(&self.url, self.bearer.as_deref());
        if let Some(wake) = wake {
            fresh.on_message(wake);
        }
        // Assigning drops the old transport, whose `Drop` asks its thread to
        // close — so the previous socket goes without being waited on.
        *self = fresh;
        Ok(())
    }
}

impl Transport for NativeSocket {
    fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::SeqCst)
    }

    fn send(&mut self, message: &ClientMessage) -> Result<(), SendError> {
        if !self.is_open() {
            // Connecting, closing and closed are one answer, because the
            // caller's response to all three is the same: keep it queued.
            return Err(SendError::Closed);
        }
        let text = serde_json::to_string(message).map_err(|e| SendError::Failed(e.to_string()))?;
        self.outbound
            .send(Message::Text(text))
            .map_err(|_| SendError::Closed)
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        self.shared
            .inbox
            .lock()
            .map(|mut inbox| core::mem::take(&mut *inbox))
            .unwrap_or_default()
    }
}

/// Connect, with the bearer token on the request.
fn handshake(
    url: &str,
    bearer: Option<&str>,
) -> Result<WebSocket<MaybeTlsStream<std::net::TcpStream>>, String> {
    let mut request = url
        .into_client_request()
        .map_err(|e| format!("that is not a websocket address: {e}"))?;
    if let Some(token) = bearer {
        let value = format!("Bearer {token}")
            .parse()
            .map_err(|_| "the access token is not a valid header value".to_string())?;
        request.headers_mut().insert("authorization", value);
    }

    let (socket, _response) =
        tungstenite::connect(request).map_err(|e| format!("could not reach the document: {e}"))?;

    // **The read timeout is the whole design.** Without it `read` blocks until
    // a frame arrives and nothing this client wants to send ever leaves.
    if let Err(e) = timeout(socket.get_ref(), POLL) {
        return Err(format!("could not set a read timeout: {e}"));
    }
    Ok(socket)
}

/// The socket's own deadline, reached through whichever stream it turned out
/// to be. `MaybeTlsStream` is `#[non_exhaustive]`, so an unknown variant is a
/// real possibility rather than a formality — and one we must not pretend to
/// have handled, because a socket with no timeout never sends.
fn timeout(stream: &MaybeTlsStream<std::net::TcpStream>, after: Duration) -> std::io::Result<()> {
    match stream {
        MaybeTlsStream::Plain(tcp) => tcp.set_read_timeout(Some(after)),
        // `StreamOwned` keeps the socket it was built on as a public field.
        MaybeTlsStream::Rustls(tls) => tls.sock.set_read_timeout(Some(after)),
        _ => Err(std::io::Error::other("unrecognised stream")),
    }
}

/// Alternate between sending what is queued and waiting for a frame.
///
/// Returns why the link ended, or `None` when it ended because we asked.
fn pump(
    socket: &mut WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    queued: &std::sync::mpsc::Receiver<Message>,
    shared: &Shared,
) -> Option<String> {
    loop {
        if shared.shutdown.load(Ordering::SeqCst) {
            return None;
        }

        loop {
            match queued.try_recv() {
                Ok(message) => {
                    if let Err(e) = socket.send(message) {
                        return Some(e.to_string());
                    }
                }
                // The editor has gone. Nothing left to send, and nobody to
                // deliver to: end the link rather than hold it open.
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => break,
            }
        }

        match socket.read() {
            Ok(Message::Text(text)) => {
                match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(message) => {
                        if let Ok(mut inbox) = shared.inbox.lock() {
                            inbox.push(message);
                        }
                    }
                    Err(e) => note(shared, &e.to_string()),
                }
                shared.wake();
            }
            // Not part of the protocol, on either end. `DocRoom` says so on its
            // side, and both ends agreeing is the point.
            Ok(Message::Binary(_)) => note(shared, "binary frame"),
            Ok(Message::Close(_)) => return Some("the document closed the connection".to_string()),
            // Ping, Pong and Frame: tungstenite answers a ping itself on the
            // next write, so there is nothing for this loop to do.
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                // The ordinary case: no frame within POLL. macOS says
                // WouldBlock and Linux says TimedOut for the same event, so
                // both are the quiet path and neither is an error.
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Some("the connection to the document was lost".to_string());
            }
            Err(e) => return Some(e.to_string()),
        }
    }
}

fn note(shared: &Shared, what: &str) {
    if let Ok(mut undecodable) = shared.undecodable.lock() {
        undecodable.push(what.to_string());
    }
}
