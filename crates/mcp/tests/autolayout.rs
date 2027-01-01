//! `convert_to_auto_layout`, exercised against both hosts.
//!
//! Runs the same suite on `MemoryHost` (desktop) and `LogHost` (Durable Object)
//! to verify D-020 parity.

use std::collections::BTreeMap;

use crdt::{Document, NodeId, Op};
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

fn call_err<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> (String, Value) {
    let response = server
        .handle(&request(
            1,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ))
        .expect("a call has a reply");
    let error = response.error.expect("expected a refusal");
    (error.message, error.data.expect("structured error data"))
}

fn create_abs_child<H: Host>(server: &mut Server<H>, parent: u64, name: &str, class: &str) -> u64 {
    call(
        server,
        "create_frame",
        json!({
            "parent": parent,
            "properties": {
                "tag": "div",
                "prop:name": name,
                "class": class,
            },
        }),
    )["node"]
        .as_u64()
        .expect("child node id")
}

/// Seed a clean horizontal row whose children are intentionally created out of
/// visual order so the test proves the converter reorders them.
fn seed_row<H: Host>(server: &mut Server<H>) -> (u64, [u64; 3]) {
    let frame = call(
        server,
        "create_frame",
        json!({
            "parent": 0,
            "properties": {
                "tag": "div",
                "prop:name": "Row",
                "class": "relative w-[400px] h-[100px]",
            },
        }),
    )["node"]
        .as_u64()
        .expect("frame id");
    // Created right, left, middle.
    let c = create_abs_child(
        server,
        frame,
        "C",
        "absolute left-[248px] top-[20px] w-[100px] h-[60px]",
    );
    let a = create_abs_child(
        server,
        frame,
        "A",
        "absolute left-[16px] top-[20px] w-[100px] h-[60px]",
    );
    let b = create_abs_child(
        server,
        frame,
        "B",
        "absolute left-[132px] top-[20px] w-[100px] h-[60px]",
    );
    (frame, [a, b, c])
}

/// Seed a 2x2 banded grid inside an absolute frame.
fn seed_grid<H: Host>(server: &mut Server<H>) -> (u64, [u64; 4]) {
    let frame = call(
        server,
        "create_frame",
        json!({
            "parent": 0,
            "properties": {
                "tag": "div",
                "prop:name": "Grid",
                "class": "relative w-[300px] h-[200px]",
            },
        }),
    )["node"]
        .as_u64()
        .expect("frame id");
    let c1 = create_abs_child(
        server,
        frame,
        "R1C1",
        "absolute left-[16px] top-[16px] w-[120px] h-[72px]",
    );
    let c2 = create_abs_child(
        server,
        frame,
        "R1C2",
        "absolute left-[152px] top-[16px] w-[120px] h-[72px]",
    );
    let c3 = create_abs_child(
        server,
        frame,
        "R2C1",
        "absolute left-[16px] top-[104px] w-[120px] h-[72px]",
    );
    let c4 = create_abs_child(
        server,
        frame,
        "R2C2",
        "absolute left-[152px] top-[104px] w-[120px] h-[72px]",
    );
    (frame, [c1, c2, c3, c4])
}

fn assert_strict_sibling_indices(doc: &Document, label: &str) {
    let mut parents = vec![0];
    parents.extend(doc.nodes());
    let mut checked = 0usize;
    for parent in parents {
        let children = doc.children(parent);
        if children.len() < 2 {
            continue;
        }
        let indices: Vec<_> = children
            .iter()
            .map(|child| {
                doc.placement(*child)
                    .map(|(_, idx)| idx)
                    .expect("child has placement")
            })
            .collect();
        for pair in indices.windows(2) {
            assert!(
                pair[0] < pair[1],
                "{label}: parent {parent} has non-increasing sibling indices: {indices:?}"
            );
        }
        checked += 1;
    }
    assert!(checked > 0, "{label}: expected multi-child parents");
}

#[test]
fn converts_a_clean_row_and_orders_children_left_to_right() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (frame, [a, b, c]) = seed_row(&mut server);

        let result = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame }),
        );
        assert_eq!(result["node"], json!(frame), "{label}");
        assert_eq!(result["wrappers"], json!(0), "{label}");
        assert!(
            result["drift"].as_f64().expect("drift") <= 2.0,
            "{label}: {result}"
        );

        let shown = call(&mut server, "get_node", json!({ "node": frame }));
        let class = shown["properties"]["class"].as_str().expect("class");
        assert!(class.contains("flex"), "{label}: {class}");
        assert!(class.contains("flex-row"), "{label}: {class}");

        let children: Vec<u64> = shown["children"]
            .as_array()
            .expect("children")
            .iter()
            .map(|v| v.as_u64().expect("id"))
            .collect();
        assert_eq!(children, vec![a, b, c], "{label}: ordered left-to-right");

        for id in [a, b, c] {
            let child_class =
                call(&mut server, "get_node", json!({ "node": id }))["properties"]["class"]
                    .as_str()
                    .expect("child class")
                    .to_owned();
            assert!(!child_class.contains("absolute"), "{label}: {child_class}");
            assert!(!child_class.contains("left-"), "{label}: {child_class}");
            assert!(!child_class.contains("top-"), "{label}: {child_class}");
        }

        assert_strict_sibling_indices(server.host().document(), label);
    }
}

#[test]
fn converts_a_banded_grid_and_keeps_sibling_indices_strictly_ordered() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (frame, [c1, c2, c3, c4]) = seed_grid(&mut server);

        let result = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame }),
        );
        let wrappers = result["wrappers"].as_u64().expect("wrappers");
        assert!(wrappers >= 2, "{label}: expected row wrappers: {result}");

        let doc = server.host().document();
        let top_children = doc.children(frame);
        assert_eq!(top_children.len(), wrappers as usize, "{label}");
        let mut moved = Vec::new();
        for wrapper in top_children {
            let wclass = doc.get(wrapper, "class").unwrap_or_default();
            assert!(wclass.contains("flex"), "{label}: {wclass}");
            assert!(wclass.contains("flex-row"), "{label}: {wclass}");
            moved.extend(doc.children(wrapper));
        }
        assert_eq!(moved, vec![c1, c2, c3, c4], "{label}");
        for id in [c1, c2, c3, c4] {
            let child_class = doc.get(id, "class").unwrap_or_default();
            assert!(!child_class.contains("absolute"), "{label}: {child_class}");
        }

        assert_strict_sibling_indices(doc, label);
    }
}

#[test]
fn refuses_empty_mixed_and_overlapping_frames_with_clear_reasons() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);

        let empty = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "relative w-[200px] h-[100px]" } }),
        )["node"]
            .as_u64()
            .expect("empty");
        let (msg, data) = call_err(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": empty }),
        );
        assert_eq!(data["reason"], json!("badParameter"), "{label}");
        assert!(msg.contains("no children"), "{label}: {msg}");

        let mixed = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "relative w-[200px] h-[100px]" } }),
        )["node"]
            .as_u64()
            .expect("mixed");
        create_abs_child(
            &mut server,
            mixed,
            "Abs",
            "absolute left-[0px] top-[0px] w-[60px] h-[40px]",
        );
        create_abs_child(&mut server, mixed, "Flow", "w-[60px] h-[40px]");
        let (msg, data) = call_err(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": mixed }),
        );
        assert_eq!(data["reason"], json!("badParameter"), "{label}");
        assert!(msg.contains("already in flow"), "{label}: {msg}");

        let overlap = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": { "class": "relative w-[200px] h-[200px]" } }),
        )["node"]
            .as_u64()
            .expect("overlap");
        create_abs_child(
            &mut server,
            overlap,
            "One",
            "absolute left-[10px] top-[10px] w-[100px] h-[100px]",
        );
        create_abs_child(
            &mut server,
            overlap,
            "Two",
            "absolute left-[30px] top-[30px] w-[100px] h-[100px]",
        );
        let (msg, data) = call_err(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": overlap }),
        );
        assert_eq!(data["reason"], json!("badParameter"), "{label}");
        assert!(msg.contains("overlap"), "{label}: {msg}");
    }
}

#[test]
fn apply_false_and_dry_run_leave_the_document_and_hosts_untouched() {
    // MemoryHost: verify zero ops handed to the host.
    {
        let mut server = Server::new(MemoryHost::new(1));
        let (frame, _) = seed_grid(&mut server);
        server.host_mut().applied.clear();
        let before = call(&mut server, "get_document", json!({}));

        let plan = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame, "apply": false }),
        );
        assert_eq!(plan["node"], json!(frame));
        assert!(plan["wrappers"].as_u64().unwrap() >= 2);
        assert!(plan.get("changes").is_none(), "apply: false is a read");
        assert_eq!(before, call(&mut server, "get_document", json!({})));
        assert!(server.host().applied.is_empty());

        let preview = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame, "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true));
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "dryRun returns diff changes"
        );
        assert_eq!(before, call(&mut server, "get_document", json!({})));
        assert!(server.host().applied.is_empty());
    }

    // LogHost: verify nothing staged to persist.
    {
        let mut server = Server::new(LogHost::replay(&[], 1));
        let (frame, _) = seed_grid(&mut server);
        let _ = server.host_mut().take_pending();
        let before = call(&mut server, "get_document", json!({}));

        let plan = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame, "apply": false }),
        );
        assert_eq!(plan["node"], json!(frame));
        assert!(plan["wrappers"].as_u64().unwrap() >= 2);
        assert_eq!(before, call(&mut server, "get_document", json!({})));
        assert!(!server.host().is_dirty());

        let preview = call(
            &mut server,
            "convert_to_auto_layout",
            json!({ "node": frame, "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true));
        assert!(preview["changes"].as_array().is_some_and(|c| !c.is_empty()));
        assert_eq!(before, call(&mut server, "get_document", json!({})));
        assert!(!server.host().is_dirty());
    }
}

#[test]
fn conversion_ops_support_one_step_undo() {
    let mut mem = Server::new(MemoryHost::new(7));
    let (frame, children) = seed_grid(&mut mem);
    let before_doc = mem.host().document().clone();
    let prev_classes: BTreeMap<NodeId, String> = core::iter::once(frame)
        .chain(children)
        .map(|id| {
            (
                id,
                before_doc.get(id, "class").unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let prev_placements: BTreeMap<NodeId, _> = children
        .iter()
        .map(|id| (*id, before_doc.placement(*id).expect("placement")))
        .collect();
    mem.host_mut().applied.clear();

    call(&mut mem, "convert_to_auto_layout", json!({ "node": frame }));
    let ops = mem.host().applied.clone();
    assert!(!ops.is_empty());
    assert!(ops.iter().all(|op| op.stamp().actor == 7));
    for pair in ops.windows(2) {
        assert!(pair[0].stamp().lamport <= pair[1].stamp().lamport);
    }

    // Build a single undo batch from the pre-conversion snapshot and verify
    // applying it restores the exact prior parents, order, and classes.
    let mut undo_doc = mem.host().document().clone();
    let mut inserted_wrappers = Vec::new();
    for op in &ops {
        if let Op::InsertNode { node, .. } = op {
            inserted_wrappers.push(*node);
        }
    }
    assert!(!inserted_wrappers.is_empty());

    let mut lamport = mem.host_mut().next_lamport();
    let mut next_stamp = || {
        lamport += 1;
        crdt::Stamp::new(lamport, 7)
    };
    for (id, (parent, index)) in &prev_placements {
        undo_doc.apply(&Op::MoveNode {
            node: *id,
            parent: *parent,
            index: index.clone(),
            stamp: next_stamp(),
        });
    }
    for (id, class) in &prev_classes {
        undo_doc.apply(&Op::SetProperty {
            node: *id,
            key: "class".to_owned(),
            value: class.clone(),
            stamp: next_stamp(),
        });
    }
    for wrapper in inserted_wrappers {
        undo_doc.apply(&Op::RemoveNode {
            node: wrapper,
            stamp: next_stamp(),
        });
    }

    assert_eq!(undo_doc.children(frame), before_doc.children(frame));
    for (id, class) in &prev_classes {
        assert_eq!(undo_doc.get(*id, "class"), Some(class.as_str()));
    }

    // LogHost also stages the full conversion in one pending batch.
    let mut log = Server::new(LogHost::replay(&[], 7));
    let (log_frame, _) = seed_grid(&mut log);
    let _ = log.host_mut().take_pending();
    call(
        &mut log,
        "convert_to_auto_layout",
        json!({ "node": log_frame }),
    );
    let pending = log.host_mut().take_pending();
    assert_eq!(pending.len(), ops.len());
    assert!(pending.iter().all(|op| op.stamp().actor == 7));
}
