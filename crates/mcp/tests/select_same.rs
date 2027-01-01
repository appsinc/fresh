//! `select_same` through the protocol, per criterion, on both hosts.
//!
//! The tool is the MCP half of the context menu's Select same (0046): the
//! menu replaces the client's selection, the tool answers with ids, and
//! `doc::select_same` is the one definition both resolve through (D-020).
//! Beside it, the batch half of parity: per-node style writes through
//! `set_properties` land on each node and read back exactly.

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

fn call<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
    let request = Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(1)),
        method: "tools/call".to_owned(),
        params: Some(json!({ "name": name, "arguments": args })),
    };
    let reply = server.handle(&request).expect("a reply");
    assert!(reply.error.is_none(), "{name} errored: {:?}", reply.error);
    reply.result.expect("a result")["structuredContent"].clone()
}

fn call_err<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
    let request = Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(1)),
        method: "tools/call".to_owned(),
        params: Some(json!({ "name": name, "arguments": args })),
    };
    let reply = server.handle(&request).expect("a reply");
    let error = reply.error.expect("expected a refusal");
    error.data.expect("a refusal carries its reason")
}

fn frame<H: Host>(server: &mut Server<H>, parent: u64, props: Value) -> u64 {
    call(
        server,
        "create_frame",
        json!({ "parent": parent, "properties": props }),
    )["node"]
        .as_u64()
        .expect("an id")
}

/// A page holding two accent cards (one nested), an ink card and a text
/// layer, the shape every criterion below reads.
fn seeded<H: Host>(server: &mut Server<H>) -> (u64, u64, u64, u64, u64) {
    // A theme first: the subset resolves `bg-accent` through the document's
    // own tokens or rejects it, and a scan over rejected classes would
    // compare empty signatures and match everything. The theme node, as
    // `crates/client` builds it: a root child carrying the reserved tag.
    call(
        server,
        "create_frame",
        json!({
            "parent": 0,
            "properties": {
                "tag": "#theme",
                "--color-accent": "#006FEE",
                "--color-ink": "#11181C",
            },
        }),
    );
    let page = frame(server, 0, json!({ "tag": "page", "prop:name": "Page 1" }));
    let a = frame(
        server,
        page,
        json!({ "prop:name": "Card", "class": "flex bg-accent border border-ink" }),
    );
    let b = frame(
        server,
        a,
        json!({ "prop:name": "Chip", "class": "bg-accent flex" }),
    );
    let c = frame(
        server,
        page,
        json!({ "prop:name": "Card", "class": "flex bg-ink border border-ink" }),
    );
    let d = call(
        server,
        "create_text",
        json!({ "parent": page, "text": "Hello", "properties": { "prop:name": "Label" } }),
    )["node"]
        .as_u64()
        .expect("an id");
    (page, a, b, c, d)
}

#[test]
fn same_fill_answers_the_matching_ids_with_an_honest_total() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_, a, b, _, _) = seeded(&mut server);
        let out = call(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "fill" }),
        );
        assert_eq!(out["nodes"], json!([a, b]), "{label}");
        assert_eq!(out["count"], json!(2), "{label}");
        assert_eq!(out["total"], json!(2), "{label}: total beside count");
    }
}

#[test]
fn same_stroke_and_same_name_each_match_their_pair() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_, a, _, c, _) = seeded(&mut server);
        let stroke = call(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "stroke" }),
        );
        assert_eq!(stroke["nodes"], json!([a, c]), "{label}: border border-ink");
        let name = call(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "name" }),
        );
        assert_eq!(name["nodes"], json!([a, c]), "{label}: the two Cards");
    }
}

#[test]
fn same_font_answers_on_text_and_refuses_a_frame() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_, a, _, _, d) = seeded(&mut server);
        let out = call(
            &mut server,
            "select_same",
            json!({ "node": d, "criterion": "font" }),
        );
        assert_eq!(out["nodes"], json!([d]), "{label}: the one text node");

        let refusal = call_err(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "font" }),
        );
        assert!(
            refusal.to_string().contains("not text"),
            "{label}: {refusal}",
        );
    }
}

#[test]
fn same_component_matches_instances_by_their_shared_tag() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (page, a, _, _, _) = seeded(&mut server);
        // Declare a component from `a` (which becomes its first instance),
        // then place two more.
        let name = call(&mut server, "create_component", json!({ "node": a }))["name"]
            .as_str()
            .expect("a component name")
            .to_owned();
        let first = call(
            &mut server,
            "place_instance",
            json!({ "parent": page, "component": name }),
        )["node"]
            .as_u64()
            .expect("an id");
        let second = call(
            &mut server,
            "place_instance",
            json!({ "parent": page, "component": name }),
        )["node"]
            .as_u64()
            .expect("an id");

        let out = call(
            &mut server,
            "select_same",
            json!({ "node": first, "criterion": "component" }),
        );
        assert_eq!(out["nodes"], json!([a, first, second]), "{label}");

        // A plain frame is not an instance, and the refusal says so.
        let refusal = call_err(
            &mut server,
            "select_same",
            json!({ "node": page, "criterion": "component" }),
        );
        assert!(
            refusal.to_string().contains("not an instance"),
            "{label}: {refusal}",
        );
    }
}

#[test]
fn an_unknown_criterion_is_refused_by_name() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_, a, ..) = seeded(&mut server);
        let refusal = call_err(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "vibes" }),
        );
        assert!(refusal.to_string().contains("vibes"), "{label}: {refusal}");
    }
}

/// The batch half of parity (0046): an agent writes a style per node with
/// one `set_properties` each, and every node carries its own class after.
/// This is the surface the inspector's multi-select writes map onto.
#[test]
fn batch_style_writes_land_per_node_and_read_back() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_, a, b, c, _) = seeded(&mut server);
        for (node, class) in [
            (a, "flex bg-accent border border-ink shadow-md"),
            (b, "bg-accent flex shadow-md"),
            (c, "flex bg-ink border border-ink shadow-md"),
        ] {
            call(
                &mut server,
                "set_properties",
                json!({ "node": node, "properties": { "class": class } }),
            );
        }
        for node in [a, b, c] {
            let read = call(&mut server, "get_node", json!({ "node": node }));
            let class = read["properties"]["class"].as_str().expect("a class");
            assert!(class.contains("shadow-md"), "{label}: {node}: {class}");
        }
        // And the shared scan sees the consequence: all three share a fill
        // family only where they actually agree.
        let out = call(
            &mut server,
            "select_same",
            json!({ "node": a, "criterion": "fill" }),
        );
        assert_eq!(out["total"], json!(2), "{label}: a and b still share bg");
    }
}
