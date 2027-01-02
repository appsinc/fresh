//! Dry runs: every mutating tool previews without writing.
//!
//! Split out of `surface.rs` when that file crossed the 800-line cap; the
//! seam was already there. One test is host-specific on purpose and says why.

use mcp::{Host, HostError, LogHost, MemoryHost, Request, Server, ToolError};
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
        (
            "set_interaction",
            json!({ "node": 2, "trigger": "click", "action": "navigate:1", "transition": "dissolve", "fixed": true }),
        ),
        (
            "set_shader",
            json!({ "node": 1, "preset": "aurora", "speed": 1.25 }),
        ),
        (
            "set_photo_grade",
            json!({ "node": 1, "preset": "portra_400", "exposure": 0.5 }),
        ),
        ("reset_photo_grade", json!({ "node": 1 })),
        (
            "import_html_snippet",
            json!({ "parent": 1, "html": "<div class=\"flex p-4\"><span>Hi</span></div>" }),
        ),
        (
            "create_vector_path",
            json!({ "parent": 1, "shape": "star", "width": 80, "height": 80 }),
        ),
        (
            "edit_vector_path",
            json!({ "node": 1, "svg_d": "M0 0 L80 0 L80 80 Z" }),
        ),
        ("set_keyframes", json!({ "node": 1, "preset": "fade_up" })),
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

struct FigmaStub<H: Host> {
    inner: H,
    prepared: import::figma::Prepared,
}

impl<H: Host> Host for FigmaStub<H> {
    fn document(&self) -> &crdt::Document {
        self.inner.document()
    }

    fn apply(&mut self, ops: &[crdt::Op]) -> Result<(), HostError> {
        self.inner.apply(ops)
    }

    fn actor(&self) -> crdt::Actor {
        self.inner.actor()
    }

    fn next_lamport(&mut self) -> crdt::Lamport {
        self.inner.next_lamport()
    }

    fn theme(&self) -> Option<&doc::Theme> {
        self.inner.theme()
    }

    fn fetch_figma(
        &mut self,
        _file_key: &str,
        _convert_auto_layout: bool,
    ) -> Result<import::figma::Prepared, ToolError> {
        Ok(self.prepared.clone())
    }
}

#[test]
fn convert_to_auto_layout_and_import_figma_support_a_dry_run() {
    // convert_to_auto_layout needs an absolute frame with fixed-size children.
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "relative w-[300px] h-[100px]" } }),
        )["node"]
            .as_u64()
            .expect("frame id");
        call(
            &mut server,
            "create_frame",
            json!({ "parent": frame, "properties": { "class": "absolute left-[10px] top-[10px] w-[100px] h-[60px]" } }),
        );
        call(
            &mut server,
            "create_frame",
            json!({ "parent": frame, "properties": { "class": "absolute left-[130px] top-[10px] w-[100px] h-[60px]" } }),
        );
        let before = call(&mut server, "get_document", json!({}));
        let preview = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame, "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{label}: convert_to_auto_layout previewed nothing"
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}: convert_to_auto_layout applied anyway"
        );
    }

    // import_figma needs a host implementing fetch_figma.
    let prepared = import::figma::Prepared {
        name: "Preview".to_owned(),
        pages: vec![import::figma::Page {
            name: "Page 1".to_owned(),
            frames: vec![import::figma::WireNode {
                props: vec![
                    ("tag".to_owned(), "div".to_owned()),
                    ("class".to_owned(), "flex".to_owned()),
                ],
                children: Vec::new(),
            }],
        }],
        components: Vec::new(),
        tokens: Vec::new(),
        report: import::report::Report::new(),
    };
    fn check_figma<H: Host>(label: &str, mut server: Server<FigmaStub<H>>) {
        let before = call(&mut server, "get_document", json!({}));
        let preview = call(
            &mut server,
            "import_figma",
            json!({ "fileKey": "AbC123xyz", "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{label}: import_figma previewed nothing"
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}: import_figma applied anyway"
        );
    }

    check_figma(
        "memory",
        Server::new(FigmaStub {
            inner: MemoryHost::new(1),
            prepared: prepared.clone(),
        }),
    );
    check_figma(
        "log",
        Server::new(FigmaStub {
            inner: LogHost::replay(&[], 1),
            prepared,
        }),
    );
}

#[test]
fn boolean_op_supports_a_dry_run() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let a = call(
            &mut server,
            "create_vector_path",
            json!({ "parent": 0, "shape": "rect", "width": 100, "height": 100 }),
        )["node"]
            .as_u64()
            .expect("node a");
        let b = call(
            &mut server,
            "create_vector_path",
            json!({ "parent": 0, "svg_d": "M50 50 L150 50 L150 150 L50 150 Z" }),
        )["node"]
            .as_u64()
            .expect("node b");

        let before = call(&mut server, "get_document", json!({}));
        for keep_inputs in [false, true] {
            let preview = call(
                &mut server,
                "boolean_op",
                json!({
                    "a": a,
                    "b": b,
                    "op": "subtract",
                    "keep_inputs": keep_inputs,
                    "dryRun": true
                }),
            );
            assert_eq!(preview["dryRun"], json!(true), "{label}");
            assert!(
                preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
                "{label}: boolean_op previewed nothing (keep_inputs={keep_inputs})"
            );
            assert_eq!(
                before,
                call(&mut server, "get_document", json!({})),
                "{label}: boolean_op applied anyway (keep_inputs={keep_inputs})"
            );
        }
    }
}
