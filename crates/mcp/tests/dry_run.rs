//! Dry runs: every mutating tool previews without writing.
//!
//! Split out of `surface.rs` when that file crossed the 800-line cap; the
//! seam was already there. One test is host-specific on purpose and says why.

use mcp::{Host, LogHost, MemoryHost, Request, Server};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn hosts() -> Vec<(&'static str, Box<dyn Host>)> {
    vec![
        ("memory", Box::new(MemoryHost::new(1))),
        ("log", Box::new(LogHost::replay(&[], 1))),
    ]
}

fn request(id: u64, method: &str, params: Value) -> Request {
    Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(id)),
        method: method.to_owned(),
        params: Some(params),
    }
}

fn call<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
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

/// A server with something in it to preview against, per host.
fn seeded_hosts() -> Vec<(&'static str, Server<Box<dyn Host>>)> {
    hosts()
        .into_iter()
        .map(|(label, host)| {
            let mut server = Server::new(host);
            let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
                .as_u64()
                .expect("an id");
            // The child carries a colour so the sweep has something for
            // replace_colour to preview.
            call(
                &mut server,
                "create_frame",
                json!({ "parent": frame, "properties": { "class": "flex flex-col bg-accent" } }),
            );
            (label, server)
        })
        .collect()
}

#[test]
fn a_dry_run_changes_nothing_and_says_what_it_would_have_done() {
    // On `memory` specifically: this asserts that *no op reached the host at
    // all*, which needs the recorder only `MemoryHost` has. The
    // host-independent half (that the document is unchanged) runs on both
    // hosts in `every_mutating_tool_supports_a_dry_run`.
    let mut server = Server::new(MemoryHost::new(1));
    let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
        .as_u64()
        .expect("an id");
    server.host_mut().applied.clear();

    let before = call(&mut server, "get_document", json!({}));
    let preview = call(
        &mut server,
        "set_properties",
        json!({ "node": frame, "properties": { "fill": "#f00" }, "dryRun": true }),
    );

    assert_eq!(preview["dryRun"], json!(true));
    assert_eq!(preview["changes"][0]["kind"], json!("setProperty"));
    assert_eq!(preview["changes"][0]["to"], json!("#f00"));

    // The whole point: an agent will eventually try to wreck a live file.
    assert_eq!(before, call(&mut server, "get_document", json!({})));
    assert!(
        server.host().applied.is_empty(),
        "a preview must hand the host no ops at all",
    );
}

/// A minimal Paper export the sweep can import.
const IMPORTABLE: &str = "export default function P() { return (<div className=\"flex\" />); }";

#[test]
fn every_mutating_tool_supports_a_dry_run() {
    // Mandatory, not per-tool discretion (0009-mcp-surface.md). Iterating the
    // tools rather than naming them means one added later that forgets this
    // fails here rather than in a designer's file.
    let cases: Vec<(&str, Value)> = vec![
        (
            "set_properties",
            json!({ "node": 1, "properties": { "fill": "#0f0" } }),
        ),
        (
            "replace_colour",
            json!({ "nodes": 1, "from": { "token": "accent" }, "to": "ink" }),
        ),
        ("create_frame", json!({ "parent": 1 })),
        (
            "paste_svg",
            json!({ "parent": 1, "source": "<svg viewBox=\"0 0 24 24\"><path d=\"M5 12h14\"/></svg>" }),
        ),
        ("move_node", json!({ "node": 2, "parent": 0 })),
        ("remove_node", json!({ "node": 2 })),
        (
            "place_image",
            json!({ "node": 1, "asset": "0123456789abcdef0123456789abcdef.png" }),
        ),
        ("import_paper", json!({ "source": IMPORTABLE })),
    ];

    for (name, args) in cases {
        for (label, mut server) in seeded_hosts() {
            let before = call(&mut server, "get_document", json!({}));

            let mut preview_args = args.clone();
            preview_args["dryRun"] = json!(true);
            let preview = call(&mut server, name, preview_args);

            assert_eq!(
                preview["dryRun"],
                json!(true),
                "{label}: {name} ignored dryRun"
            );
            assert!(
                preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
                "{label}: {name} previewed nothing",
            );
            assert_eq!(
                before,
                call(&mut server, "get_document", json!({})),
                "{label}: {name} applied anyway",
            );
        }
    }
}
