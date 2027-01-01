//! Components over MCP (D-26), against both hosts.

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

/// A card an agent drew, as the shell would: a frame with a text layer.
fn drawn_card<H: Host>(server: &mut Server<H>) -> u64 {
    let card = call(
        server,
        "create_frame",
        json!({
            "parent": 0,
            "properties": {
                "prop:name": "Card",
                "class": "flex flex-col gap-[8px] bg-page",
            },
        }),
    )["node"]
        .as_u64()
        .expect("a frame");
    call(
        server,
        "create_text",
        json!({ "parent": card, "text": "Hello" }),
    );
    card
}

/// The whole round trip: create, place, detach, on both hosts.
///
/// **The identity rule is the part worth holding.** The node a component is
/// made from keeps its id and becomes the instance; an instance is a leaf;
/// detaching rebuilds the layers from the definition, including content.
#[test]
fn a_component_is_created_placed_and_detached() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let card = drawn_card(&mut server);

        let made = call(&mut server, "create_component", json!({ "node": card }));
        assert_eq!(made["name"], json!("Card"), "{name}: named after the layer");
        assert_eq!(made["instance"], json!(card), "{name}: the id survives");

        let node = call(&mut server, "get_node", json!({ "node": card }));
        assert_eq!(node["properties"]["tag"], json!("Card"), "{name}");
        assert_eq!(node["children"], json!([]), "{name}: an instance is a leaf",);

        // A second instance, placed beside the first.
        let placed = call(
            &mut server,
            "place_instance",
            json!({ "parent": 0, "component": "Card" }),
        )["node"]
            .as_u64()
            .expect("an instance");

        // Detach it: the layers come back, content included.
        let detached = call(&mut server, "detach_node", json!({ "node": placed }));
        assert_eq!(detached["layers"], json!(1), "{name}: {detached}");
        let node = call(&mut server, "get_node", json!({ "node": placed }));
        assert_eq!(node["properties"]["tag"], json!("div"), "{name}");
        let child = node["children"][0].as_u64().expect("the text layer");
        let text = call(&mut server, "get_node", json!({ "node": child }));
        assert_eq!(text["properties"]["text"], json!("Hello"), "{name}");
        assert_eq!(
            node["properties"]["class"],
            json!("flex flex-col gap-[8px] bg-page"),
            "{name}: the classes it was drawn with",
        );
    }
}

/// The names an instance cannot be given: lowercase, or already taken.
#[test]
fn a_component_name_is_capitalised_and_unique() {
    let mut server = Server::new(MemoryHost::new(1));
    let card = drawn_card(&mut server);
    let error = call_err(
        &mut server,
        "create_component",
        json!({ "node": card, "name": "card" }),
    );
    assert_eq!(error["reason"], json!("badParameter"));

    call(&mut server, "create_component", json!({ "node": card }));
    let second = call(
        &mut server,
        "create_frame",
        json!({ "parent": 0, "properties": { "prop:name": "Card" } }),
    )["node"]
        .clone();
    let error = call_err(&mut server, "create_component", json!({ "node": second }));
    assert_eq!(error["reason"], json!("badParameter"));
}

/// Placing an instance of nothing is refused by name.
#[test]
fn placing_an_undeclared_component_is_refused() {
    let mut server = Server::new(MemoryHost::new(1));
    let error = call_err(
        &mut server,
        "place_instance",
        json!({ "parent": 0, "component": "Ghost" }),
    );
    assert_eq!(error["reason"], json!("badParameter"));
}
