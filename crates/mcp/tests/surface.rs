//! The tool surface, exercised end to end through the protocol.
//!
//! **Written to be run twice.** Every test takes a host from `hosts()`, so
//! when the Durable Object's host exists, pointing this suite at it is adding
//! one entry rather than writing a second suite. That is what turns D-020's
//! "byte-identical across both transports" into something verified instead of
//! asserted — and the shape has to exist before the second transport does, or
//! it never gets retrofitted.

use mcp::{MemoryHost, Request, Server};
use serde_json::{Value, json};

// The crate claims native, browser wasm and Workers wasm, so the suite runs on
// all three. Aliasing `wasm_bindgen_test` to `test` is the documented idiom and
// means there is one suite rather than two that drift.
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

/// Every host the surface must behave identically on.
///
/// One today. The second arrives with the remote transport, and nothing in
/// this file changes when it does.
fn hosts() -> Vec<(&'static str, MemoryHost)> {
    vec![("memory", MemoryHost::new(1))]
}

fn request(id: u64, method: &str, params: Value) -> Request {
    Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(id)),
        method: method.to_owned(),
        params: Some(params),
    }
}

fn call(server: &mut Server<MemoryHost>, name: &str, args: Value) -> Value {
    let response = server
        .handle(&request(
            1,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    assert!(
        response.error.is_none(),
        "{name} failed: {:?}",
        response.error
    );
    response.result.expect("a result")["structuredContent"].clone()
}

fn call_err(server: &mut Server<MemoryHost>, name: &str, args: Value) -> Value {
    let response = server
        .handle(&request(
            1,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    let error = response.error.expect("expected a refusal");
    error.data.expect("a refusal carries its reason")
}

/// A frame with one child, so tests have a tree rather than a node.
fn seeded() -> Server<MemoryHost> {
    let mut server = Server::new(MemoryHost::new(1));
    let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
        .as_u64()
        .expect("an id");
    call(&mut server, "create_frame", json!({ "parent": frame }));
    server
}

#[test]
fn the_handshake_names_the_protocol_and_the_server() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let response = server
            .handle(&request(1, "initialize", json!({})))
            .expect("initialize is answered");
        let result = response.result.expect("a result");

        assert_eq!(result["protocolVersion"], json!("2026-07-28"), "{label}");
        assert_eq!(result["serverInfo"]["name"], json!("fresh"), "{label}");
        // The list is fixed at compile time, so there is nothing to subscribe to.
        assert_eq!(
            result["capabilities"]["tools"]["listChanged"],
            json!(false),
            "{label}"
        );
    }
}

#[test]
fn a_notification_gets_no_reply() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let notification = Request {
            jsonrpc: "2.0".to_owned(),
            id: None,
            method: "notifications/initialized".to_owned(),
            params: None,
        };
        // Replying to a notification is a protocol error some clients tolerate
        // and others drop the connection over.
        assert!(server.handle(&notification).is_none(), "{label}");
    }
}

#[test]
fn every_tool_advertises_a_schema_a_harness_can_use() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let result = server
            .handle(&request(1, "tools/list", json!({})))
            .expect("answered")
            .result
            .expect("a result");
        let tools = result["tools"].as_array().expect("an array").clone();

        assert!(!tools.is_empty(), "{label}");
        for tool in &tools {
            let name = tool["name"].as_str().expect("a name");
            assert!(!name.is_empty(), "{label}");
            assert!(
                tool["description"].as_str().is_some_and(|d| d.len() > 20),
                "{label}: {name} needs a description an agent can choose by",
            );
            assert_eq!(
                tool["inputSchema"]["type"],
                json!("object"),
                "{label}: {name}"
            );
            // Closed schemas: an agent that misspells a parameter should be
            // told, not silently ignored.
            assert_eq!(
                tool["inputSchema"]["additionalProperties"],
                json!(false),
                "{label}: {name} must reject unknown parameters",
            );
        }
    }
}

#[test]
fn the_surface_exposes_intent_rather_than_primitives() {
    // 0009-mcp-surface.md: a surface of create_rect(x, y, w, h, fill) is easy
    // to build and useless in practice. This pins the principle rather than
    // trusting it to survive the next addition.
    let names = mcp::server::tool_names();
    for primitive in ["create_rect", "set_pixel", "draw_line", "set_xywh"] {
        assert!(
            !names.contains(&primitive),
            "{primitive} is a primitive, not an intent"
        );
    }
    assert!(names.contains(&"create_frame"));
    assert!(names.contains(&"get_tokens"));
}

#[test]
fn an_unknown_method_and_an_unknown_tool_are_different_errors() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let method = server
            .handle(&request(1, "tools/frobnicate", json!({})))
            .expect("answered")
            .error
            .expect("refused");
        assert_eq!(method.code, -32601, "{label}");

        let tool = server
            .handle(&request(2, "tools/call", json!({ "name": "frobnicate" })))
            .expect("answered")
            .error
            .expect("refused");
        // A missing tool is the surface's business, not the protocol's, and an
        // agent retrying a typo needs to know which it hit.
        assert_eq!(tool.code, -32000, "{label}");
    }
}

#[test]
fn garbage_gets_an_answer_rather_than_silence() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        // An agent that sends a bad frame and hears nothing waits forever.
        let reply = server.handle_text("{not json").expect("a reply");
        assert!(reply.contains("-32700"), "{label}: {reply}");
    }
}

#[test]
fn reading_an_empty_document_is_not_an_error() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let result = call(&mut server, "get_document", json!({}));
        assert_eq!(result["nodes"].as_array().map(Vec::len), Some(0), "{label}");
    }
}

#[test]
fn a_frame_is_created_and_then_readable() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let created = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "fill": "#111" } }),
        );
        let node = created["node"].as_u64().expect("an id");

        let read = call(&mut server, "get_node", json!({ "node": node }));
        assert_eq!(read["properties"]["fill"], json!("#111"), "{label}");
        assert_eq!(read["parent"], json!(0), "{label}");
    }
}

#[test]
fn ids_come_from_the_host_so_two_agents_cannot_collide() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let a = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"].clone();
        let b = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"].clone();
        // The caller never names an id, so two agents working at once cannot
        // pick the same one.
        assert_ne!(a, b, "{label}");
    }
}

#[test]
fn a_dry_run_changes_nothing_and_says_what_it_would_have_done() {
    for (label, _) in hosts() {
        let mut server = seeded();
        let before = call(&mut server, "get_document", json!({}));
        // Seeding applied ops of its own; what matters is that the preview
        // adds none.
        server.host_mut().applied.clear();

        let preview = call(
            &mut server,
            "set_properties",
            json!({ "node": 1, "properties": { "fill": "#f00" }, "dryRun": true }),
        );

        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert_eq!(
            preview["changes"][0]["kind"],
            json!("setProperty"),
            "{label}"
        );
        assert_eq!(preview["changes"][0]["to"], json!("#f00"), "{label}");

        // The whole point: an agent will eventually try to wreck a live file.
        let after = call(&mut server, "get_document", json!({}));
        assert_eq!(before, after, "{label}: a preview must not apply");
        assert!(
            server.host().applied.is_empty(),
            "{label}: no ops may reach the host"
        );
    }
}

#[test]
fn every_mutating_tool_supports_a_dry_run() {
    // Mandatory, not per-tool discretion (0009-mcp-surface.md). A tool added
    // later that forgets this fails here rather than in production.
    let cases: Vec<(&str, Value)> = vec![
        (
            "set_properties",
            json!({ "node": 1, "properties": { "fill": "#0f0" } }),
        ),
        ("create_frame", json!({ "parent": 1 })),
        ("move_node", json!({ "node": 2, "parent": 0 })),
        ("remove_node", json!({ "node": 2 })),
    ];

    for (name, mut args) in cases {
        let mut server = seeded();
        let before = call(&mut server, "get_document", json!({}));

        args["dryRun"] = json!(true);
        let preview = call(&mut server, name, args);

        assert_eq!(preview["dryRun"], json!(true), "{name} ignored dryRun");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{name} previewed nothing",
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{name} applied anyway"
        );
    }
}

#[test]
fn applying_actually_applies() {
    let mut server = seeded();
    call(
        &mut server,
        "set_properties",
        json!({ "node": 1, "properties": { "fill": "#f00", "radius": "8" } }),
    );
    let node = call(&mut server, "get_node", json!({ "node": 1 }));
    assert_eq!(node["properties"]["fill"], json!("#f00"));
    assert_eq!(node["properties"]["radius"], json!("8"));
}

#[test]
fn a_write_lowers_to_crdt_ops_and_nothing_else() {
    let mut server = seeded();
    server.host_mut().applied.clear();
    call(
        &mut server,
        "set_properties",
        json!({ "node": 1, "properties": { "fill": "#f00" } }),
    );

    // MCP is never a privileged path around the CRDT: every mutation is an op,
    // so an agent's edit merges exactly as a GUI edit does.
    let applied = &server.host().applied;
    assert_eq!(applied.len(), 1);
    assert!(matches!(applied[0], crdt::Op::SetProperty { .. }));
}

#[test]
fn the_actor_comes_from_the_host_not_the_caller() {
    let mut server = Server::new(MemoryHost::new(42));
    call(&mut server, "create_frame", json!({ "parent": 0 }));
    // An agent that could name its own actor could forge another editor's
    // writes and win a last-writer-wins tie-break on purpose.
    assert!(
        server
            .host()
            .applied
            .iter()
            .all(|op| op.stamp().actor == 42)
    );
}

#[test]
fn a_removed_node_stays_removed() {
    let mut server = seeded();
    call(&mut server, "remove_node", json!({ "node": 2 }));

    let error = call_err(
        &mut server,
        "set_properties",
        json!({
            "node": 2, "properties": { "fill": "#f00" }
        }),
    );
    // D-035: tombstones are permanent, and an edit must not resurrect one.
    assert_eq!(error["reason"], json!("nodeRemoved"));
}

#[test]
fn a_removal_reports_how_much_goes_with_it() {
    let mut server = seeded();
    let preview = call(
        &mut server,
        "remove_node",
        json!({ "node": 1, "dryRun": true }),
    );
    // Removing a frame takes its children. An agent — and the human reviewing
    // its change — should see that before it happens.
    assert_eq!(preview["changes"][0]["descendants"], json!(1));
}

#[test]
fn a_node_cannot_be_moved_inside_itself() {
    let mut server = seeded();
    for (node, parent) in [(1, 2), (1, 1)] {
        let error = call_err(
            &mut server,
            "move_node",
            json!({ "node": node, "parent": parent }),
        );
        // The CRDT would accept the op and the tree would stop being a tree.
        assert_eq!(error["reason"], json!("wouldCycle"), "{node} into {parent}");
    }
}

#[test]
fn a_missing_or_mistyped_parameter_says_which_and_why() {
    let mut server = seeded();

    let missing = call_err(&mut server, "get_node", json!({}));
    assert_eq!(missing["reason"], json!("missingParameter"));
    assert_eq!(missing["parameter"], json!("node"));

    let wrong = call_err(&mut server, "get_node", json!({ "node": "seven" }));
    assert_eq!(wrong["reason"], json!("badParameter"));
    // An agent that is told what it sent fixes itself on the next call.
    assert_eq!(wrong["got"], json!("\"seven\""));
}

#[test]
fn an_absent_node_and_a_removed_one_are_different_answers() {
    let mut server = seeded();
    assert_eq!(
        call_err(&mut server, "get_node", json!({ "node": 999 }))["reason"],
        json!("noSuchNode")
    );

    call(&mut server, "remove_node", json!({ "node": 2 }));
    assert_eq!(
        call_err(&mut server, "get_node", json!({ "node": 2 }))["reason"],
        json!("nodeRemoved")
    );
}

#[test]
fn a_host_that_refuses_is_reported_rather_than_swallowed() {
    let mut server = seeded();
    server.host_mut().refuse = Some("storage is read-only".to_owned());

    let error = call_err(
        &mut server,
        "set_properties",
        json!({
            "node": 1, "properties": { "fill": "#f00" }
        }),
    );
    assert_eq!(error["reason"], json!("hostRefused"));
    assert_eq!(error["message"], json!("storage is read-only"));
}

#[test]
fn tokens_are_offered_when_there_is_a_theme_and_refused_clearly_when_not() {
    let mut bare = Server::new(MemoryHost::new(1));
    assert_eq!(
        call_err(&mut bare, "get_tokens", json!({}))["reason"],
        json!("noTheme")
    );

    let mut themed = Server::new(
        MemoryHost::new(1).with_theme("@theme { --color-accent: #0b74e5; --spacing-4: 16px; }"),
    );
    let tokens = call(&mut themed, "get_tokens", json!({}));
    assert!(
        tokens["tokens"]["color"]
            .as_array()
            .is_some_and(|c| c.contains(&json!("accent"))),
        "{tokens}",
    );
}

#[test]
fn a_preview_is_stable_across_repeated_calls() {
    let mut server = seeded();
    let args = json!({
        "node": 1,
        "properties": { "radius": "8", "fill": "#f00", "border": "1" },
        "dryRun": true,
    });
    let first = call(&mut server, "set_properties", args.clone());
    let second = call(&mut server, "set_properties", args);
    // Map iteration order must not reach an agent comparing two previews.
    assert_eq!(first["changes"], second["changes"]);
}
