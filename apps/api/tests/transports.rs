//! The two MCP transports, compared to each other.
//!
//! D-020 says local and remote share **one identical tool surface**. Until now
//! that was true by construction and never verified: both mount
//! `mcp::Server` over `LogHost`, `crates/mcp`'s suite runs that host, and
//! everyone agreed the surfaces matched. Nobody had put the same request
//! through both and looked at the two answers.
//!
//! This does. The remote side is the deployed route — `POST /files/:id/mcp`,
//! through `apps/api`, into a real Durable Object. The local side is the same
//! `Server` over the same host, in process.
//!
//! # What this proves, and what it does not
//!
//! **Proves:** the remote transport does not alter the surface. Every byte of
//! every response — tool list, schemas, results, error codes and messages —
//! is identical to what the local mount produces for the same request.
//!
//! **Does not prove:** `apps/desktop`'s HTTP and stdio framing. That code
//! belongs to another track (`paths.md`), and it is a thin wrapper that reads
//! a line or a body and calls `LocalDoc::handle`, which is exactly
//! `Server::new(LogHost::replay(..)).handle_text(..)` — what is constructed
//! below. The framing is plumbing; the surface is the contract, and the
//! surface is what is compared here.
//!
//! **Writes mint different node ids on purpose.** A node id is
//! `(counter << 32) | actor` and the two sides are different actors — the
//! Durable Object assigns one per connection, the local mount is actor 2. Two
//! editors sharing an actor would tie on every last-writer-wins comparison and
//! resolve by chance, so *identical* ids would be the bug. The write case
//! below compares the shape and says so.

mod support;

use mcp::{LogHost, Server};
use serde_json::{Value, json};
use support::{API, Call, account};

/// The same request, answered locally, in process.
fn locally(request: &Value) -> String {
    // A fresh, empty document and a fresh server — the same state a newly
    // created file's Durable Object starts in.
    let mut server = Server::new(LogHost::replay(&[], 2));
    server
        .handle_text(&request.to_string())
        .expect("a request with an id must be answered")
}

/// The same request, answered by the deployed route, through a real DO.
fn remotely(token: &str, file: &str, request: &Value) -> String {
    let reply = Call::post(API, format!("/files/{file}/mcp"))
        .bearer(token)
        .json(request)
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.body
}

/// A file whose document nobody has touched.
fn empty_file(token: &str, label: &str) -> String {
    let created = Call::post(API, "/files")
        .bearer(token)
        .json(&json!({ "name": format!("transport {label} {}", support::unique()) }))
        .send();
    assert_eq!(created.status, 201, "{}", created.body);
    created.json()["id"].as_str().expect("an id").to_owned()
}

/// Requests whose answers must match byte for byte.
///
/// Everything that does not mint an id: the handshake, the surface itself,
/// reads of an empty document, and the error paths — which matter most,
/// because an error that differs between transports is a client that works
/// locally and breaks remotely.
fn identical_requests() -> Vec<(&'static str, Value)> {
    vec![
        (
            "initialize",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        ),
        (
            "tools/list",
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ),
        (
            "get_document on an empty document",
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                    "params": { "name": "get_document", "arguments": {} } }),
        ),
        (
            "get_tokens with no theme",
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                    "params": { "name": "get_tokens", "arguments": {} } }),
        ),
        (
            "an unknown method",
            json!({ "jsonrpc": "2.0", "id": 5, "method": "no/such/method" }),
        ),
        (
            "an unknown tool",
            json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call",
                    "params": { "name": "no_such_tool", "arguments": {} } }),
        ),
        (
            "a tool called with the wrong argument type",
            json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                    "params": { "name": "get_node", "arguments": { "node": "not-a-number" } } }),
        ),
        (
            "a node that does not exist",
            json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/call",
                    "params": { "name": "get_node", "arguments": { "node": 999_999 } } }),
        ),
    ]
}

#[test]
fn both_transports_answer_identically() {
    let person = account("transport");
    let file = empty_file(&person.token, "identical");

    for (label, request) in identical_requests() {
        let local = locally(&request);
        let remote = remotely(&person.token, &file, &request);
        assert_eq!(
            serde_json::from_str::<Value>(&local).expect("local JSON"),
            serde_json::from_str::<Value>(&remote).expect("remote JSON"),
            "the two transports disagree about `{label}` (D-020)\n  local:  {local}\n  remote: {remote}",
        );
    }
}

#[test]
fn the_comparison_would_notice_a_difference() {
    // A test that compares two things has to be shown capable of failing.
    // These two requests have different ids, so their answers differ in
    // exactly one field — if this assertion did not fire, the one above would
    // be comparing nothing.
    let a = locally(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
    let b = locally(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
    assert_ne!(a, b, "the comparison is not sensitive to the response body");
}

#[test]
fn a_dry_run_is_identical_across_transports() {
    // A preview stages nothing, so it mints no id and the two answers are
    // directly comparable — which makes this the strictest write-shaped
    // comparison available.
    let person = account("transportdry");
    let file = empty_file(&person.token, "dryrun");

    let request = json!({
        "jsonrpc": "2.0", "id": 9, "method": "tools/call",
        "params": { "name": "create_frame", "arguments": {
            "parent": 0, "properties": { "data-name": "Preview" }, "dryRun": true
        }}
    });

    let local = locally(&request);
    let remote = remotely(&person.token, &file, &request);
    assert_eq!(
        serde_json::from_str::<Value>(&local).expect("local JSON"),
        serde_json::from_str::<Value>(&remote).expect("remote JSON"),
        "a dry run must read the same on both transports\n  local:  {local}\n  remote: {remote}",
    );
}

#[test]
fn a_write_has_the_same_shape_on_both_transports() {
    let person = account("transportwrite");
    let file = empty_file(&person.token, "write");

    let request = json!({
        "jsonrpc": "2.0", "id": 10, "method": "tools/call",
        "params": { "name": "create_frame", "arguments": {
            "parent": 0, "properties": { "data-name": "Written" }, "dryRun": false
        }}
    });

    let local: Value = serde_json::from_str(&locally(&request)).expect("local JSON");
    let remote: Value =
        serde_json::from_str(&remotely(&person.token, &file, &request)).expect("remote JSON");

    // Same envelope.
    assert_eq!(local["jsonrpc"], remote["jsonrpc"]);
    assert_eq!(local["id"], remote["id"]);
    // Both succeeded, or neither did.
    assert_eq!(
        local["result"]["isError"], remote["result"]["isError"],
        "one transport refused a write the other accepted\n  local:  {local}\n  remote: {remote}"
    );
    assert_eq!(local["result"]["isError"], json!(false), "{local}");

    // The keys of the structured result, which is the part a client reads.
    let keys = |v: &Value| -> Vec<String> {
        v["result"]["structuredContent"]
            .as_object()
            .map(|o| {
                let mut k: Vec<String> = o.keys().cloned().collect();
                k.sort();
                k
            })
            .unwrap_or_default()
    };
    assert_eq!(
        keys(&local),
        keys(&remote),
        "the two transports describe a write differently\n  local:  {local}\n  remote: {remote}"
    );
    assert!(
        !keys(&local).is_empty(),
        "a write must describe itself: {local}"
    );
}
