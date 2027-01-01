//! The comment tools, tested the way D-020 requires: these run here against
//! [`MemoryWorkspace`], and the live suite points the same calls at the real
//! Worker. D-49's one invariant is asserted where it lives: attribution is
//! the transport's fact, so no argument an agent passes can unmark a comment
//! as the agent's.

use mcp::workspace::{Command, CommentRow, FileRow};
use mcp::{MemoryHost, MemoryWorkspace, Request, Server};
use serde_json::{Value, json};

const WS: &str = "work_01";
const FILE: &str = "file_01";

fn comments() -> Vec<CommentRow> {
    vec![
        CommentRow {
            id: "cmnt_01".to_owned(),
            parent_id: None,
            author: "Mira".to_owned(),
            node_id: Some("9".to_owned()),
            body: "Tighten this".to_owned(),
            via_agent: false,
            resolved: false,
            created_at: 100,
        },
        CommentRow {
            id: "cmnt_02".to_owned(),
            parent_id: Some("cmnt_01".to_owned()),
            author: "Puru".to_owned(),
            node_id: None,
            body: "Agreed".to_owned(),
            via_agent: false,
            resolved: false,
            created_at: 200,
        },
        CommentRow {
            id: "cmnt_03".to_owned(),
            parent_id: None,
            author: "Theo".to_owned(),
            node_id: None,
            body: "Done long ago".to_owned(),
            via_agent: false,
            resolved: true,
            created_at: 300,
        },
    ]
}

fn server() -> Server<MemoryHost, MemoryWorkspace> {
    let files = vec![FileRow {
        id: FILE.to_owned(),
        name: "Checkout flow".to_owned(),
        project: None,
        updated_at: 1_700_000_200,
        archived: false,
    }];
    Server::with_workspace(
        MemoryHost::new(1),
        MemoryWorkspace::with(WS, Vec::new(), files).with_comments(comments()),
    )
}

fn request(method: &str, params: Value) -> Request {
    Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(1)),
        method: method.to_owned(),
        params: Some(params),
    }
}

fn call(server: &mut Server<MemoryHost, MemoryWorkspace>, name: &str, args: Value) -> Value {
    let response = server
        .handle(&request(
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    assert!(
        response.error.is_none(),
        "{name} failed: {:?}",
        response.error,
    );
    response.result.expect("a result")["structuredContent"].clone()
}

fn refusal(server: &mut Server<MemoryHost, MemoryWorkspace>, name: &str, args: Value) -> String {
    let response = server
        .handle(&request(
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    let error = response.error.expect("should have been refused");
    error
        .data
        .as_ref()
        .expect("a structured reason travels in `data`")["reason"]
        .as_str()
        .expect("a structured reason")
        .to_owned()
}

/// The read: flat rows, threading by `parentId`, and the counts beside the
/// rows so a truncated-looking answer cannot pass as whole.
#[test]
fn list_comments_returns_flat_rows_with_counts() {
    let mut server = server();
    let got = call(&mut server, "list_comments", json!({ "file": FILE }));
    assert_eq!(got["count"], 3);
    assert_eq!(got["openThreads"], 1, "one open root: the reply is not one");
    let rows = got["comments"].as_array().expect("rows");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["parentId"], "cmnt_01");
    assert_eq!(rows[0]["nodeId"], "9");
    assert_eq!(rows[2]["resolved"], true);
}

/// A new thread stages the write with a minted id the reply already named,
/// pinned to the node the agent chose.
#[test]
fn add_comment_stages_the_thread_it_reports() {
    let mut server = server();
    let got = call(
        &mut server,
        "add_comment",
        json!({ "file": FILE, "body": "Louder", "node": "12" }),
    );
    let id = got["comment"].as_str().expect("an id").to_owned();
    let Some(Command::AddComment {
        id: staged,
        file,
        body,
        node,
        parent,
    }) = server.workspace().staged.first()
    else {
        panic!("nothing staged");
    };
    assert_eq!(staged, &id, "the reply and the write share the id (D-093)");
    assert_eq!(file, FILE);
    assert_eq!(body, "Louder");
    assert_eq!(node.as_deref(), Some("12"));
    assert!(parent.is_none());
}

/// A reply lands on the thread's root even when it names another reply,
/// and never carries a pin of its own.
#[test]
fn a_reply_finds_the_root_and_drops_the_node() {
    let mut server = server();
    call(
        &mut server,
        "add_comment",
        json!({ "file": FILE, "body": "Me too", "replyTo": "cmnt_02", "node": "99" }),
    );
    let Some(Command::AddComment { node, parent, .. }) = server.workspace().staged.first() else {
        panic!("nothing staged");
    };
    assert_eq!(
        parent.as_deref(),
        Some("cmnt_01"),
        "a reply to a reply answers the root",
    );
    assert!(node.is_none(), "a reply inherits its pin");
}

/// **No argument can change attribution.** The schema has no such
/// parameter, and the staged command carries none: `viaAgent` is stamped by
/// the transports, which are the agent path by definition (D-49).
#[test]
fn attribution_is_not_an_argument() {
    for tool in mcp::tools::all() {
        if tool.name == "add_comment" {
            let schema = tool.input_schema.to_string();
            assert!(
                !schema.contains("viaAgent") && !schema.contains("via_agent"),
                "attribution must not be arguable",
            );
        }
    }
    let mut server = server();
    call(
        &mut server,
        "add_comment",
        json!({ "file": FILE, "body": "Honest", "viaAgent": false }),
    );
    // The unknown argument is ignored by the schema-less dispatch; what
    // matters is that the command has no attribution field at all to carry
    // it, which the enum's shape already guarantees. Compile-time fact,
    // asserted here as documentation.
    assert!(matches!(
        server.workspace().staged.first(),
        Some(Command::AddComment { .. })
    ));
}

/// Resolving a reply resolves its thread; a stranger's id is a structured
/// refusal an agent can branch on.
#[test]
fn resolve_lands_on_the_root_and_refuses_strangers() {
    let mut server = server();
    call(
        &mut server,
        "resolve_comment",
        json!({ "file": FILE, "comment": "cmnt_02" }),
    );
    assert!(matches!(
        server.workspace().staged.first(),
        Some(Command::ResolveComment { id, .. }) if id == "cmnt_01"
    ));

    assert_eq!(
        refusal(
            &mut server,
            "resolve_comment",
            json!({ "file": FILE, "comment": "cmnt_99" }),
        ),
        "badParameter",
    );
    assert_eq!(
        refusal(&mut server, "list_comments", json!({ "file": "file_99" })),
        "noSuchFile",
    );
    assert_eq!(
        refusal(&mut server, "add_comment", json!({ "file": FILE })),
        "missingParameter",
        "a comment without a body names what is missing",
    );
}
