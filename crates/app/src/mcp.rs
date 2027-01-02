//! Local MCP: the agent's way into the running editor.
//!
//! **This is why unlimited free MCP is cheap.** A local call runs in this
//! process, against this process's document. It costs no request, no socket and
//! no token, and it works with the network unplugged. The loopback boundary is
//! the trust boundary: a caller that can reach `127.0.0.1` is already running as
//! the user, so a token would prove nothing that the boundary does not. Metering
//! it would be pointless as well as hostile (D-020), and there is deliberately
//! no counter anywhere in this file.
//!
//! **Byte-identical to remote, because it is the same code.** Both mounts build
//! `mcp::Server` over [`LogHost`] replayed from an op log, run one request, and
//! take whatever the tool staged. `apps/api`'s Durable Object does exactly this
//! per request. D-020's "one identical tool surface" is a compile-time fact
//! here, not a promise: there is no local-only tool, no local-only argument and
//! no local-only branch inside a tool.
//!
//! **MCP is not a privileged path around the CRDT.** A tool produces ops, the
//! ops go on the log, and the UI drains them through `Editor::receive` — the
//! same door `crates/sync` delivers a remote editor's ops through. An agent's
//! edit is an ordinary edit that happened to come from an agent, which is also
//! what makes it undoable, mergeable and visible.
//!
//! # Two transports
//!
//! **stdio**, for a harness that launches us as a subprocess: newline-delimited
//! JSON-RPC on stdin and stdout, which is the MCP default.
//!
//! **localhost HTTP**, so a harness connects to an editor that is *already
//! running* without being registered as a plugin first. That is the one that
//! matters in practice — the designer has Fresh open, and the agent should be
//! able to reach the document they are looking at.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use crdt::{Actor, Op};
use mcp::{LogHost, Server};

/// The actor a local agent edits as.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const AGENT_ACTOR: Actor = 2;

/// The port the HTTP transport binds on native desktop.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const PORT: u16 = 7341;

/// The shared document behind both transports.
///
/// The op log *is* the document here, exactly as it is in the Durable Object:
/// state is rebuilt per request rather than held, so a request cannot observe a
/// half-applied batch and the two mounts cannot drift in how they derive one.
///
/// `ops` is the whole history; `inbox` is what the UI thread has not yet seen.
/// Separating them is what keeps the UI's copy authoritative for rendering while
/// leaving this side able to answer a read with no round trip to the UI thread.
#[derive(Default)]
struct Shared {
    ops: Vec<Op>,
    inbox: Vec<Op>,
    /// Wakes the UI's event loop when a write lands.
    ///
    /// **Without this an agent's edit waited for a keystroke.** The app
    /// sleeps when idle, the frame poll is where the inbox drains, and a
    /// drain nobody wakes is a drain that never runs: a `set_token` over MCP
    /// changed the document and the window kept showing the old colour until
    /// somebody touched the keyboard.
    waker: Option<rune::Waker>,
}

/// What one request needs loaded, from its own text.
///
/// A malformed body plans nothing, and `handle_text` below answers it with
/// the parse error it deserves — parsing twice is cheaper than threading a
/// half-parsed request through two layers.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn requested(request: &str) -> mcp::workspace::Load {
    let Ok(body) = serde_json::from_str::<serde_json::Value>(request) else {
        return mcp::workspace::Load::default();
    };
    if body.get("method").and_then(serde_json::Value::as_str) != Some("tools/call") {
        return mcp::workspace::Load::default();
    }
    let params = body.get("params");
    let Some(name) = params
        .and_then(|p| p.get("name"))
        .and_then(serde_json::Value::as_str)
    else {
        return mcp::workspace::Load::default();
    };
    let args = params
        .and_then(|p| p.get("arguments"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    mcp::workspace::plan(name, &args)
}

/// A handle to the local document, cloneable across transports and threads.
#[derive(Clone, Default)]
pub(crate) struct LocalDoc {
    shared: Arc<Mutex<Shared>>,
    /// The workspace half of the surface (D-094).
    ///
    /// On the same handle because an agent sees **one** server: a transport
    /// that had to be given two would be a transport that could be given one,
    /// and the file tools would quietly be missing over stdio but present
    /// over HTTP.
    workspace: crate::mcp_workspace::LocalWorkspace,
}

impl core::fmt::Debug for LocalDoc {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let shared = self.lock();
        f.debug_struct("LocalDoc")
            .field("ops", &shared.ops.len())
            .field("inbox", &shared.inbox.len())
            .finish_non_exhaustive()
    }
}

impl LocalDoc {
    /// Seed the log with the document the app opened with.
    ///
    /// The ops rather than the `Document`: a tool's write has to compose with
    /// what is already there, and a log is the only form both mounts agree on.
    /// Give the mount the handle that wakes the UI when a write lands.
    pub(crate) fn set_waker(&self, waker: rune::Waker) {
        self.lock().waker = Some(waker);
    }

    pub(crate) fn seed(&self, ops: &[Op]) {
        let mut shared = self.lock();
        shared.ops.extend_from_slice(ops);
        // Deliberately not pushed to `inbox` — the UI already has these. An
        // editor that received its own seed back would apply every op twice.
    }

    /// Point the mount at a different document, keeping the mount itself.
    ///
    /// Opening a file from the server replaces what the editor holds, and the
    /// agent must follow — but the transports are already serving *this*
    /// handle on their own threads, so the handle cannot be replaced. The log
    /// behind it can.
    ///
    /// The inbox is cleared with it: anything staged for a document that is no
    /// longer open belongs to that document, and delivering it into the new
    /// one would be an agent's edit landing in the wrong file.
    pub(crate) fn reset(&self, ops: &[Op]) {
        let mut shared = self.lock();
        shared.ops.clear();
        shared.inbox.clear();
        shared.ops.extend_from_slice(ops);
    }

    /// Ops the UI has not applied yet, taken once.
    ///
    /// Called from the UI thread, which hands them to `Editor::receive`. Taking
    /// rather than peeking means an op is delivered once; the log keeps the
    /// history, so nothing is lost by draining.
    pub(crate) fn drain(&self) -> Vec<Op> {
        core::mem::take(&mut self.lock().inbox)
    }

    /// Ops a GUI edit produced, so the agent's view includes it.
    ///
    /// Without this the two sides of the same document diverge the moment
    /// somebody touches the keyboard: an agent would read a document frozen at
    /// whatever it was when the app opened.
    pub(crate) fn record(&self, ops: &[Op]) {
        self.lock().ops.extend_from_slice(ops);
    }

    /// Run one JSON-RPC request. `None` for a notification, which takes no reply.
    ///
    /// The whole transaction is under one lock: replay, dispatch, stage. A
    /// second request interleaving between replay and stage would build its
    /// document from a log that is about to change underneath it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn handle(&self, request: &str) -> Option<String> {
        // Taken before the document lock, and never while holding it: the UI
        // thread publishes into the workspace and drains the document, so
        // taking the two in different orders on different threads is the
        // deadlock this ordering rules out.
        // **The transport decides what to load, from the call alone.** Same
        // function the Worker runs (`mcp::workspace::plan`), so neither side
        // keeps its own idea of which rows a tool needs.
        let want = requested(request);
        let view = self.workspace.view(&want);
        let mut shared = self.lock();

        let mut server = Server::with_workspace(LogHost::replay(&shared.ops, AGENT_ACTOR), view);
        let reply = server.handle_text(request);

        let staged = server.host_mut().take_pending();
        if !staged.is_empty() {
            shared.ops.extend_from_slice(&staged);
            shared.inbox.extend_from_slice(&staged);
            if let Some(waker) = &shared.waker {
                waker();
            }
        }
        drop(shared);
        let (_, view) = server.into_parts();
        self.workspace.commit(view);
        reply
    }

    /// Publish what the dashboard is showing, so the agent reads it.
    ///
    /// Called from the UI thread after every refold. See
    /// `mcp_workspace::LocalWorkspace::publish`.
    pub(crate) fn publish(
        &self,
        memberships: &[crate::auth::Membership],
        plan: Option<&str>,
        current: Option<&str>,
        workspace: &crate::api::Workspace,
        archive: &[crate::api::FileRow],
    ) {
        self.workspace
            .publish(memberships, plan, current, workspace, archive);
    }

    /// Hand the workspace transport the caller its comment reads use.
    pub(crate) fn set_api(&self, api: Option<crate::api::Api>) {
        self.workspace.set_api(api);
    }

    /// Workspace commands the agent staged, taken once by the UI thread.
    pub(crate) fn commands(&self) -> Vec<mcp::workspace::Command> {
        self.workspace.drain()
    }

    /// How many ops the log holds. For tests and diagnostics.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().ops.len()
    }

    /// A poisoned lock is a panic in another thread, and the document is still
    /// consistent — every mutation here is a single `extend`. Recovering beats
    /// taking the whole editor down because a transport thread died.
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Serve newline-delimited JSON-RPC on stdin and stdout, until stdin closes.
///
/// Blocking, and meant to own the thread it is given: a harness that launched us
/// as a subprocess has nothing else to say to this process.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn serve_stdio(doc: &LocalDoc) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in BufReader::new(stdin.lock()).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = doc.handle(&line) {
            // A failed write means the harness is gone; there is nobody left to
            // report it to.
            if writeln!(out, "{reply}").is_err() || out.flush().is_err() {
                break;
            }
        }
    }
}

/// Bind the localhost HTTP transport.
///
/// **Loopback only, and that is the security model.** Binding `127.0.0.1`
/// rather than `0.0.0.0` is what keeps this off the network: another machine
/// cannot open the socket at all, so there is nothing for a token to protect.
///
/// # Errors
/// Whatever binding the port does when it is already taken — usually a second
/// copy of the editor, which is worth saying rather than panicking over.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)))
}

/// Serve HTTP on an already-bound listener, one connection at a time.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn serve_http(listener: &TcpListener, doc: &LocalDoc) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let _ = serve_connection(stream, doc);
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Incoming {
    method: String,
    path: String,
    origin: Option<String>,
    length: usize,
}

#[cfg(not(target_arch = "wasm32"))]
fn read_head(reader: &mut BufReader<&TcpStream>) -> std::io::Result<Option<Incoming>> {
    let mut start = String::new();
    if reader.read_line(&mut start)? == 0 {
        return Ok(None);
    }
    let mut parts = start.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let mut incoming = Incoming {
        method: method.to_owned(),
        path: path.to_owned(),
        origin: None,
        length: 0,
    };

    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => incoming.length = value.parse().unwrap_or(0),
            "origin" => incoming.origin = Some(value.to_owned()),
            _ => {}
        }
    }
    Ok(Some(incoming))
}

/// Whether a request carrying this `Origin` may be served.
///
/// **This is the one real attack on a localhost HTTP server.** The socket is
/// unreachable from another machine, but a *web page* the user visits is not
/// another machine: script on `evil.example` can POST to `127.0.0.1:7341`, and
/// with DNS rebinding it can do so as a same-origin request. The browser is the
/// confused deputy, and loopback binding does nothing about it.
///
/// So: a request with no `Origin` is a program (a harness, curl) and is served;
/// a request whose `Origin` is a browser page is refused unless that origin is
/// itself loopback. No cross-origin page can mint an `Origin` header, which is
/// what makes the check sound rather than advisory.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    let Some(host) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let host = host.split('/').next().unwrap_or(host);
    let host = host.rsplit_once(':').map_or(host, |(h, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) {
            h
        } else {
            host
        }
    });
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
}

#[cfg(not(target_arch = "wasm32"))]
fn respond(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\n\
         content-type: application/json\r\n\
         content-length: {}\r\n\
         connection: close\r\n\
         \r\n{body}",
        body.len()
    )?;
    stream.flush()
}

#[cfg(not(target_arch = "wasm32"))]
fn serve_connection(mut stream: TcpStream, doc: &LocalDoc) -> std::io::Result<()> {
    let head = {
        let mut reader = BufReader::new(&stream);
        let Some(head) = read_head(&mut reader)? else {
            return Ok(());
        };
        let mut body = vec![0_u8; head.length];
        if head.length > 0 {
            reader.read_exact(&mut body)?;
        }
        (head, String::from_utf8_lossy(&body).into_owned())
    };
    let (head, body) = head;

    if !origin_allowed(head.origin.as_deref()) {
        return respond(
            &mut stream,
            "403 Forbidden",
            r#"{"error":"a browser page may not call the local MCP endpoint"}"#,
        );
    }
    if head.method == "GET" && head.path == "/health" {
        // So a harness can tell "Fresh is running" from "nothing is listening"
        // without opening a session.
        return respond(&mut stream, "200 OK", r#"{"ok":true,"transport":"local"}"#);
    }
    if head.method != "POST" {
        return respond(
            &mut stream,
            "405 Method Not Allowed",
            r#"{"error":"POST a JSON-RPC request"}"#,
        );
    }

    match doc.handle(&body) {
        Some(reply) => respond(&mut stream, "200 OK", &reply),
        // A notification. 202 with no body, because answering a notification is
        // a protocol error some clients close the connection over.
        None => write!(
            stream,
            "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )
        .and_then(|()| stream.flush()),
    }
}

/// Start both transports on background threads, serving an existing document.
///
/// Takes the handle rather than making one, so that constructing the editor's
/// state and opening a socket stay separate things — see `State::serving`.
///
/// stdio only when stdin is not a terminal: a harness that launched us has
/// piped it, and a person who double-clicked the app has not. Reading a
/// terminal's stdin would swallow the keystrokes the editor is for.
///
/// HTTP failing to bind is **not** fatal — a second editor already holds the
/// port, and the right outcome is one working editor without MCP rather than no
/// editor at all.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn serve(doc: &LocalDoc) -> bool {
    let http = match bind(PORT) {
        Ok(listener) => {
            let doc = doc.clone();
            std::thread::spawn(move || serve_http(&listener, &doc));
            true
        }
        Err(e) => {
            eprintln!("local MCP: port {PORT} is unavailable ({e}); HTTP transport is off");
            false
        }
    };

    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let doc = doc.clone();
        std::thread::spawn(move || serve_stdio(&doc));
    }
    http
}

/// On wasm32, browsers cannot bind a localhost listener; agents connect to
/// remote MCP at `api.freshdesign.ai/mcp`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn serve(_doc: &LocalDoc) -> bool {
    false
}

/// Where an agent harness points: localhost on desktop, remote MCP on web.
pub(crate) fn local_url() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        format!("http://127.0.0.1:{PORT}")
    }
    #[cfg(target_arch = "wasm32")]
    {
        format!("{}/mcp", crate::api::base_url())
    }
}

#[cfg(test)]
mod tests {
    use super::{AGENT_ACTOR, LocalDoc, bind, origin_allowed, serve_http};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;

    /// A minimal frame's properties, for a fixture edit.
    fn alloc_props() -> Vec<(String, String)> {
        vec![(client::tree::TAG.to_owned(), "div".to_owned())]
    }

    /// `tools/list` over the in-process handler.
    fn list(doc: &LocalDoc) -> String {
        doc.handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .expect("a request must be answered")
    }

    #[test]
    fn answers_initialize_and_lists_the_same_tools_as_remote() {
        let doc = LocalDoc::default();
        let reply = doc
            .handle(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .expect("initialize must be answered");
        assert!(reply.contains("\"result\""), "{reply}");

        // The surface is the surface (D-020). Not a curated list — every tool
        // the crate registers, which is what makes this fail if local ever
        // grows one of its own.
        let listed = list(&doc);
        for name in mcp::server::tool_names() {
            assert!(listed.contains(name), "local must list {name}: {listed}");
        }
    }

    #[test]
    fn a_notification_is_not_answered() {
        // No `id`. Replying would be the protocol error, not the silence.
        let doc = LocalDoc::default();
        assert!(
            doc.handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        let doc = LocalDoc::default();
        for junk in [
            "",
            "{",
            "null",
            "[]",
            r#"{"jsonrpc":"2.0"}"#,
            "not json at all",
        ] {
            // Whatever it answers, it must answer rather than unwind: a harness
            // sending garbage must not take the editor down with it.
            let _ = doc.handle(junk);
        }
    }

    #[test]
    fn a_write_reaches_the_ui_exactly_once() {
        let doc = LocalDoc::default();
        doc.handle(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
        let before = doc.len();

        // The arguments are the tool's real schema: `parent` an integer node
        // id, `dryRun` camelCase, and no extra keys — `additionalProperties` is
        // false, so a near-miss is refused. An earlier version of this test sent
        // `{"parent":"root","dry_run":false}` and passed on its own escape
        // hatch, proving nothing about writes at all.
        let created = doc
            .handle(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_frame","arguments":{"parent":0,"properties":{"data-name":"Agent frame"},"dryRun":false}}}"#,
            )
            .expect("a call must be answered");
        assert!(
            !created.contains("\"error\""),
            "the call must succeed: {created}"
        );
        assert!(doc.len() > before, "a write must reach the log: {created}");

        let drained = doc.drain();
        assert!(!drained.is_empty(), "a write must reach the UI: {created}");
        // Every op carries the agent's actor, never the GUI's: an agent that
        // could write as actor 1 could forge the designer's own edits.
        for op in &drained {
            assert_eq!(op.stamp().actor, AGENT_ACTOR);
        }
        // Drained once. A second drain returning them again would apply the
        // agent's edit to the editor twice.
        assert!(doc.drain().is_empty(), "ops must be delivered once");
    }

    #[test]
    fn the_seed_is_never_delivered_back_to_the_ui() {
        // The UI already has its own seed. Receiving it back would double every
        // op in the document it just built.
        let doc = LocalDoc::default();
        let mut editor = client::Editor::new(1);
        let applied = editor
            .run(client::Command::Insert {
                parent: client::ROOT,
                place: client::Place::Last,
                props: alloc_props(),
            })
            .expect("the fixture command must succeed");
        assert!(!applied.ops.is_empty());

        doc.seed(&applied.ops);
        assert!(doc.drain().is_empty());
        // But it is in the log, so a tool composes with it rather than
        // overwriting a document it cannot see.
        assert_eq!(doc.len(), applied.ops.len());
    }

    #[test]
    fn a_gui_edit_is_visible_to_the_agent() {
        let doc = LocalDoc::default();
        let mut editor = client::Editor::new(1);
        let applied = editor
            .run(client::Command::Insert {
                parent: client::ROOT,
                place: client::Place::Last,
                props: alloc_props(),
            })
            .expect("the fixture command must succeed");

        doc.record(&applied.ops);
        // Recorded, not queued: the UI is where it came from.
        assert!(doc.drain().is_empty());
        assert_eq!(doc.len(), applied.ops.len());
    }

    #[test]
    fn an_agents_edit_reaches_the_running_editor() {
        // The wiring, not the plumbing: every test above exercises `LocalDoc`
        // in isolation, and all of them would pass with the mount unmounted.
        // This one goes through the editor the shell actually renders.
        let mut state = crate::State::default();
        let before = state.doc.editor.document().nodes().len();

        let reply = state
            .agent
            .handle(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_frame","arguments":{"parent":0,"properties":{"data-name":"From an agent"},"dryRun":false}}}"#,
            )
            .expect("a call must be answered");
        assert!(!reply.contains("\"error\""), "{reply}");

        // Not visible yet: the transports run on another thread and the editor
        // is only touched from this one.
        assert_eq!(state.doc.editor.document().nodes().len(), before);

        let ops = state.agent.drain();
        state.doc.incorporate(&ops);
        assert!(
            state.doc.editor.document().nodes().len() > before,
            "the agent's frame must exist in the editor's document"
        );
    }

    #[test]
    fn the_agent_reads_the_document_the_designer_opened() {
        // A mount seeded from an empty log would let an agent's first write
        // land in a document with no artboard in it.
        let state = crate::State::default();
        let doc = state
            .agent
            .handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_document","arguments":{}}}"#)
            .expect("a read must be answered");
        // Layer names from the seed, so this fails if the seed is absent rather
        // than merely if the call errored. Two of them, at different depths, so
        // a partially seeded log does not pass either.
        assert!(
            doc.contains("Checkout page"),
            "the root frame must be there: {doc}"
        );
        assert!(
            doc.contains("Order summary"),
            "a nested frame must be there: {doc}"
        );
    }

    #[test]
    fn a_dry_run_changes_nothing() {
        // The surface's mandatory preview (0009-mcp-surface.md). A dry run that
        // staged ops would be the single worst bug this file could have.
        let doc = LocalDoc::default();
        let reply = doc
            .handle(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_frame","arguments":{"parent":0,"dryRun":true}}}"#,
            )
            .expect("a dry run must be answered");
        assert!(!reply.contains("\"error\""), "{reply}");
        assert_eq!(doc.len(), 0, "a dry run must stage nothing: {reply}");
        assert!(doc.drain().is_empty(), "a dry run must queue nothing");
    }

    #[test]
    fn a_browser_page_cannot_call_the_local_endpoint() {
        // The real attack on a localhost server: the socket is unreachable from
        // another machine, but a page the user visits is not another machine.
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("http://evil.example:7341")));
        assert!(!origin_allowed(Some("null")));
        assert!(!origin_allowed(Some("file://")));

        // A program sends no Origin at all, and a loopback page is the editor.
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://localhost:5173")));
        assert!(origin_allowed(Some("http://127.0.0.1:7341")));

        // Not fooled by a host that merely starts with a loopback name.
        assert!(!origin_allowed(Some("http://localhost.evil.example")));
        assert!(!origin_allowed(Some("http://127.0.0.1.evil.example")));
    }

    /// The HTTP transport, over a real socket on a real ephemeral port.
    #[test]
    fn serves_json_rpc_over_a_real_loopback_socket() {
        let doc = LocalDoc::default();
        // Port 0: the OS picks a free one, so the test does not fight a running
        // editor for 7341.
        let listener = bind(0).expect("loopback must bind");
        let port = listener
            .local_addr()
            .expect("a bound socket has an address")
            .port();
        let served = doc.clone();
        std::thread::spawn(move || serve_http(&listener, &served));

        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        write!(
            stream,
            "POST / HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("write");

        let mut reader = BufReader::new(&stream);
        let mut status = String::new();
        reader.read_line(&mut status).expect("status line");
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");

        let mut rest = String::new();
        std::io::Read::read_to_string(&mut reader, &mut rest).expect("body");
        assert!(rest.contains("create_frame"), "{rest}");
    }

    #[test]
    fn refuses_a_browser_origin_over_the_real_socket() {
        // The unit test above proves the rule; this proves it is wired to the
        // socket. A rule nothing calls is not a defence.
        let doc = LocalDoc::default();
        let listener = bind(0).expect("loopback must bind");
        let port = listener
            .local_addr()
            .expect("a bound socket has an address")
            .port();
        std::thread::spawn(move || serve_http(&listener, &doc));

        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        write!(
            stream,
            "POST / HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\norigin: https://evil.example\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("write");

        let mut status = String::new();
        BufReader::new(&stream)
            .read_line(&mut status)
            .expect("status line");
        assert!(status.starts_with("HTTP/1.1 403"), "{status}");
    }

    #[test]
    fn the_health_endpoint_distinguishes_running_from_absent() {
        let doc = LocalDoc::default();
        let listener = bind(0).expect("loopback must bind");
        let port = listener
            .local_addr()
            .expect("a bound socket has an address")
            .port();
        std::thread::spawn(move || serve_http(&listener, &doc));

        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        write!(
            stream,
            "GET /health HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\n\r\n"
        )
        .expect("write");
        let mut status = String::new();
        BufReader::new(&stream)
            .read_line(&mut status)
            .expect("status line");
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    }
}
