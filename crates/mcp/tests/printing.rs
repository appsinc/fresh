//! The printed forms of a document: `get_jsx` and `file_source`.
//!
//! Split from `surface.rs` at the 800-line cap. **Run against both hosts**,
//! like everything there, because D-020's byte-identical surface is only
//! verified when the same test runs twice.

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

/// `get_jsx` returns the printer's own output for a subtree (D-37/D-020):
/// what an agent reads is what the client's Copy as JSX copies.
#[test]
fn get_jsx_prints_the_subtree() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(
            &mut server,
            "create_frame",
            json!({
                "parent": 0,
                "properties": { "tag": "section", "class": "flex gap-4" },
            }),
        )["node"]
            .clone();
        let read = call(&mut server, "get_jsx", json!({ "node": frame }));
        assert_eq!(
            read["jsx"],
            json!("<section className=\"flex gap-4\" />\n"),
            "{name}: bare, double-quoted, self-closing: {read}",
        );
    }
}

/// `file_source` prints the first page as a frame the parser accepts —
/// `#page` is a reserved tag, and a share page fed `<#page>` would render
/// as "unrenderable" with a healthy document behind it (D-51).
#[test]
fn file_source_prints_a_paged_document_as_a_frame() {
    let mut server = Server::new(MemoryHost::new(1));
    let page = call(
        &mut server,
        "create_frame",
        json!({ "parent": 0, "properties": { "tag": "#page", "prop:name": "Page 1" } }),
    )["node"]
        .clone();
    call(
        &mut server,
        "create_frame",
        json!({ "parent": page, "properties": { "tag": "section", "class": "flex gap-4" } }),
    );

    let source = mcp::file_source(mcp::Host::document(server.host()));
    assert!(source.contains("export default function Frame"), "{source}");
    assert!(
        !source.contains("#page"),
        "the reserved tag never prints: {source}"
    );
    assert!(source.contains("<section"), "{source}");
    let tree = doc::jsx::parse_frame(&source, "Frame").expect("the site can parse it back");
    assert_eq!(tree.name, "Frame");
}

/// `paste_svg` mints the node the desktop paste mints, and the markup
/// round-trips: what `get_jsx` prints parses back with the bytes intact
/// (D-020's parity for the one thing a clipboard does that an agent cannot).
#[test]
fn paste_svg_round_trips_through_the_printer() {
    const SOURCE: &str = "<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" fill=\"none\" stroke=\"currentColor\"><path d=\"M5 12h14\"/></svg>";
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let node = call(
            &mut server,
            "paste_svg",
            json!({ "parent": 0, "source": SOURCE, "name": "Plus" }),
        )["node"]
            .clone();

        let read = call(&mut server, "get_node", json!({ "node": node }));
        assert_eq!(read["properties"]["tag"], json!("svg"), "{name}: {read}");
        assert_eq!(
            read["properties"]["svg"],
            json!("<path d=\"M5 12h14\"/>"),
            "{name}: the markup, verbatim",
        );
        assert_eq!(read["properties"]["class"], json!("w-[24px] h-[24px]"));

        // The printed subtree parses back to the same markup: the property
        // the whole storage scheme promises.
        let jsx = call(&mut server, "get_jsx", json!({ "node": node }))["jsx"]
            .as_str()
            .expect("source")
            .to_owned();
        let framed = format!("export default function Pasted() {{\n  return (\n{jsx}  );\n}}\n");
        let tree = doc::jsx::parse_frame(&framed, "Pasted").expect("our output parses");
        assert_eq!(tree.root.get("svg"), Some("<path d=\"M5 12h14\"/>"));
        assert_eq!(tree.root.get("prop:stroke"), Some("\"currentColor\""));
    }
}

/// The refusals the description promises: not svg, and markup the file
/// could not carry back.
#[test]
fn paste_svg_refuses_what_the_file_cannot_carry() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        for source in [
            "hello",
            "<div><svg /></div>",
            "<svg><style>.a{fill:red}</style></svg>",
            "<svg><script>alert(1)</script></svg>",
        ] {
            let response = server
                .handle(&request(
                    1,
                    "tools/call",
                    json!({ "name": "paste_svg", "arguments": { "parent": 0, "source": source } }),
                ))
                .expect("a reply");
            assert!(response.error.is_some(), "{name}: {source:?} should refuse",);
        }
    }
}
