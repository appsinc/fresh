//! The desktop's transport, against a real server on a real socket.
//!
//! Everything here is the wire: a TCP listener, a WebSocket handshake, JSON
//! framing, and a client on another thread. Nothing is doubled — `socket.rs`
//! records what a double costs, having once passed a closed-socket test with a
//! `break` where the code it stood in for had a `?`.
//!
//! **Not proven here:** TLS, which needs a certificate and a name to verify it
//! against. What crosses `wss://` for the first time is the deployed
//! `GET /files/:id/document`, and the acceptance shot in
//! `0013-screen-d06-landing` is what says it worked.

#![cfg(not(target_arch = "wasm32"))]

use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use docwire::{ClientMessage, ServerMessage};
use sync::{NativeSocket, SendError, Transport};
use tungstenite::handshake::server::{Request, Response};
use tungstenite::{Message, WebSocket};

/// Long enough for a loopback handshake on a loaded machine, short enough that
/// a hang is a failed test rather than a stalled suite.
const PATIENCE: Duration = Duration::from_secs(5);

/// Run `check` until it is true or [`PATIENCE`] runs out.
fn until(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if check() {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

/// Collect messages until one arrives, draining as the editor's frame would.
fn next_message(socket: &mut NativeSocket) -> ServerMessage {
    let mut seen = Vec::new();
    until("a message from the room", || {
        seen.extend(socket.poll());
        !seen.is_empty()
    });
    seen.remove(0)
}

/// A server on a loopback port, run by `serve` on its own thread.
///
/// Returns the port and a channel carrying whatever the connection handler
/// decided was worth reporting back.
fn server<T: Send + 'static>(
    serve: impl FnOnce(TcpListener) -> T + Send + 'static,
) -> (u16, Receiver<T>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("an address").port();
    let (report, reported) = channel();
    thread::spawn(move || {
        let _ = report.send(serve(listener));
    });
    (port, reported)
}

/// Accept one connection, with the handshake request handed to `inspect`.
fn accept(listener: &TcpListener, inspect: impl FnOnce(&Request)) -> WebSocket<TcpStream> {
    let (stream, _) = listener.accept().expect("a connection");
    let mut inspect = Some(inspect);
    tungstenite::accept_hdr(stream, |request: &Request, response: Response| {
        if let Some(inspect) = inspect.take() {
            inspect(request);
        }
        Ok(response)
    })
    .expect("a websocket handshake")
}

#[test]
fn an_op_goes_out_and_the_rooms_answer_comes_back() {
    // The whole transport in one test: handshake, send, receive, decode.
    let (port, asked) = server(|listener| {
        let mut room = accept(&listener, |_| {});
        let asked = room.read().expect("a frame");
        room.send(Message::Text(
            serde_json::to_string(&ServerMessage::Snapshot { ops: Vec::new() }).unwrap(),
        ))
        .expect("the client is listening");
        // Held open until the client has had its answer; dropping here would
        // race the close against the read.
        thread::sleep(Duration::from_millis(200));
        asked.to_string()
    });

    let mut socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), None);
    until("the socket to open", || socket.is_open());

    socket.send(&ClientMessage::Sync).expect("an open socket");
    assert_eq!(
        next_message(&mut socket),
        ServerMessage::Snapshot { ops: Vec::new() }
    );

    let asked: ClientMessage = serde_json::from_str(&asked.recv().expect("the room's report"))
        .expect("the room could read what we sent");
    assert_eq!(asked, ClientMessage::Sync);
}

#[test]
fn the_access_token_rides_the_handshake() {
    // A browser cannot set this header, which is the reason this transport
    // exists rather than the browser one being reused: `/files/:id/document`
    // authorizes a socket exactly as it authorizes every other request.
    let (port, header) = server(|listener| {
        let mut seen = None;
        let room = accept(&listener, |request| {
            seen = request
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(std::string::ToString::to_string);
        });
        thread::sleep(Duration::from_millis(100));
        drop(room);
        seen
    });

    let socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), Some("a-real-token"));
    until("the socket to open", || socket.is_open());

    assert_eq!(
        header.recv().expect("the room's report").as_deref(),
        Some("Bearer a-real-token")
    );
}

#[test]
fn a_room_that_goes_away_mid_session_ends_the_link_and_says_why() {
    // The failure path `AGENTS.md` asks for. An editor whose socket dies must
    // find out: `is_open` going false is what puts the queue back in charge,
    // and an edit made afterwards has to stay queued rather than be handed to
    // a socket that is gone.
    let closed = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&closed);
    let (port, _done) = server(move |listener| {
        let room = accept(&listener, |_| {});
        // Long enough for the client to finish its own handshake and report
        // itself open. Cutting the connection the instant it is accepted is a
        // *failed connection*, which is the test above, not this one.
        thread::sleep(Duration::from_millis(150));
        // Dropped without a close frame: the connection is cut, which is what
        // a laptop lid or a dropped network actually does.
        drop(room);
        signal.store(true, Ordering::SeqCst);
    });

    let mut socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), None);
    until("the socket to open", || socket.is_open());
    until("the room to go away", || closed.load(Ordering::SeqCst));

    until("the link to notice", || !socket.is_open());
    assert!(
        socket.failure().is_some(),
        "the link ended with nothing to tell the person"
    );
    assert_eq!(socket.send(&ClientMessage::Sync), Err(SendError::Closed));
}

#[test]
fn a_room_that_is_not_there_is_offline_rather_than_an_error() {
    // Local-first: an unreachable server is ordinary operation, so the editor
    // opens, the ops queue, and nothing is lost. The port is bound and then
    // dropped, so it is a real address with nothing listening.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        listener.local_addr().expect("an address").port()
    };

    let mut socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), None);
    until("the attempt to fail", || socket.failure().is_some());
    assert!(!socket.is_open());
    assert_eq!(socket.send(&ClientMessage::Sync), Err(SendError::Closed));
    assert!(socket.poll().is_empty());
}

#[test]
fn a_frame_the_protocol_does_not_have_is_kept_rather_than_dropped() {
    // The two ends disagreeing about the wire format is the one cause of this,
    // and a silent discard is a sync bug nobody can see.
    let (port, _done) = server(|listener| {
        let mut room = accept(&listener, |_| {});
        room.send(Message::Text("{\"type\":\"nonsense\"}".to_string()))
            .expect("the client is listening");
        room.send(Message::Binary(vec![1, 2, 3]))
            .expect("the client is listening");
        thread::sleep(Duration::from_millis(300));
    });

    let mut socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), None);
    until("both frames to be refused", || {
        socket.undecodable().len() >= 2
    });
    assert!(socket.poll().is_empty(), "nothing decodable arrived");
}

#[test]
fn dropping_the_transport_closes_the_socket() {
    // Correctness rather than tidiness: a room that still believes this editor
    // is present draws a cursor for somebody who has gone.
    let (port, ended) = server(|listener| {
        let mut room = accept(&listener, |_| {});
        loop {
            match room.read() {
                Ok(Message::Close(_)) | Err(_) => return true,
                Ok(_) => {}
            }
        }
    });

    let socket = NativeSocket::connect(&format!("ws://127.0.0.1:{port}"), None);
    until("the socket to open", || socket.is_open());
    drop(socket);

    assert!(
        ended
            .recv_timeout(PATIENCE)
            .expect("the room should see the connection end")
    );
}

/// Not a test of ours: a guard on the assumption the whole design rests on.
///
/// The worker alternates between the outbound queue and a timed-out read, so
/// if a read ever blocked indefinitely the editor would go mute while looking
/// connected. This asserts the platform reports a timeout the way the loop
/// expects — `WouldBlock` on macOS, `TimedOut` on Linux.
#[test]
fn a_read_timeout_is_reported_as_the_loop_expects() {
    let (port, _done) = server(|listener| {
        let room = accept(&listener, |_| {});
        thread::sleep(Duration::from_millis(400));
        drop(room);
    });

    let stream = TcpStream::connect(("127.0.0.1", port)).expect("a connection");
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .expect("a timeout");
    let error = stream.peek(&mut [0u8; 1]).expect_err("nothing to read");
    assert!(
        matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        "a timed-out read reported {:?}, which the pump treats as fatal",
        error.kind()
    );
}

#[test]
fn a_transport_with_no_room_is_simply_offline() {
    // What a desktop editor holds before it knows which document it is for.
    // It must behave as an ordinary offline link — refusing sends, delivering
    // nothing, and reopening into the same quiet state rather than dialling.
    let mut socket = NativeSocket::offline();
    assert!(!socket.is_open());
    assert_eq!(socket.send(&ClientMessage::Sync), Err(SendError::Closed));
    assert!(socket.poll().is_empty());
    assert_eq!(socket.failure(), None, "offline is a state, not a failure");

    sync::Reopen::reopen(&mut socket).expect("reopening nothing is not an error");
    assert!(!socket.is_open());
}
