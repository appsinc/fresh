//! Pages over MCP (D-100), against both hosts.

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

/// A page is created, listed, and renamed through the property it carries.
///
/// **No `rename_page`.** A page's name is `prop:name`, which `set_properties`
/// already writes: a second way to say the same thing is a second thing every
/// agent has to read before it can choose.
#[test]
fn pages_are_created_listed_and_renamed() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        assert_eq!(
            call(&mut server, "list_pages", json!({}))["count"],
            json!(0),
            "{name}: a fresh document has no pages",
        );

        let page = call(&mut server, "create_page", json!({ "name": "Desktop" }))["node"]
            .as_u64()
            .expect("a page");
        call(&mut server, "create_page", json!({ "name": "Mobile" }));

        let listed = call(&mut server, "list_pages", json!({}));
        assert_eq!(listed["count"], json!(2), "{name}: {listed}");
        assert_eq!(listed["pages"][0]["name"], json!("Desktop"), "{name}");
        assert_eq!(listed["pages"][1]["name"], json!("Mobile"), "{name}");

        // Layers go inside a page, and the listing counts them.
        call(&mut server, "create_frame", json!({ "parent": page }));
        let listed = call(&mut server, "list_pages", json!({}));
        assert_eq!(listed["pages"][0]["layers"], json!(1), "{name}: {listed}");

        call(
            &mut server,
            "set_properties",
            json!({ "node": page, "properties": { "prop:name": "Web" } }),
        );
        let listed = call(&mut server, "list_pages", json!({}));
        assert_eq!(listed["pages"][0]["name"], json!("Web"), "{name}: {listed}");
    }
}

/// A page carries the layout that keeps artboards side by side.
///
/// **Not decoration.** Without it a page stretches its artboards to match each
/// other, so `Desktop · 1440` and `Mobile · 390` come out the same width.
#[test]
fn a_page_lays_its_artboards_out_in_a_row() {
    let mut server = Server::new(MemoryHost::new(1));
    let page = call(&mut server, "create_page", json!({}))["node"]
        .as_u64()
        .expect("a page");
    let node = call(&mut server, "get_node", json!({ "node": page }));
    let class = node["properties"]["class"]
        .as_str()
        .expect("a page carries a class");
    assert!(class.contains("flex-row"), "{class}");
    assert!(
        class.contains("items-start"),
        "the cross axis must not resize them: {class}",
    );
}
