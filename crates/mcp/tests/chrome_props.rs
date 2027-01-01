//! Guides and layout grids over the property surface (D-103, D-020).
//!
//! The client stores both as ordinary properties: `prop:guides` on a page,
//! `prop:layout-grid` on a frame, values in the grammars `doc::chrome`
//! fixes. MCP needs no new tool for them, and this suite is the proof: an
//! agent writes them with `set_properties`, reads them with `get_node`, and
//! the value that comes back is the one the canvas draws from, on both
//! hosts identically. The pixel grid and the rulers themselves get no tool:
//! they are viewport affordances, the parity rule's look-at-things
//! exclusion.

use mcp::{Host, LogHost, MemoryHost, Request, Server};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

/// Both hosts, like the surface suite: `memory` is the desktop's, `log` is
/// the Durable Object's replay type.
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

/// The stored property a `get_node` reports, as the client would read it.
fn property(server: &mut Server<Box<dyn Host>>, node: u64, key: &str) -> Option<String> {
    let read = call(server, "get_node", json!({ "node": node }));
    read["properties"][key].as_str().map(ToOwned::to_owned)
}

#[test]
fn guides_survive_the_property_surface_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        // A page, because that is where D-103 puts guides.
        let page = call(&mut server, "create_page", json!({ "name": "Desktop" }))["node"]
            .as_u64()
            .expect("an id");
        // JSON-quoted like every prop: value, so the printed JSX carries
        // `data-guides="..."` rather than an expression.
        let stored = doc::jsx::quote("v204 h128 v396");
        call(
            &mut server,
            "set_properties",
            json!({ "node": page, "properties": { "prop:guides": stored } }),
        );
        let back = property(&mut server, page, "prop:guides").expect("readable");
        assert_eq!(back, stored, "{label}: the bytes survive unchanged");
        // And the value is the one the canvas draws from: the grammar the
        // client parses accepts exactly what came back.
        let guides = doc::chrome::parse_guides(&doc::jsx::unquote(&back));
        assert_eq!(guides.len(), 3, "{label}");
        assert_eq!(
            doc::chrome::print_guides(&guides),
            "v204 h128 v396",
            "{label}: canonical in, canonical out"
        );
    }
}

#[test]
fn layout_grids_survive_the_property_surface_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("an id");
        let stored = doc::jsx::quote("cols:12 gutter:24 margin:32 color:#FF00001A, grid:8");
        call(
            &mut server,
            "set_properties",
            json!({ "node": frame, "properties": { "prop:layout-grid": stored } }),
        );
        let back = property(&mut server, frame, "prop:layout-grid").expect("readable");
        assert_eq!(back, stored, "{label}");
        let grids = doc::chrome::parse_layout_grids(&doc::jsx::unquote(&back));
        assert_eq!(grids.len(), 2, "{label}");
        assert_eq!(grids[0].kind, doc::chrome::GridKind::Columns(12), "{label}");
        assert_eq!(grids[1].kind, doc::chrome::GridKind::Uniform(8), "{label}");
    }
}

/// The printed JSX of a node carrying chrome props spells them as `data-*`,
/// through the same printer on both hosts: what an agent reads with
/// `get_jsx` is what the exported file will say.
#[test]
fn get_jsx_prints_the_chrome_props_as_data_attributes() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("an id");
        call(
            &mut server,
            "set_properties",
            json!({ "node": frame, "properties": {
                "prop:guides": doc::jsx::quote("v204"),
                "prop:layout-grid": doc::jsx::quote("cols:12 gutter:20 margin:0 color:#FF00001A"),
            } }),
        );
        let jsx = call(&mut server, "get_jsx", json!({ "node": frame }))["jsx"]
            .as_str()
            .expect("source text")
            .to_owned();
        assert!(jsx.contains(r#"data-guides="v204""#), "{label}: {jsx}");
        assert!(
            jsx.contains(r#"data-layout-grid="cols:12 gutter:20 margin:0 color:#FF00001A""#),
            "{label}: {jsx}"
        );
    }
}
