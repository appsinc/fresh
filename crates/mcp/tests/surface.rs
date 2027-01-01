//! The tool surface, exercised end to end through the protocol.
//!
//! **Written to be run twice.** Every test takes a host from `hosts()`, so
//! when the Durable Object's host exists, pointing this suite at it is adding
//! one entry rather than writing a second suite. That is what turns D-020's
//! "byte-identical across both transports" into something verified instead of
//! asserted — and the shape has to exist before the second transport does, or
//! it never gets retrofitted.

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

/// A frame with one child, so tests have a tree rather than a node.
///
/// Built through the tools rather than by seeding state directly, which means
/// it works on any host and the arrangement is itself covered.
fn seeded_on(host: Box<dyn Host>) -> Server<Box<dyn Host>> {
    let mut server = Server::new(host);
    let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
        .as_u64()
        .expect("an id");
    // The child carries a colour so the dry-run sweep has something for
    // replace_colour to preview; every other case writes its own state.
    call(
        &mut server,
        "create_frame",
        json!({ "parent": frame, "properties": { "class": "flex flex-col bg-accent" } }),
    );
    server
}

/// Every host, each seeded.
fn seeded_hosts() -> Vec<(&'static str, Server<Box<dyn Host>>)> {
    hosts()
        .into_iter()
        .map(|(label, h)| (label, seeded_on(h)))
        .collect()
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
    // On `memory` specifically: this asserts that *no op reached the host at
    // all*, which needs the recorder only `MemoryHost` has. The
    // host-independent half — that the document is unchanged — runs on both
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

#[test]
fn applying_actually_applies() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;
        call(
            &mut server,
            "set_properties",
            json!({ "node": 1, "properties": { "fill": "#f00", "radius": "8" } }),
        );
        let node = call(&mut server, "get_node", json!({ "node": 1 }));
        assert_eq!(node["properties"]["fill"], json!("#f00"));
        assert_eq!(node["properties"]["radius"], json!("8"));
    }
}

#[test]
fn a_write_lowers_to_crdt_ops_and_nothing_else() {
    // `memory` only, because it asserts on the *ops handed to the host*, and
    // the recorder that captures them is a test facility rather than part of
    // the trait. What the trait can show — that the document ends up correct —
    // is asserted for both hosts in `applying_actually_applies`.
    let mut server = Server::new(MemoryHost::new(1));
    let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
        .as_u64()
        .expect("an id");
    server.host_mut().applied.clear();

    call(
        &mut server,
        "set_properties",
        json!({ "node": frame, "properties": { "fill": "#f00" } }),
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
    assert!(
        !server.host().applied.is_empty(),
        "the call must have produced ops"
    );
}

#[test]
fn a_removed_node_stays_removed() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;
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
}

#[test]
fn a_removal_reports_how_much_goes_with_it() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;
        let preview = call(
            &mut server,
            "remove_node",
            json!({ "node": 1, "dryRun": true }),
        );
        // Removing a frame takes its children. An agent — and the human reviewing
        // its change — should see that before it happens.
        assert_eq!(preview["changes"][0]["descendants"], json!(1));
    }
}

#[test]
fn a_node_cannot_be_moved_inside_itself() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;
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
}

#[test]
fn a_missing_or_mistyped_parameter_says_which_and_why() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;

        let missing = call_err(&mut server, "get_node", json!({}));
        assert_eq!(missing["reason"], json!("missingParameter"));
        assert_eq!(missing["parameter"], json!("node"));

        let wrong = call_err(&mut server, "get_node", json!({ "node": "seven" }));
        assert_eq!(wrong["reason"], json!("badParameter"));
        // An agent that is told what it sent fixes itself on the next call.
        assert_eq!(wrong["got"], json!("\"seven\""));
    }
}

#[test]
fn an_absent_node_and_a_removed_one_are_different_answers() {
    for (label, mut server) in seeded_hosts() {
        let _ = label;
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
}

#[test]
fn a_host_that_refuses_is_reported_rather_than_swallowed() {
    // `memory` only: refusing on demand is a test facility. A real host
    // refuses when its storage does, which no suite can arrange on both.
    let mut server = Server::new(MemoryHost::new(1));
    let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
        .as_u64()
        .expect("an id");
    server.host_mut().refuse = Some("storage is read-only".to_owned());

    let error = call_err(
        &mut server,
        "set_properties",
        json!({ "node": frame, "properties": { "fill": "#f00" } }),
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
    for (label, mut server) in seeded_hosts() {
        let _ = label;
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
}

#[test]
fn reads_and_writes_are_labelled_so_a_transport_can_gate_them() {
    // `apps/api` refuses a mutating call from a viewer, and asks the crate
    // which calls mutate. A list of names kept in the app would be a second
    // source of truth that drifts the first time a tool is added.
    // Named by what they do rather than listed, so a tool added to either
    // half has to be classified rather than inheriting a default.
    for tool in mcp::tools::all() {
        // `select_same` is the one read outside the prefixes: it carries the
        // context menu entry's own name (0046) because the two are one
        // definition, and it answers ids without staging an op.
        // `import_report` reads the stored report back (0047): it is named
        // for the thing it returns, the way `select_same` is named for the
        // menu entry it mirrors, and it stages nothing.
        let reads = tool.name.starts_with("get_")
            || tool.name.starts_with("list_")
            || tool.name.starts_with("search_")
            || tool.name == "select_same"
            || tool.name == "import_report";
        assert_eq!(
            tool.mutates, !reads,
            "{} is labelled wrongly — a `get_`/`list_`/`search_` tool reads and \
             everything else writes",
            tool.name,
        );
    }
}

#[test]
fn an_unknown_tool_is_treated_as_mutating() {
    // Refusing a read we do not recognise is recoverable. Allowing a write we
    // do not recognise is not.
    assert!(mcp::tools::mutates("something_added_later"));
    assert!(!mcp::tools::mutates("get_document"));
}

/// `create_text` makes a node the canvas can actually draw.
///
/// **The two things it encodes are the two I got wrong by hand**: a node
/// tagged anything but `#text` is not a text node, and one with no words lays
/// out at zero height. Both produce a layer in the tree and nothing on screen.
#[test]
fn create_text_makes_a_drawable_text_node() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let node = call(
            &mut server,
            "create_text",
            json!({ "parent": 0, "text": "Order summary" }),
        )["node"]
            .as_u64()
            .expect("an id");

        let shown = call(&mut server, "get_node", json!({ "node": node }));
        let props = &shown["properties"];
        assert_eq!(props["tag"], json!("#text"), "{name}: tagged as text");
        assert_eq!(
            props["text"],
            json!("Order summary"),
            "{name}: carrying its words",
        );
        assert_eq!(
            props["prop:name"],
            json!("Text"),
            "{name}: named, so the rail has something to show",
        );
        assert!(
            props["class"].as_str().is_some_and(|c| c.contains("text-")),
            "{name}: coloured, so the words are not the shade of the box behind them",
        );
    }
}

/// `resize_node` writes the size into the class string.
///
/// **Where the size actually lives.** A node's size is its class (0034), so
/// writing a width anywhere else would be a size the serialised JSX does not
/// carry, and the design would disagree with the code it exports.
#[test]
fn resize_node_writes_the_class_the_canvas_reads() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let node = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "flex flex-col w-[100px] h-[50px]" } }),
        )["node"]
            .as_u64()
            .expect("an id");

        call(
            &mut server,
            "resize_node",
            json!({ "node": node, "width": 320 }),
        );
        let class = call(&mut server, "get_node", json!({ "node": node }))["properties"]["class"]
            .as_str()
            .expect("a class")
            .to_owned();
        assert!(class.contains("w-[320px]"), "{name}: width set: {class}");
        assert!(
            class.contains("h-[50px]"),
            "{name}: the other axis is untouched: {class}",
        );
        assert!(
            class.contains("flex") && class.contains("flex-col"),
            "{name}: and the layout survives: {class}",
        );
        assert!(
            !class.contains("w-[100px]"),
            "{name}: the old width is gone, not merely shadowed: {class}",
        );
    }
}

/// `duplicate_node` copies the subtree, not just its root.
///
/// **A shallow copy is not a duplicate.** Copying one node and leaving its
/// children produces an empty box where the thing was.
#[test]
fn duplicate_node_copies_the_whole_subtree() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let parent = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "flex flex-col" } }),
        )["node"]
            .as_u64()
            .expect("an id");
        for _ in 0..2 {
            call(&mut server, "create_frame", json!({ "parent": parent }));
        }

        let made = call(&mut server, "duplicate_node", json!({ "node": parent }));
        let copy = made["node"].as_u64().expect("the copy's id");
        assert_ne!(copy, parent, "{name}: a new node");

        let shown = call(&mut server, "get_node", json!({ "node": copy }));
        assert_eq!(
            shown["children"].as_array().map(Vec::len),
            Some(2),
            "{name}: the copy brought its children: {shown}",
        );
        assert_eq!(
            shown["properties"]["class"],
            json!("flex flex-col"),
            "{name}: and its properties",
        );
    }
}

/// `group_nodes` wraps siblings, and refuses nodes from different parents.
///
/// **A group spanning parents moves nodes out of frames they were
/// deliberately put in**, which is a bigger edit than the one asked for.
#[test]
fn group_nodes_wraps_siblings_and_refuses_strangers() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let parent = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("an id");
        let a = call(&mut server, "create_frame", json!({ "parent": parent }))["node"]
            .as_u64()
            .expect("an id");
        let b = call(&mut server, "create_frame", json!({ "parent": parent }))["node"]
            .as_u64()
            .expect("an id");
        let deep = call(&mut server, "create_frame", json!({ "parent": a }))["node"]
            .as_u64()
            .expect("an id");

        let made = call(&mut server, "group_nodes", json!({ "nodes": [a, b] }));
        let group = made["node"].as_u64().expect("the group");
        let shown = call(&mut server, "get_node", json!({ "node": group }));
        assert_eq!(
            shown["children"].as_array().map(Vec::len),
            Some(2),
            "{name}: both siblings moved in: {shown}",
        );

        let refused = call_err(
            &mut server,
            "group_nodes",
            json!({ "nodes": [group, deep] }),
        );
        assert!(
            refused.to_string().contains("parent"),
            "{name}: grouping across parents is refused, saying why: {refused}",
        );
    }
}

/// A layer's name is a property, so `set_properties` renames it.
///
/// **Not a tool of its own.** A rename writes `name` like every other
/// property, and a second way to say the same thing is a second thing every
/// agent has to read before it can choose.
#[test]
fn set_properties_renames_a_layer() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let node = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "name": "Frame" } }),
        )["node"]
            .as_u64()
            .expect("a frame");

        call(
            &mut server,
            "set_properties",
            json!({ "node": node, "properties": { "name": "Checkout CTA" } }),
        );
        let after = call(&mut server, "get_node", json!({ "node": node }));
        assert_eq!(
            after["properties"]["name"],
            json!("Checkout CTA"),
            "{name}: {after}",
        );
    }
}

/// `find_nodes` matches names and text, and says when the cap bit.
#[test]
fn search_nodes_matches_and_admits_truncation() {
    for (name, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "prop:name": "Checkout button" } }),
        )["node"]
            .clone();
        call(
            &mut server,
            "create_text",
            json!({ "parent": frame, "text": "Press the button" }),
        );

        let found = call(&mut server, "search_nodes", json!({ "query": "BUTTON" }));
        assert_eq!(found["count"], json!(2), "{name}: name and text: {found}");
        assert_eq!(found["total"], json!(2), "{name}");

        // The cap is visible: limit 1 keeps total honest.
        let capped = call(
            &mut server,
            "search_nodes",
            json!({ "query": "button", "limit": 1 }),
        );
        assert_eq!(capped["count"], json!(1), "{name}");
        assert_eq!(
            capped["total"],
            json!(2),
            "{name}: a truncated result must say so",
        );
    }
}
