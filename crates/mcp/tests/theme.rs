//! The theme over MCP: reading the document's variables, and writing one.
//!
//! Split from `surface.rs` at the 800-line cap. **Run against both hosts**,
//! like everything in that file, because D-020's byte-identical surface is
//! only verified when the same test runs twice.

use mcp::{Host, LogHost, MemoryHost, Request, Server};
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
/// **Two.** `memory` is what `apps/desktop` serves locally; `log` is the
/// Durable Object's — `apps/api` replays an op log into exactly this type,
/// runs the tool, and persists what it staged. So this is not a stand-in that
/// resembles the remote host, it *is* the remote host, minus the I/O.
///
/// That is what makes D-020's "byte-identical across both transports"
/// verified rather than asserted: every test below runs against both, and a
/// difference in either one fails here.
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

fn call_err<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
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

/// `set_token` writes a design variable, and `get_tokens` then sees it.
///
/// **The theme is a node (0036)**, so this is a property set like any other
/// and history works on it for free. The second half of the test is the part
/// that matters: a write an agent cannot read back is not a write.
#[test]
fn set_token_writes_a_design_variable() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        // The theme node, as `crates/client` builds it: a child of the root
        // carrying the reserved tag.
        let theme = call(
            &mut server,
            "create_frame",
            json!({
                "parent": 0,
                "properties": { "tag": "#theme", "--color-brand": "#2563EB" },
            }),
        )["node"]
            .clone();

        call(
            &mut server,
            "set_token",
            json!({ "token": "brand", "value": "#DC2626" }),
        );

        let tokens = call(&mut server, "get_tokens", json!({}));
        assert!(
            tokens["tokens"]["color"]
                .as_array()
                .is_some_and(|c| c.contains(&json!("brand"))),
            "{name}: the variable is listed: {tokens}",
        );

        let node = call(&mut server, "get_node", json!({ "node": theme }));
        assert_eq!(
            node["properties"]["--color-brand"],
            json!("#DC2626"),
            "{name}: the value moved: {node}",
        );
    }
}

/// A namespace the theme does not have is refused by name.
#[test]
fn set_token_refuses_a_namespace_it_does_not_know() {
    let mut server = Server::new(MemoryHost::new(1));
    call(
        &mut server,
        "create_frame",
        json!({ "parent": 0, "properties": { "tag": "#theme" } }),
    );
    let error = call_err(
        &mut server,
        "set_token",
        json!({ "namespace": "shadow", "token": "card", "value": "0 1px 2px" }),
    );
    assert_eq!(error["reason"], json!("badParameter"));
}

/// `move_node` reorders, not only reparents.
///
/// **Every frame is auto layout (D-033)**, so a node's position among its
/// siblings is its position on the canvas. A tool that could only append was
/// one an agent could not use to put a row above the row already there, which
/// is the move a person makes with a drag.
#[test]
fn move_node_puts_a_node_before_a_sibling() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let column = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("a frame");
        let mut rows = Vec::new();
        for _ in 0..3 {
            rows.push(
                call(&mut server, "create_frame", json!({ "parent": column }))["node"]
                    .as_u64()
                    .expect("a row"),
            );
        }

        call(
            &mut server,
            "move_node",
            json!({ "node": rows[2], "parent": column, "before": rows[0] }),
        );
        let after = call(&mut server, "get_node", json!({ "node": column }));
        assert_eq!(
            after["children"],
            json!([rows[2], rows[0], rows[1]]),
            "{name}: it landed before the sibling named: {after}",
        );

        // And a sibling that is not there is refused rather than appended.
        let error = call_err(
            &mut server,
            "move_node",
            json!({ "node": rows[1], "parent": column, "before": 9999 }),
        );
        assert_eq!(error["reason"], json!("badParameter"), "{name}");
    }
}

/// `remove_token` makes a variable gone, and `get_tokens` agrees.
#[test]
fn remove_token_makes_a_variable_gone() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        call(
            &mut server,
            "create_frame",
            json!({
                "parent": 0,
                "properties": { "tag": "#theme", "--color-brand": "#2563EB" },
            }),
        );

        call(&mut server, "remove_token", json!({ "token": "brand" }));
        let tokens = call(&mut server, "get_tokens", json!({}));
        assert!(
            !tokens.to_string().contains("brand"),
            "{name}: gone from the listing: {tokens}",
        );

        // Removing it again is refused by name, not silently absorbed.
        let error = call_err(&mut server, "remove_token", json!({ "token": "brand" }));
        assert_eq!(error["reason"], json!("badParameter"), "{name}");
    }
}

/// `rename_token` moves the variable **and every reference to it**.
///
/// The name is the reference in this format, so a rename that only moved the
/// theme entry would strand each class on a name the theme no longer defines.
/// The client's rename follows usages; parity (D-020) means this tool is the
/// same operation.
#[test]
fn rename_token_moves_the_variable_and_its_users() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let theme = call(
            &mut server,
            "create_frame",
            json!({
                "parent": 0,
                "properties": { "tag": "#theme", "--color-page": "#FFFFFF" },
            }),
        )["node"]
            .clone();
        let frame = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "bg-page hover:bg-page" } }),
        )["node"]
            .clone();

        let result = call(
            &mut server,
            "rename_token",
            json!({ "token": "page", "to": "canvas" }),
        );
        assert_eq!(
            result["references"],
            json!(1),
            "{name}: one property followed: {result}",
        );

        let node = call(&mut server, "get_node", json!({ "node": theme }));
        assert_eq!(
            node["properties"]["--color-canvas"],
            json!("#FFFFFF"),
            "{name}: the value moved: {node}",
        );
        // Removal is a set to "" (D-035), which `get_tokens` reads as absent.
        let tokens = call(&mut server, "get_tokens", json!({}));
        let colors = tokens["tokens"]["color"].as_array().cloned().unwrap();
        assert!(
            colors.contains(&json!("canvas")) && !colors.contains(&json!("page")),
            "{name}: the listing shows only the new name: {tokens}",
        );
        let user = call(&mut server, "get_node", json!({ "node": frame }));
        assert_eq!(
            user["properties"]["class"],
            json!("bg-canvas hover:bg-canvas"),
            "{name}: the class followed, variants included: {user}",
        );
    }
}

/// A rename of a token the theme does not have is refused by name.
#[test]
fn rename_token_refuses_a_variable_it_does_not_have() {
    let mut server = Server::new(MemoryHost::new(1));
    call(
        &mut server,
        "create_frame",
        json!({ "parent": 0, "properties": { "tag": "#theme" } }),
    );
    let error = call_err(
        &mut server,
        "rename_token",
        json!({ "token": "ghost", "to": "anything" }),
    );
    assert_eq!(error["reason"], json!("badParameter"));
}
