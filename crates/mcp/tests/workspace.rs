//! The workspace half of the surface, tested the way D-020 requires.
//!
//! These are the tests `apps/desktop` and `apps/api` both have to pass. They
//! run here against [`MemoryWorkspace`] and are pointed at each real host by
//! that app's own suite — the crate cannot start a desktop app or a Worker,
//! and a surface tested only in memory would prove the tools work and
//! nothing about the two things that serve them.
//!
//! What is asserted, and why these and not others:
//!
//! - **What a read costs.** D-094 makes the token budget a requirement, so
//!   the shape of a result is a test, not a style note.
//! - **What a write stages.** A tool's output is a [`Command`], and the
//!   transport carries it out; asserting the command is asserting the tool.
//! - **Where a wrong argument lands.** Every refusal is structured, because
//!   an agent branches on the reason rather than reading the sentence.

use mcp::tool::Scope;
use mcp::workspace::{Command, FileRow, Kind, ProjectRow, Workspace};
use mcp::{MemoryHost, MemoryWorkspace, Request, Server};
use serde_json::{Value, json};

const WS: &str = "work_01";

fn files() -> Vec<FileRow> {
    vec![
        FileRow {
            id: "file_01".to_owned(),
            name: "Checkout flow".to_owned(),
            project: Some("fold_01".to_owned()),
            updated_at: 1_700_000_200,
            archived: false,
        },
        FileRow {
            id: "file_02".to_owned(),
            name: "Pricing page".to_owned(),
            project: None,
            updated_at: 1_700_000_100,
            archived: false,
        },
        FileRow {
            id: "file_03".to_owned(),
            name: "Old draft".to_owned(),
            project: None,
            updated_at: 1_700_000_000,
            archived: true,
        },
    ]
}

fn projects() -> Vec<ProjectRow> {
    vec![ProjectRow {
        id: "fold_01".to_owned(),
        name: "Checkout".to_owned(),
    }]
}

fn server() -> Server<MemoryHost, MemoryWorkspace> {
    Server::with_workspace(
        MemoryHost::new(1),
        MemoryWorkspace::with(WS, projects(), files()),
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

/// The structured payload of a successful call.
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

/// The `reason` of a refused call, which is what an agent branches on.
fn refusal(server: &mut Server<MemoryHost, MemoryWorkspace>, name: &str, args: Value) -> String {
    let response = server
        .handle(&request(
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    let error = response.error.expect("{name} should have been refused");
    error
        .data
        .as_ref()
        .expect("a structured reason travels in `data`")["reason"]
        .as_str()
        .expect("a structured reason")
        .to_owned()
}

// ---- the surface -----------------------------------------------------------

/// **One list.** An agent sees the document and workspace halves as a single
/// surface, which is the whole claim of D-094 — a seam it can feel is a seam
/// that will diverge.
#[test]
fn both_halves_appear_in_one_tool_list() {
    let mut server = server();
    let result = server
        .handle(&request("tools/list", json!({})))
        .expect("answered")
        .result
        .expect("a result");
    let names: Vec<String> = result["tools"]
        .as_array()
        .expect("an array")
        .iter()
        .map(|t| t["name"].as_str().expect("a name").to_owned())
        .collect();

    assert!(names.contains(&"get_document".to_owned()), "{names:?}");
    assert!(names.contains(&"list_files".to_owned()), "{names:?}");
    assert!(names.contains(&"create_file".to_owned()), "{names:?}");
}

/// A document-only host still advertises the whole surface, and refuses a
/// workspace write with a sentence that says where to go. An empty list would
/// be read as "you have no files", which is a different and wrong answer.
#[test]
fn a_document_only_host_refuses_rather_than_answering_emptily() {
    let mut server = Server::new(MemoryHost::new(1));
    let response = server
        .handle(&request(
            "tools/call",
            json!({ "name": "create_file", "arguments": { "workspace": WS } }),
        ))
        .expect("a reply");
    let error = response.error.expect("refused");
    assert_eq!(
        error.data.expect("a structured reason")["reason"],
        json!("noSuchWorkspace"),
    );
}

// ---- reads, and what they cost ---------------------------------------------

#[test]
fn list_workspaces_names_the_current_one() {
    let mut server = server();
    let out = call(&mut server, "list_workspaces", json!({}));
    assert_eq!(out["current"], json!(WS));
    assert_eq!(out["workspaces"][0]["id"], json!(WS));
    assert_eq!(out["workspaces"][0]["role"], json!("owner"));
}

/// **`total` beside `count`.** A truncated answer that looks complete is the
/// trap `AGENTS.md` records: the agent proceeds confidently on part of the
/// data. This is the assertion that keeps it impossible.
#[test]
fn a_file_list_says_how_much_it_did_not_return() {
    let mut server = server();
    server.workspace_mut().files.total = 412;
    server.workspace_mut().files.next = Some("cursor_2".to_owned());

    let out = call(&mut server, "list_files", json!({}));
    assert_eq!(out["count"], json!(3));
    assert_eq!(out["total"], json!(412));
    assert_eq!(out["next"], json!("cursor_2"));
}

/// **No documents in a list.** The failure D-094 exists to prevent: one call
/// that spends the agent's whole context. A file row is five fields.
#[test]
fn a_file_row_carries_no_document() {
    let mut server = server();
    let out = call(&mut server, "list_files", json!({}));
    let row = out["files"][0].as_object().expect("an object");

    let allowed = ["id", "name", "project", "updatedAt", "archived"];
    for key in row.keys() {
        assert!(
            allowed.contains(&key.as_str()),
            "a file row grew a `{key}` — a list must stay a list",
        );
    }
}

/// The budget, as a number. A regression here is otherwise invisible: the
/// call still succeeds, it just quietly costs ten times as much.
#[test]
fn a_full_page_of_files_stays_small() {
    let many: Vec<FileRow> = (0..mcp::workspace::PAGE)
        .map(|i| FileRow {
            id: format!("file_{i:020}"),
            name: format!("A file with a fairly long name {i}"),
            project: Some("fold_01".to_owned()),
            updated_at: 1_700_000_000 + i as u64,
            archived: false,
        })
        .collect();
    let mut server = Server::with_workspace(
        MemoryHost::new(1),
        MemoryWorkspace::with(WS, projects(), many),
    );

    let out = call(&mut server, "list_files", json!({}));
    let bytes = serde_json::to_string(&out).expect("serialises").len();
    // 50 rows of id, name, project, time and flag. Eight kilobytes is roomy
    // for that and still a fraction of a context window; the number is here
    // so that doubling it has to be a decision somebody writes down.
    assert!(
        bytes < 8_192,
        "a page of {} files costs {bytes} bytes — the budget is 8192 (D-094)",
        mcp::workspace::PAGE,
    );
}

// ---- writes, and what they stage -------------------------------------------

/// The id exists before the write lands (D-093), which is what lets an agent
/// create a file and immediately open it.
#[test]
fn create_file_returns_an_id_it_can_use_at_once() {
    let mut server = server();
    let out = call(&mut server, "create_file", json!({ "name": "Spec" }));
    let id = out["file"].as_str().expect("an id").to_owned();
    assert!(id.starts_with("file_"), "{id}");

    assert_eq!(
        server.workspace().staged,
        vec![Command::CreateFile {
            id,
            workspace: WS.to_owned(),
            name: "Spec".to_owned(),
            project: None,
        }],
    );
}

/// An unnamed file is named by the product (D-086), not by an empty string
/// here. The tool reports null rather than guessing what the name will be.
#[test]
fn an_unnamed_file_is_left_for_the_product_to_name() {
    let mut server = server();
    let out = call(&mut server, "create_file", json!({}));
    assert_eq!(out["name"], Value::Null);
    let Some(Command::CreateFile { name, .. }) = server.workspace().staged.first() else {
        panic!("nothing staged");
    };
    assert!(name.is_empty(), "{name:?}");
}

#[test]
fn create_file_can_put_it_in_a_project() {
    let mut server = server();
    call(
        &mut server,
        "create_file",
        json!({ "name": "Spec", "project": "fold_01" }),
    );
    let Some(Command::CreateFile { project, .. }) = server.workspace().staged.first() else {
        panic!("nothing staged");
    };
    assert_eq!(project.as_deref(), Some("fold_01"));
}

#[test]
fn rename_file_reports_what_it_replaced() {
    let mut server = server();
    let out = call(
        &mut server,
        "rename_file",
        json!({ "file": "file_01", "name": "Checkout v2" }),
    );
    assert_eq!(out["was"], json!("Checkout flow"));
    assert_eq!(
        server.workspace().staged,
        vec![Command::RenameFile {
            id: "file_01".to_owned(),
            name: "Checkout v2".to_owned(),
        }],
    );
}

/// `null` is a value here — "out of every project" — and omitting the
/// argument is not the same thing. Collapsing them would make the move
/// unexpressible, which is how a tool quietly loses a capability the UI has.
#[test]
fn moving_a_file_out_of_a_project_is_expressible() {
    let mut server = server();
    call(
        &mut server,
        "move_file",
        json!({ "file": "file_01", "project": null }),
    );
    assert_eq!(
        server.workspace().staged,
        vec![Command::MoveFile {
            id: "file_01".to_owned(),
            project: None,
        }],
    );
    assert_eq!(
        refusal(&mut server, "move_file", json!({ "file": "file_01" })),
        "missingParameter",
        "omitting `project` is not the same as passing null",
    );
}

/// The trash is a state, not a delete (D-12) — and the result says so,
/// because an agent that believes it destroyed something behaves differently
/// afterwards.
#[test]
fn archiving_says_it_can_be_undone() {
    let mut server = server();
    let out = call(&mut server, "archive_file", json!({ "file": "file_01" }));
    assert_eq!(out["reversible"], json!(true));
    assert_eq!(
        server.workspace().staged,
        vec![Command::SetFileArchived {
            id: "file_01".to_owned(),
            archived: true,
        }],
    );
}

/// A write can reach a file that is already in the trash, or `restore_file`
/// could never find its target. `workspace::plan` is what arranges that.
#[test]
fn restore_reaches_a_file_in_the_trash() {
    let mut server = server();
    call(&mut server, "restore_file", json!({ "file": "file_03" }));
    assert_eq!(
        server.workspace().staged,
        vec![Command::SetFileArchived {
            id: "file_03".to_owned(),
            archived: false,
        }],
    );
}

#[test]
fn projects_can_be_made_and_renamed() {
    let mut server = server();
    let out = call(&mut server, "create_project", json!({ "name": "Billing" }));
    let id = out["project"].as_str().expect("an id").to_owned();
    assert!(id.starts_with("fold_"), "{id}");

    call(
        &mut server,
        "rename_project",
        json!({ "project": "fold_01", "name": "Checkout v2" }),
    );
    assert_eq!(
        server.workspace().staged[1],
        Command::RenameProject {
            id: "fold_01".to_owned(),
            name: "Checkout v2".to_owned(),
        },
    );
}

// ---- refusals --------------------------------------------------------------

/// **Never a guess at the first workspace.** An agent writing into the wrong
/// workspace is the one mistake here that nobody notices until much later.
#[test]
fn a_call_with_no_workspace_and_no_current_one_refuses() {
    let mut host = MemoryWorkspace::with(WS, projects(), files());
    host.current = None;
    let mut server = Server::with_workspace(MemoryHost::new(1), host);
    assert_eq!(
        refusal(&mut server, "create_file", json!({ "name": "Spec" })),
        "noWorkspace",
    );
    assert!(
        server.workspace().staged.is_empty(),
        "a refused call must stage nothing",
    );
}

/// A workspace you are not in and a workspace that does not exist give the
/// same answer, so the surface cannot be used to discover that an id is real.
#[test]
fn an_unreachable_workspace_is_indistinguishable_from_a_missing_one() {
    let mut server = server();
    assert_eq!(
        refusal(
            &mut server,
            "create_file",
            json!({ "workspace": "work_someone_else" }),
        ),
        "noSuchWorkspace",
    );
}

#[test]
fn an_unknown_file_or_project_is_named_as_such() {
    let mut server = server();
    assert_eq!(
        refusal(
            &mut server,
            "rename_file",
            json!({ "file": "file_zz", "name": "x" })
        ),
        "noSuchFile",
    );
    assert_eq!(
        refusal(
            &mut server,
            "create_file",
            json!({ "name": "x", "project": "fold_zz" }),
        ),
        "noSuchProject",
    );
}

/// An empty name is not a name. Letting it through produces a row a person
/// cannot see in a list and cannot click on.
#[test]
fn a_blank_name_is_refused_rather_than_stored() {
    let mut server = server();
    assert_eq!(
        refusal(
            &mut server,
            "rename_file",
            json!({ "file": "file_01", "name": "   " })
        ),
        "badParameter",
    );
    assert!(server.workspace().staged.is_empty());
}

/// When the host says no, the tool says no — and stages nothing. The path no
/// happy-path test reaches.
#[test]
fn a_host_refusal_reaches_the_agent() {
    let mut host = MemoryWorkspace::with(WS, projects(), files());
    host.refuse = Some("read-only membership".to_owned());
    let mut server = Server::with_workspace(MemoryHost::new(1), host);
    assert_eq!(
        refusal(&mut server, "create_file", json!({ "name": "Spec" })),
        "hostRefused",
    );
}

// ---- the contract the transports implement ---------------------------------

/// Every workspace tool is labelled as one, so the transport routes it to the
/// product tables rather than to a document's Durable Object.
#[test]
fn every_workspace_tool_is_scoped_to_the_workspace() {
    for tool in mcp::tools::workspace::all() {
        assert_eq!(
            tool.scope,
            Scope::Workspace,
            "{} would be routed to a document",
            tool.name,
        );
    }
}

/// Ids come from the host, never from the caller — an agent that chose its
/// own could collide with a row it cannot see (D-093).
#[test]
fn ids_are_minted_by_the_host() {
    let mut host = MemoryWorkspace::with(WS, projects(), files());
    let first = host.mint(Kind::File);
    let second = host.mint(Kind::File);
    assert_ne!(first, second);
    assert!(host.mint(Kind::Project).starts_with("fold_"));
}
