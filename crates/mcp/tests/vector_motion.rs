//! Vector path, Boolean, and keyframe motion MCP tools over both hosts (Wave 2, D-020 / D-104).
//!
//! Runs every assertion identically against `MemoryHost` (desktop) and
//! `LogHost` (Durable Object replay) and checks byte-identical responses
//! across both transports.

use mcp::{Host, LogHost, MemoryHost, Request, Response, Server};
use motion::MotionClip;
use serde_json::{Value, json};
use vector::{HandleMode, LineCap, StrokeStyle, VectorPath};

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

fn send<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Response {
    server
        .handle(&Request {
            jsonrpc: "2.0".to_owned(),
            id: Some(json!(1)),
            method: "tools/call".to_owned(),
            params: Some(json!({ "name": name, "arguments": args })),
        })
        .expect("a call has a reply")
}

fn call<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
    let response = send(server, name, args);
    assert!(
        response.error.is_none(),
        "{name} failed: {:?}",
        response.error
    );
    response.result.expect("a result")["structuredContent"].clone()
}

fn call_err<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
    let response = send(server, name, args);
    let err = response.error.expect("expected tool refusal");
    err.data.expect("refusal carries structured data")
}

#[test]
fn create_and_edit_vector_paths_with_outline_stroke_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let parent = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("parent id");

        // Create built-in star shape with fill class and stroke style.
        let star = call(
            &mut server,
            "create_vector_path",
            json!({
                "parent": parent,
                "name": "Badge Star",
                "shape": "star",
                "width": 100,
                "height": 100,
                "sides": 5,
                "fill_class": "bg-[#3B82F6]",
                "stroke_width": 4,
                "cap": "round",
                "join": "miter",
                "dash": [6, 3],
                "end_arrow": "triangle"
            }),
        );
        let star_id = star["node"].as_u64().expect("star id");
        assert_eq!(star["name"], json!("Badge Star"), "{label}");
        assert_eq!(star["anchor_count"], json!(10), "{label}");
        assert!(
            star["svg_d"].as_str().is_some_and(|d| d.starts_with('M')),
            "{label}"
        );
        assert!(star["bounds"].is_array(), "{label}");
        assert!(star["version"].as_u64().is_some_and(|v| v > 0), "{label}");

        let star_node = call(&mut server, "get_node", json!({ "node": star_id }));
        let raw_stroke = star_node["properties"]["prop:stroke-style"]
            .as_str()
            .expect("stroke stored");
        let parsed_stroke = StrokeStyle::decode(raw_stroke).expect("decode stroke");
        assert_eq!(parsed_stroke.width, 4.0, "{label}");
        assert_eq!(parsed_stroke.cap, LineCap::Round, "{label}");
        assert_eq!(parsed_stroke.dash, vec![6.0, 3.0], "{label}");

        // Create vector path directly from SVG d string.
        let line = call(
            &mut server,
            "create_vector_path",
            json!({
                "parent": parent,
                "name": "Connector",
                "svg_d": "M0 0 L100 0",
                "stroke_width": 10,
                "cap": "butt"
            }),
        );
        let line_id = line["node"].as_u64().expect("line id");
        assert_eq!(line["anchor_count"], json!(2), "{label}");

        // Move anchor + toggle smooth on a square path.
        let sq = call(
            &mut server,
            "create_vector_path",
            json!({
                "parent": parent,
                "shape": "rect",
                "width": 80,
                "height": 80
            }),
        );
        let sq_id = sq["node"].as_u64().expect("sq id");
        let moved = call(
            &mut server,
            "edit_vector_path",
            json!({
                "node": sq_id,
                "move_anchor": { "subpath": 0, "index": 1, "x": 120, "y": 0 },
                "toggle_smooth": { "subpath": 0, "index": 0 },
                "stroke_style": { "width": 3, "cap": "square" }
            }),
        );
        assert_eq!(moved["node"], json!(sq_id), "{label}");
        assert_eq!(moved["anchor_count"], json!(4), "{label}");
        assert_eq!(moved["cleared"], json!(false), "{label}");

        let sq_raw =
            call(&mut server, "get_node", json!({ "node": sq_id }))["properties"]["prop:path"]
                .as_str()
                .expect("path stored")
                .to_owned();
        let sq_path = VectorPath::decode(&sq_raw).expect("decode path");
        assert_eq!(sq_path.subpaths[0].anchors[1].pos, [120.0, 0.0], "{label}");
        assert_eq!(
            sq_path.subpaths[0].anchors[0].mode,
            HandleMode::Mirrored,
            "{label}"
        );

        // Outline stroke converts the open 100px line (width 10) into a closed filled path.
        let outlined = call(
            &mut server,
            "edit_vector_path",
            json!({ "node": line_id, "outline_stroke": true }),
        );
        assert_eq!(outlined["cleared"], json!(false), "{label}");
        assert!(
            outlined["anchor_count"].as_u64().is_some_and(|n| n >= 4),
            "{label}"
        );
        let outlined_raw = call(&mut server, "get_node", json!({ "node": line_id }))["properties"]
            ["prop:path"]
            .as_str()
            .expect("outlined path stored")
            .to_owned();
        let outlined_path = VectorPath::decode(&outlined_raw).expect("decode outlined");
        assert!(outlined_path.subpaths[0].closed, "{label}");
        let outlined_area = vector::tessellate_fill(&outlined_path, 0.25).area();
        assert!(
            (outlined_area - 1000.0).abs() < 5.0,
            "{label}: outlined area={outlined_area}"
        );

        // Clear removes the path cleanly.
        let cleared = call(
            &mut server,
            "edit_vector_path",
            json!({ "node": sq_id, "clear": true }),
        );
        assert_eq!(cleared["cleared"], json!(true), "{label}");
        assert_eq!(cleared["anchor_count"], json!(0), "{label}");
        assert_eq!(
            call(&mut server, "get_node", json!({ "node": sq_id }))["properties"]["prop:path"],
            json!(""),
            "{label}"
        );

        // Error paths: invalid SVG d, out-of-bounds anchor, both shape and svg_d.
        let bad_svg = call_err(
            &mut server,
            "create_vector_path",
            json!({ "svg_d": "Z invalid" }),
        );
        assert_eq!(bad_svg["reason"], json!("badParameter"), "{label}");

        let both = call_err(
            &mut server,
            "create_vector_path",
            json!({ "shape": "rect", "svg_d": "M0 0 L10 10" }),
        );
        assert_eq!(both["reason"], json!("badParameter"), "{label}");

        let oob = call_err(
            &mut server,
            "edit_vector_path",
            json!({ "node": star_id, "move_anchor": { "subpath": 9, "index": 0, "x": 1, "y": 1 } }),
        );
        assert_eq!(oob["reason"], json!("badParameter"), "{label}");

        snapshots.push(json!({
            "star": star,
            "line": line,
            "moved": moved,
            "outlined": outlined,
            "cleared": cleared,
        }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}

#[test]
fn boolean_op_subtract_and_keep_inputs_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);

        // Square A: [0..100]^2 (area 10000), Square B: [50..150]^2 (overlap 2500).
        let a = call(
            &mut server,
            "create_vector_path",
            json!({ "name": "Base", "shape": "rect", "width": 100, "height": 100 }),
        )["node"]
            .as_u64()
            .expect("node a");
        let b = call(
            &mut server,
            "create_vector_path",
            json!({ "name": "Cutout", "svg_d": "M50 50 L150 50 L150 150 L50 150 Z" }),
        )["node"]
            .as_u64()
            .expect("node b");

        // Non-destructive intersect keeps both inputs and creates a new node (area 2500).
        let inter = call(
            &mut server,
            "boolean_op",
            json!({ "a": a, "b": b, "op": "intersect", "keep_inputs": true }),
        );
        let inter_node = inter["node"].as_u64().expect("inter node");
        assert_ne!(inter_node, a, "{label}");
        assert_ne!(inter_node, b, "{label}");
        assert_eq!(inter["op"], json!("intersect"), "{label}");
        assert_eq!(inter["deleted_b"], json!(false), "{label}");
        let inter_area = inter["area"].as_f64().expect("inter area");
        assert!((inter_area - 2500.0).abs() < 5.0, "{label}: {inter_area}");

        // Destructive subtract reduces A's area from 10000 to 7500 and deletes B.
        let sub = call(
            &mut server,
            "boolean_op",
            json!({ "a": a, "b": b, "op": "subtract" }),
        );
        assert_eq!(sub["node"], json!(a), "{label}");
        assert_eq!(sub["op"], json!("subtract"), "{label}");
        assert_eq!(sub["deleted_b"], json!(true), "{label}");
        let sub_area = sub["area"].as_f64().expect("sub area");
        assert!(
            sub_area < 10000.0 && (sub_area - 7500.0).abs() < 5.0,
            "{label}: expected ~7500, got {sub_area}"
        );
        assert!(
            sub["svg_d"].as_str().is_some_and(|d| d.starts_with('M')),
            "{label}"
        );

        // Node B is removed.
        let b_gone = call_err(&mut server, "get_node", json!({ "node": b }));
        assert_eq!(b_gone["reason"], json!("nodeRemoved"), "{label}");

        // Error paths: same node id, non-vector node, bad op.
        let plain = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("plain");
        let same_err = call_err(
            &mut server,
            "boolean_op",
            json!({ "a": a, "b": a, "op": "union" }),
        );
        assert_eq!(same_err["reason"], json!("badParameter"), "{label}");

        let no_path_err = call_err(
            &mut server,
            "boolean_op",
            json!({ "a": a, "b": plain, "op": "union" }),
        );
        assert_eq!(no_path_err["reason"], json!("badParameter"), "{label}");

        let bad_op_err = call_err(
            &mut server,
            "boolean_op",
            json!({ "a": a, "b": inter_node, "op": "xor_invalid" }),
        );
        assert_eq!(bad_op_err["reason"], json!("badParameter"), "{label}");

        snapshots.push(json!({ "inter": inter, "sub": sub }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}

#[test]
fn set_keyframes_and_preview_motion_frame_with_exports_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let card = call(
            &mut server,
            "create_frame",
            json!({
                "parent": 0,
                "properties": { "prop:name": "Hero Card", "class": "w-[320px] h-[200px]" }
            }),
        )["node"]
            .as_u64()
            .expect("card id");

        // Before motion is attached, preview reports has_motion=false and identity pose.
        let empty_preview = call(
            &mut server,
            "preview_motion_frame",
            json!({ "node": card, "time_ms": 0 }),
        );
        assert_eq!(empty_preview["has_motion"], json!(false), "{label}");
        assert_eq!(empty_preview["pose"]["scale"], json!(1.0), "{label}");
        assert!(empty_preview.get("code").is_none(), "{label}");

        // Apply fade_up preset + custom linear rotation keyframes.
        let applied = call(
            &mut server,
            "set_keyframes",
            json!({
                "node": card,
                "preset": "fade_up",
                "keyframes": [
                    { "prop": "rotation", "time_ms": 0, "value": 0.0, "easing": "linear" },
                    { "prop": "rotation", "time_ms": 600, "value": 90.0, "easing": "linear" }
                ]
            }),
        );
        assert_eq!(applied["node"], json!(card), "{label}");
        assert_eq!(applied["name"], json!("Fade Up"), "{label}");
        assert_eq!(applied["duration_ms"], json!(600), "{label}");
        assert_eq!(applied["track_count"], json!(3), "{label}");
        assert_eq!(applied["keyframe_count"], json!(6), "{label}");
        assert_eq!(applied["cleared"], json!(false), "{label}");
        assert!(
            applied["version"].as_u64().is_some_and(|v| v > 0),
            "{label}"
        );

        // Verify stored clip decodes cleanly.
        let raw_motion =
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:motion"]
                .as_str()
                .expect("prop:motion stored")
                .to_owned();
        let decoded = MotionClip::decode(&raw_motion).expect("decode clip");
        assert_eq!(decoded.tracks.len(), 3, "{label}");

        // Preview at 0ms, 300ms, 600ms with CSS, Framer Motion, and SwiftUI exports.
        let p0 = call(
            &mut server,
            "preview_motion_frame",
            json!({ "node": card, "time_ms": 0, "export_target": "css" }),
        );
        assert_eq!(p0["has_motion"], json!(true), "{label}");
        assert!(
            (p0["pose"]["dy"].as_f64().unwrap() - 24.0).abs() < 1e-4,
            "{label}"
        );
        assert_eq!(p0["pose"]["opacity"], json!(0.0), "{label}");
        assert!(
            (p0["pose"]["rotation_deg"].as_f64().unwrap()).abs() < 1e-4,
            "{label}"
        );
        assert!(
            p0["code"]
                .as_str()
                .is_some_and(|c| c.contains("@keyframes hero-card")),
            "{label}"
        );

        let p300 = call(
            &mut server,
            "preview_motion_frame",
            json!({ "node": card, "time_ms": 300, "export_target": "framer" }),
        );
        assert!(
            (p300["pose"]["rotation_deg"].as_f64().unwrap() - 45.0).abs() < 1e-3,
            "{label}"
        );
        assert!(
            p300["code"]
                .as_str()
                .is_some_and(|c| c.contains("<motion.div")),
            "{label}"
        );

        let p600 = call(
            &mut server,
            "preview_motion_frame",
            json!({ "node": card, "time_ms": 600, "export_target": "swiftui" }),
        );
        assert!(p600["pose"]["dy"].as_f64().unwrap().abs() < 1e-4, "{label}");
        assert_eq!(p600["pose"]["opacity"], json!(1.0), "{label}");
        assert!(
            (p600["pose"]["rotation_deg"].as_f64().unwrap() - 90.0).abs() < 1e-3,
            "{label}"
        );
        assert!(
            p600["code"]
                .as_str()
                .is_some_and(|c| c.contains("HeroCard()")),
            "{label}"
        );

        // Remove one keyframe and verify counts drop by 1.
        let pruned = call(
            &mut server,
            "set_keyframes",
            json!({
                "node": card,
                "remove_keyframe": { "prop": "rotation", "time_ms": 600 }
            }),
        );
        assert_eq!(pruned["keyframe_count"], json!(5), "{label}");

        // Clear removes the motion clip completely.
        let cleared = call(
            &mut server,
            "set_keyframes",
            json!({ "node": card, "clear": true }),
        );
        assert_eq!(cleared["cleared"], json!(true), "{label}");
        assert_eq!(cleared["track_count"], json!(0), "{label}");

        // Error paths: unknown preset, bad prop, bad export target, missing time_ms.
        let bad_preset = call_err(
            &mut server,
            "set_keyframes",
            json!({ "node": card, "preset": "nonexistent_preset" }),
        );
        assert_eq!(bad_preset["reason"], json!("badParameter"), "{label}");

        let bad_prop = call_err(
            &mut server,
            "set_keyframes",
            json!({
                "node": card,
                "keyframes": [{ "prop": "z_index_fake", "time_ms": 0, "value": 1.0 }]
            }),
        );
        assert_eq!(bad_prop["reason"], json!("badParameter"), "{label}");

        let bad_target = call_err(
            &mut server,
            "preview_motion_frame",
            json!({ "node": card, "time_ms": 100, "export_target": "unity" }),
        );
        assert_eq!(bad_target["reason"], json!("badParameter"), "{label}");

        let missing_time = call_err(&mut server, "preview_motion_frame", json!({ "node": card }));
        assert_eq!(missing_time["reason"], json!("missingParameter"), "{label}");

        snapshots.push(json!({
            "empty_preview": empty_preview,
            "applied": applied,
            "p0": p0,
            "p300": p300,
            "p600": p600,
            "pruned": pruned,
            "cleared": cleared,
        }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}
