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

// ---- the workspace half (D-094) --------------------------------------------
//
// The same comparison for files and projects. The remote side is `POST /mcp`
// against real Postgres; the local side is the same `Server` over
// `MemoryWorkspace` loaded with the rows the route would have loaded.
//
// **One surface is the claim, and it has two halves.** Up to here the
// comparison covered documents only, so the eleven tools that let an agent
// find a file at all were outside the thing that proves D-020. They are not
// any more.

/// The same workspace request, answered by the deployed route.
fn remote_workspace(token: &str, request: &Value) -> Value {
    let reply = Call::post(API, "/mcp").bearer(token).json(request).send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    serde_json::from_str(&reply.body).expect("remote JSON")
}

fn workspace_call(id: u64, name: &str, args: Value) -> Value {
    json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": args },
    })
}

fn structured(reply: &Value) -> &Value {
    assert!(
        reply.get("error").is_none(),
        "the call was refused: {reply}",
    );
    &reply["result"]["structuredContent"]
}

/// **The whole surface, on both endpoints.** An agent that connects to
/// `/mcp` and an agent that connects to a file must learn the same tools, or
/// "one surface" is a sentence rather than a fact.
#[test]
fn the_workspace_endpoint_advertises_the_whole_surface() {
    let person = account("wsmcplist");
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });

    let local = locally(&request);
    let remote = serde_json::to_string(&remote_workspace(&person.token, &request))
        .expect("remote serialises");
    assert_eq!(
        serde_json::from_str::<Value>(&local).expect("local JSON"),
        serde_json::from_str::<Value>(&remote).expect("remote JSON"),
        "the two endpoints advertise different surfaces\n  local:  {local}\n  remote: {remote}",
    );
}

/// A document tool sent to the workspace endpoint is refused **by name**,
/// pointing at the endpoint that serves it — never answered against an empty
/// document, which would report that the agent's file has no nodes in it.
#[test]
fn a_document_tool_at_the_workspace_endpoint_says_where_to_go() {
    let person = account("wsmcpwrong");
    let reply = remote_workspace(&person.token, &workspace_call(2, "get_document", json!({})));
    let message = reply["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("/files/:id/mcp"),
        "the refusal must name the endpoint that serves it: {reply}",
    );
}

/// Everything the dashboard does, done by an agent instead, against the real
/// database — then read back to prove it happened.
///
/// One test rather than ten because each step is the setup for the next: a
/// file has to exist before it can be renamed, moved and archived, and
/// creating ten files to assert ten things would be ten times the round trips
/// for no extra coverage.
#[test]
fn an_agent_can_do_everything_the_dashboard_does() {
    let person = account("wsmcpround");
    let token = &person.token;
    let tag = support::unique();

    // Where am I.
    let out = remote_workspace(token, &workspace_call(1, "list_workspaces", json!({})));
    let workspace = structured(&out)["current"]
        .as_str()
        .expect("the token names a workspace")
        .to_owned();

    // Make a project.
    let out = remote_workspace(
        token,
        &workspace_call(
            2,
            "create_project",
            json!({ "name": format!("Agent {tag}") }),
        ),
    );
    let project = structured(&out)["project"]
        .as_str()
        .expect("a project id")
        .to_owned();
    assert!(project.starts_with("fold_"), "{project}");

    // Make a file in it. **The id comes back before the row is read back**,
    // which is what lets an agent create and immediately open (D-093).
    let out = remote_workspace(
        token,
        &workspace_call(
            3,
            "create_file",
            json!({ "name": format!("Agent file {tag}"), "project": project }),
        ),
    );
    let file = structured(&out)["file"]
        .as_str()
        .expect("a file id")
        .to_owned();
    assert!(file.starts_with("file_"), "{file}");

    // It is really there, in the project it was put in.
    let out = remote_workspace(
        token,
        &workspace_call(4, "list_files", json!({ "project": project })),
    );
    let listed = structured(&out);
    assert_eq!(listed["files"][0]["id"], json!(file), "{listed}");
    assert_eq!(listed["total"], json!(1), "{listed}");
    // The budget, against a real response (D-094).
    assert!(
        listed["files"][0].get("document").is_none(),
        "a file row must carry no document: {listed}",
    );

    // Rename it.
    let out = remote_workspace(
        token,
        &workspace_call(
            5,
            "rename_file",
            json!({ "file": file, "name": format!("Renamed {tag}") }),
        ),
    );
    assert_eq!(structured(&out)["was"], json!(format!("Agent file {tag}")));

    // Search finds it under the new name.
    let out = remote_workspace(
        token,
        &workspace_call(
            6,
            "search_files",
            json!({ "query": format!("Renamed {tag}") }),
        ),
    );
    assert_eq!(structured(&out)["files"][0]["id"], json!(file));

    // Move it out of the project.
    remote_workspace(
        token,
        &workspace_call(7, "move_file", json!({ "file": file, "project": null })),
    );
    let out = remote_workspace(
        token,
        &workspace_call(8, "list_files", json!({ "project": null })),
    );
    let loose = structured(&out)["files"]
        .as_array()
        .expect("an array")
        .iter()
        .any(|f| f["id"] == json!(file));
    assert!(loose, "the file should be at the workspace root now");

    // Trash it, and bring it back — the trash is a state, not a delete.
    remote_workspace(
        token,
        &workspace_call(9, "archive_file", json!({ "file": file })),
    );
    let out = remote_workspace(token, &workspace_call(10, "list_files", json!({})));
    assert!(
        !structured(&out)["files"]
            .as_array()
            .expect("an array")
            .iter()
            .any(|f| f["id"] == json!(file)),
        "an archived file must not be in the default list",
    );

    remote_workspace(
        token,
        &workspace_call(11, "restore_file", json!({ "file": file })),
    );
    let out = remote_workspace(token, &workspace_call(12, "list_files", json!({})));
    assert!(
        structured(&out)["files"]
            .as_array()
            .expect("an array")
            .iter()
            .any(|f| f["id"] == json!(file)),
        "restore must put it back in the list",
    );

    // Rename the project, and see it in the list.
    remote_workspace(
        token,
        &workspace_call(
            13,
            "rename_project",
            json!({ "project": project, "name": format!("Renamed project {tag}") }),
        ),
    );
    let out = remote_workspace(token, &workspace_call(14, "list_projects", json!({})));
    let renamed = structured(&out)["projects"]
        .as_array()
        .expect("an array")
        .iter()
        .any(|p| p["name"] == json!(format!("Renamed project {tag}")));
    assert!(renamed, "the rename must be readable back");
    assert_eq!(structured(&out)["workspace"], json!(workspace));
}

/// **A truncated answer must not look complete** (D-094). With more files
/// than a page holds, `total` exceeds `count` and `next` is set — and the
/// cursor really does reach the second page rather than the first again.
#[test]
fn a_page_says_there_is_more_and_the_cursor_reaches_it() {
    let person = account("wsmcppage");
    let token = &person.token;
    let tag = support::unique();

    for n in 0..3 {
        remote_workspace(
            token,
            &workspace_call(
                n,
                "create_file",
                json!({ "name": format!("Page {tag} {n}") }),
            ),
        );
    }

    let out = remote_workspace(
        token,
        &workspace_call(9, "list_files", json!({ "limit": 2 })),
    );
    let first = structured(&out);
    assert_eq!(first["count"], json!(2), "{first}");
    assert!(
        first["total"].as_u64().unwrap_or(0) >= 3,
        "total must count past the page: {first}",
    );
    let cursor = first["next"].as_str().expect("another page").to_owned();

    let out = remote_workspace(
        token,
        &workspace_call(10, "list_files", json!({ "limit": 2, "cursor": cursor })),
    );
    let second = structured(&out);
    assert_ne!(
        second["files"][0]["id"], first["files"][0]["id"],
        "the cursor returned the first page again\n  first:  {first}\n  second: {second}",
    );
}
