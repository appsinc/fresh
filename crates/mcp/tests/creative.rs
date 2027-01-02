//! Creative Wave 1 MCP tools over both hosts (D-020 / D-104).
//!
//! Runs every assertion identically against `MemoryHost` (desktop) and
//! `LogHost` (Durable Object replay) and checks byte-identical responses
//! across both transports.

use mcp::{Host, LogHost, MemoryHost, Request, Response, Server};
use photo::PhotoGrade;
use serde_json::{Value, json};
use shaders::ShaderSpec;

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

fn seed_hero(server: &mut Server<Box<dyn Host>>) -> u64 {
    let card = call(
        server,
        "create_frame",
        json!({
            "parent": 0,
            "properties": {
                "tag": "section",
                "prop:name": "Hero Card",
                "class": "flex flex-col gap-4 p-6 bg-[#1E293B] text-[#F8FAFC] rounded-xl w-[360px]"
            }
        }),
    )["node"]
        .as_u64()
        .expect("card id");
    call(
        server,
        "create_text",
        json!({
            "parent": card,
            "text": "Fresh Creative Studio",
            "properties": { "prop:name": "Title", "class": "text-2xl font-bold text-[#FFFFFF]" }
        }),
    );
    card
}

#[test]
fn shader_presets_set_custom_wgsl_errors_and_clear_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let card = seed_hero(&mut server);

        let listed = call(&mut server, "list_shader_presets", json!({}));
        assert_eq!(listed["count"], json!(12), "{label}");
        assert_eq!(listed["total"], json!(12), "{label}");
        let presets = listed["presets"].as_array().expect("presets array");
        assert_eq!(presets[0]["id"], json!("mesh_gradient"), "{label}");
        assert_eq!(presets[0]["gpu_id"], json!(1), "{label}");
        assert!(presets[0]["params"].is_array(), "{label}");

        // Preset + param overrides (color array + scalar float).
        let applied = call(
            &mut server,
            "set_shader",
            json!({
                "node": card,
                "preset": "mesh_gradient",
                "animated": false,
                "speed": 1.5,
                "params": {
                    "color1": [0.1, 0.2, 0.3, 1.0],
                    "swirl": 1.25
                }
            }),
        );
        assert_eq!(applied["node"], json!(card), "{label}");
        assert_eq!(applied["preset"], json!("mesh_gradient"), "{label}");
        assert_eq!(applied["cleared"], json!(false), "{label}");
        assert!(
            applied["version"].as_u64().is_some_and(|v| v > 0),
            "{label}"
        );

        let raw =
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:shader"]
                .as_str()
                .expect("prop:shader stored")
                .to_owned();
        let decoded = ShaderSpec::decode(&raw).expect("valid ShaderSpec");
        assert_eq!(decoded.preset, "mesh_gradient", "{label}");
        assert!(!decoded.animated, "{label}");
        assert!((decoded.speed - 1.5).abs() < 1e-5, "{label}");
        assert_eq!(
            decoded.get_param("color1").expect("color1").value,
            [0.1, 0.2, 0.3, 1.0],
            "{label}"
        );
        assert_eq!(
            decoded.get_param("swirl").expect("swirl").value,
            [1.25, 0.0, 0.0, 0.0],
            "{label}"
        );

        // Custom WGSL with @param pragmas including bool override.
        let wgsl = r#"
// @param tint color #ff3366 Primary Tint
// @param gain float 1.0 0.0 4.0 Gain
// @param invert bool false Invert
@fragment
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    return vec4<f32>(p[0].rgb * p[1].x, 1.0);
}
"#;
        let custom = call(
            &mut server,
            "set_shader",
            json!({
                "node": card,
                "custom_wgsl": wgsl,
                "params": { "gain": 2.5, "invert": true }
            }),
        );
        assert_eq!(custom["preset"], json!("custom"), "{label}");
        assert_eq!(custom["cleared"], json!(false), "{label}");

        let raw_custom =
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:shader"]
                .as_str()
                .expect("custom shader stored")
                .to_owned();
        let dec_custom = ShaderSpec::decode(&raw_custom).expect("decode custom");
        assert_eq!(dec_custom.preset, "custom", "{label}");
        assert_eq!(
            dec_custom.get_param("gain").unwrap().value[0],
            2.5,
            "{label}"
        );
        assert_eq!(
            dec_custom.get_param("invert").unwrap().value[0],
            1.0,
            "{label}"
        );

        // Invalid WGSL is refused cleanly.
        let bad_wgsl = call_err(
            &mut server,
            "set_shader",
            json!({ "node": card, "custom_wgsl": "fn shade() { loop { break; } }" }),
        );
        assert_eq!(bad_wgsl["reason"], json!("badParameter"), "{label}");
        assert_eq!(bad_wgsl["parameter"], json!("custom_wgsl"), "{label}");

        // Unknown preset and unknown param are refused.
        let bad_preset = call_err(
            &mut server,
            "set_shader",
            json!({ "node": card, "preset": "does_not_exist" }),
        );
        assert_eq!(bad_preset["reason"], json!("badParameter"), "{label}");

        let bad_param = call_err(
            &mut server,
            "set_shader",
            json!({ "node": card, "preset": "aurora", "params": { "bogus": 1.0 } }),
        );
        assert_eq!(bad_param["reason"], json!("badParameter"), "{label}");

        // Clear removes the shader.
        let cleared = call(
            &mut server,
            "set_shader",
            json!({ "node": card, "clear": true }),
        );
        assert_eq!(cleared["preset"], Value::Null, "{label}");
        assert_eq!(cleared["cleared"], json!(true), "{label}");
        assert_eq!(
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:shader"],
            json!(""),
            "{label}"
        );

        snapshots.push(json!({
            "listed": listed,
            "applied": applied,
            "custom": custom,
            "cleared": cleared,
        }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}

#[test]
fn photo_presets_partial_overrides_and_reset_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let card = seed_hero(&mut server);

        let listed = call(&mut server, "list_photo_presets", json!({}));
        assert_eq!(listed["count"], json!(8), "{label}");
        assert_eq!(listed["total"], json!(8), "{label}");
        assert_eq!(listed["presets"][0]["id"], json!("neutral"), "{label}");
        assert_eq!(listed["presets"][1]["id"], json!("portra_400"), "{label}");

        let applied_preset = call(
            &mut server,
            "set_photo_grade",
            json!({ "node": card, "preset": "portra_400" }),
        );
        assert_eq!(applied_preset["node"], json!(card), "{label}");
        assert_eq!(applied_preset["preset"], json!("portra_400"), "{label}");
        assert_eq!(applied_preset["is_identity"], json!(false), "{label}");
        assert!(
            applied_preset["version"].as_u64().is_some_and(|v| v > 0),
            "{label}"
        );

        // Partial slider override merges over the stored portra_400 grade and clamps.
        let tweaked = call(
            &mut server,
            "set_photo_grade",
            json!({
                "node": card,
                "exposure": 99.0,
                "contrast": 24.0,
                "before_after": 0.5,
                "crop": { "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.8, "angle_deg": 0.0, "aspect": "free" }
            }),
        );
        assert_eq!(tweaked["preset"], json!("portra_400"), "{label}");
        assert_eq!(tweaked["is_identity"], json!(false), "{label}");

        let stored =
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:photo"]
                .as_str()
                .expect("prop:photo stored")
                .to_owned();
        let decoded = PhotoGrade::decode(&stored).expect("valid PhotoGrade");
        assert_eq!(decoded.preset.as_deref(), Some("portra_400"), "{label}");
        assert_eq!(decoded.exposure, 5.0, "{label}: clamped to +5.0 EV");
        assert_eq!(decoded.contrast, 24.0, "{label}");
        // Untouched portra_400 fields survived the partial merge.
        assert_eq!(decoded.temperature, 14.0, "{label}");
        assert_eq!(decoded.before_after, Some(0.5), "{label}");
        assert!(decoded.crop.is_some(), "{label}");

        // Unknown preset fails cleanly.
        let bad = call_err(
            &mut server,
            "set_photo_grade",
            json!({ "node": card, "preset": "unknown_film" }),
        );
        assert_eq!(bad["reason"], json!("badParameter"), "{label}");

        // Reset clears prop:photo.
        let reset = call(&mut server, "reset_photo_grade", json!({ "node": card }));
        assert_eq!(reset["node"], json!(card), "{label}");
        assert_eq!(reset["cleared"], json!(true), "{label}");
        assert!(reset["version"].as_u64().is_some_and(|v| v > 0), "{label}");
        assert_eq!(
            call(&mut server, "get_node", json!({ "node": card }))["properties"]["prop:photo"],
            json!(""),
            "{label}"
        );

        snapshots.push(json!({
            "listed": listed,
            "applied_preset": applied_preset,
            "tweaked": tweaked,
            "reset": reset,
        }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}

#[test]
fn export_code_emits_all_six_targets_with_box_model_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let card = seed_hero(&mut server);
        call(
            &mut server,
            "set_shader",
            json!({ "node": card, "preset": "aurora" }),
        );

        let targets = [
            ("react_tailwind", "tsx"),
            ("html_css", "html"),
            ("html_tailwind", "html"),
            ("swiftui", "swift"),
            ("tokens_dtcg", "json"),
            ("wgsl", "wgsl"),
        ];

        let mut results = Vec::new();
        for (target, expected_lang) in targets {
            let out = call(
                &mut server,
                "export_code",
                json!({
                    "node": card,
                    "target": target,
                    "component_name": "HeroBanner"
                }),
            );
            assert_eq!(out["target"], json!(target), "{label}: {target}");
            assert_eq!(out["language"], json!(expected_lang), "{label}: {target}");
            assert_eq!(out["truncated"], json!(false), "{label}: {target}");
            assert!(
                out["line_count"].as_u64().is_some_and(|n| n > 0),
                "{label}: {target}"
            );
            assert!(
                out["code"].as_str().is_some_and(|c| !c.trim().is_empty()),
                "{label}: {target}"
            );
            assert_eq!(out["box_model"]["display"], json!("flex"), "{label}");
            assert_eq!(out["box_model"]["gap"], json!(16.0), "{label}");
            if target == "react_tailwind" {
                assert!(
                    out["code"]
                        .as_str()
                        .unwrap()
                        .contains("export function HeroBanner()"),
                    "{label}"
                );
            }
            results.push(out);
        }

        // Truncation budget is reported honestly.
        let tiny = call(
            &mut server,
            "export_code",
            json!({ "node": card, "target": "html_css", "max_bytes": 64 }),
        );
        assert_eq!(tiny["truncated"], json!(true), "{label}");

        // Bad target is refused.
        let err = call_err(
            &mut server,
            "export_code",
            json!({ "node": card, "target": "cobol" }),
        );
        assert_eq!(err["reason"], json!("badParameter"), "{label}");

        snapshots.push(json!({ "results": results, "tiny": tiny }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}

#[test]
fn import_html_snippet_creates_readable_ordered_nodes_on_both_hosts() {
    let mut snapshots: Vec<Value> = Vec::new();

    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let parent = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("parent id");

        let html = r#"
            <style>
                .badge { display: flex; gap: 8px; unknown-prop: magic; }
            </style>
            <div class="badge p-4" data-name="Promo">
                <h2 class="text-xl font-bold">Launch</h2>
                <p style="color: #94a3b8">Now live</p>
            </div>
        "#;

        let imported = call(
            &mut server,
            "import_html_snippet",
            json!({ "parent": parent, "html": html }),
        );
        assert_eq!(imported["parent"], json!(parent), "{label}");
        assert_eq!(imported["count"], json!(3), "{label}");
        let ids: Vec<u64> = imported["created_ids"]
            .as_array()
            .expect("created_ids")
            .iter()
            .map(|v| v.as_u64().expect("id"))
            .collect();
        assert_eq!(ids.len(), 3, "{label}");
        assert!(
            imported["warnings"]
                .as_array()
                .is_some_and(|w| !w.is_empty()),
            "{label}: unmapped CSS produces warning"
        );
        assert!(
            imported["version"].as_u64().is_some_and(|v| v > 0),
            "{label}"
        );

        let promo = call(&mut server, "get_node", json!({ "node": ids[0] }));
        assert_eq!(promo["parent"], json!(parent), "{label}");
        assert_eq!(promo["properties"]["tag"], json!("div"), "{label}");
        assert_eq!(promo["properties"]["prop:name"], json!("Promo"), "{label}");
        assert_eq!(promo["children"], json!([ids[1], ids[2]]), "{label}");

        let heading = call(&mut server, "get_node", json!({ "node": ids[1] }));
        assert_eq!(heading["properties"]["tag"], json!("h2"), "{label}");
        assert_eq!(heading["properties"]["text"], json!("Launch"), "{label}");

        let body = call(&mut server, "get_node", json!({ "node": ids[2] }));
        assert_eq!(body["properties"]["tag"], json!("p"), "{label}");
        assert_eq!(body["properties"]["text"], json!("Now live"), "{label}");

        // Invalid HTML returns a structured BadParameter error.
        let bad = call_err(
            &mut server,
            "import_html_snippet",
            json!({ "parent": parent, "html": "<div><span>broken</div>" }),
        );
        assert_eq!(bad["reason"], json!("badParameter"), "{label}");

        snapshots.push(json!({
            "imported": imported,
            "promo": promo,
            "heading": heading,
            "body": body,
        }));
    }

    assert_eq!(
        snapshots[0], snapshots[1],
        "MemoryHost and LogHost must be byte-identical"
    );
}
