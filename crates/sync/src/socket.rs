//! A real `Transport`, over a browser WebSocket.
//!
//! The poll-based [`Transport`] trait was built for this: a socket's messages
//! arrive on the browser's event loop, not on ours, so the callback pushes into
//! a buffer and [`Transport::poll`] drains it whenever the host's frame runs.
//! An `async` trait would have forced an executor into a crate that must stay
//! free of one.
//!
//! **Closing is not an error.** `SendError::Closed` is returned while the socket
//! is connecting, closing or closed, and [`crate::SyncClient`] treats all three
//! as ordinary — the op stays queued and goes out when the link returns. That is
//! the whole offline story, and it needs no special case here.

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use docwire::{ClientMessage, ServerMessage};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{MessageEvent, WebSocket};

use crate::transport::{SendError, Transport};

/// What the socket's callbacks write and `poll` reads.
///
/// `Rc<RefCell<..>>` because the browser owns the callbacks and we own the
/// transport, and the two meet on the same thread — wasm has no other thread to
/// race with, which is what makes this safe rather than merely convenient.
#[derive(Debug, Default)]
struct Inbox {
    messages: Vec<ServerMessage>,
    /// Frames that arrived and could not be read. Kept rather than dropped: a
    /// protocol mismatch that silently discards is a sync bug nobody can see.
    undecodable: Vec<String>,
}

/// A link to a document's room over a WebSocket.
pub struct SocketTransport {
    socket: WebSocket,
    inbox: Rc<RefCell<Inbox>>,
    /// Held because dropping a `Closure` detaches it from the browser, and a
    /// detached `onmessage` is a socket that silently stops delivering.
    _on_message: Closure<dyn FnMut(MessageEvent)>,
}

impl core::fmt::Debug for SocketTransport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SocketTransport")
            .field("url", &self.socket.url())
            .field("ready_state", &self.socket.ready_state())
            .finish_non_exhaustive()
    }
}

impl SocketTransport {
    /// Open a socket to `url`.
    ///
    /// Returns as soon as the socket is *constructed*, not when it is open —
    /// the browser connects asynchronously. Until it opens, `is_open` is false
    /// and sends queue, which is the same state as being offline and is handled
    /// by the same code.
    ///
    /// # Errors
    /// The browser's message if the URL is not one it will open.
    pub fn open(url: &str) -> Result<Self, String> {
        let socket = WebSocket::new(url).map_err(describe)?;
        let inbox = Rc::new(RefCell::new(Inbox::default()));

        let sink = Rc::clone(&inbox);
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let Some(text) = event.data().as_string() else {
                // Binary frames are not part of the protocol. `DocRoom` says so
                // on its side too, and both ends agreeing is the point.
                sink.borrow_mut()
                    .undecodable
                    .push("binary frame".to_string());
                return;
            };
            match serde_json::from_str::<ServerMessage>(&text) {
                Ok(message) => sink.borrow_mut().messages.push(message),
                Err(e) => sink.borrow_mut().undecodable.push(e.to_string()),
            }
        });
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));

        Ok(Self {
            socket,
            inbox,
            _on_message: on_message,
        })
    }

    /// Frames that arrived and could not be decoded.
    ///
    /// Surfaced rather than counted: the only reason this list is ever non-empty
    /// is that the two ends disagree about the wire format, and that is worth a
    /// loud message rather than a silent counter.
    #[must_use]
    pub fn undecodable(&self) -> Vec<String> {
        self.inbox.borrow().undecodable.clone()
    }

    /// The socket's URL, for a status line.
    #[must_use]
    pub fn url(&self) -> String {
        self.socket.url()
    }

    /// Close the socket deliberately.
    pub fn close(&self) {
        let _ = self.socket.close();
    }
}

/// Closing on drop is not tidiness, it is correctness.
///
/// A transport nobody holds is one nobody will read again, but the browser
/// keeps the socket alive until it collects the object. For ops that is merely
/// wasteful. For **presence** it is visible: the room goes on believing that
/// editor is here, and every other tab draws a cursor belonging to somebody
/// who has gone, until the expiry eventually notices. Closing here is what
/// turns that into the room saying so immediately.
impl Drop for SocketTransport {
    fn drop(&mut self) {
        self.close();
    }
}

impl Transport for SocketTransport {
    fn is_open(&self) -> bool {
        self.socket.ready_state() == WebSocket::OPEN
    }

    fn send(&mut self, message: &ClientMessage) -> Result<(), SendError> {
        if !self.is_open() {
            // Connecting, closing and closed are one answer, because the
            // caller's response to all three is the same: keep it queued.
            return Err(SendError::Closed);
        }
        let text = serde_json::to_string(message).map_err(|e| SendError::Failed(e.to_string()))?;
        self.socket
            .send_with_str(&text)
            .map_err(|e| SendError::Failed(describe(e)))
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        core::mem::take(&mut self.inbox.borrow_mut().messages)
    }
}

/// A `JsValue` error as something a person can read.
fn describe(value: wasm_bindgen::JsValue) -> String {
    value
        .as_string()
        .or_else(|| value.dyn_ref::<js_sys::Error>().map(|e| e.message().into()))
        .unwrap_or_else(|| "the browser refused the socket".to_string())
}
