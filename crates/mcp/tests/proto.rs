//! Prototyping interaction tools over both hosts (0048, D-020).
//!
//! Runs every assertion against both `MemoryHost` (desktop) and `LogHost`
//! (Durable Object replay) so parity is verified on every test run.

use mcp::{Host, LogHost, MemoryHost, Request, Response, Server};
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

fn seed(server: &mut Server<Box<dyn Host>>) -> (u64, u64, u64, u64) {
    let page = call(server, "create_page", json!({ "name": "Page 1" }))["node"]
        .as_u64()
        .expect("page id");
    let home = call(
        server,
        "create_frame",
        json!({ "parent": page, "properties": { "prop:name": "Home" } }),
    )["node"]
        .as_u64()
        .expect("home id");
    let btn = call(
        server,
        "create_frame",
        json!({ "parent": home, "properties": { "prop:name": "CTA" } }),
    )["node"]
        .as_u64()
        .expect("btn id");
    let detail = call(
        server,
        "create_frame",
        json!({ "parent": page, "properties": { "prop:name": "Detail" } }),
    )["node"]
        .as_u64()
        .expect("detail id");
    let modal = call(
        server,
        "create_frame",
        json!({ "parent": page, "properties": { "prop:name": "Modal" } }),
    )["node"]
        .as_u64()
        .expect("modal id");
    (home, btn, detail, modal)
}

#[test]
fn set_list_and_report_interactions_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (home, btn, detail, modal) = seed(&mut server);

        let added = call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": format!("navigate:{detail}"),
                "transition": "dissolve",
                "durationMs": 250,
                "fixed": true,
            }),
        );
        assert_eq!(added["node"], json!(btn), "{label}");
        assert_eq!(added["count"], json!(1), "{label}");
        assert_eq!(added["fixed"], json!(true), "{label}");

        let added_overlay = call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "hover",
                "action": format!("overlay:{modal}"),
                "transition": "slide",
                "durationMs": 180,
                "pos": "bottom",
                "scrim": false,
                "closeOutside": false,
            }),
        );
        assert_eq!(added_overlay["count"], json!(2), "{label}");

        let flows = call(&mut server, "list_flows", json!({}));
        assert_eq!(flows["count"], json!(1), "{label}");
        assert_eq!(flows["total"], json!(1), "{label}");
        assert_eq!(flows["flows"][0]["node"], json!(home), "{label}");
        assert_eq!(flows["flows"][0]["name"], json!("Home"), "{label}");
        assert_eq!(flows["flows"][0]["edges"], json!(2), "{label}");
        assert_eq!(flows["flows"][0]["deadTargets"], json!([]), "{label}");

        let home_report = call(&mut server, "interaction_report", json!({ "node": home }));
        assert_eq!(
            home_report["outgoing"].as_array().map(Vec::len),
            Some(2),
            "{label}"
        );
        assert_eq!(
            home_report["incoming"].as_array().map(Vec::len),
            Some(0),
            "{label}"
        );
        assert_eq!(home_report["deadTargets"], json!([]), "{label}");
        assert_eq!(home_report["fixed"], json!([btn]), "{label}");

        let detail_report = call(&mut server, "interaction_report", json!({ "node": detail }));
        assert_eq!(
            detail_report["incoming"].as_array().map(Vec::len),
            Some(1),
            "{label}"
        );
        assert_eq!(
            detail_report["incoming"][0]["source"],
            json!(btn),
            "{label}"
        );
        assert_eq!(
            detail_report["incoming"][0]["target"],
            json!(detail),
            "{label}"
        );

        // JSX printer emits data-interactions and data-fixed.
        let jsx = call(&mut server, "get_jsx", json!({ "node": btn }))["jsx"]
            .as_str()
            .expect("jsx")
            .to_owned();
        assert!(jsx.contains("data-interactions="), "{label}: {jsx}");
        assert!(jsx.contains(r#"data-fixed="true""#), "{label}: {jsx}");
    }
}

#[test]
fn set_interaction_refuses_dead_targets_and_unsafe_urls_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (_home, btn, detail, _modal) = seed(&mut server);

        let dead = send(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": "navigate:999999",
            }),
        );
        assert!(
            dead.error.is_some(),
            "{label}: expected dead target refusal"
        );

        let unsafe_url = send(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": "url:javascript:alert(1)",
            }),
        );
        assert!(
            unsafe_url.error.is_some(),
            "{label}: expected unsafe URL refusal"
        );

        let data_url = send(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": "url:data:text/html,hi",
            }),
        );
        assert!(
            data_url.error.is_some(),
            "{label}: expected data URL refusal"
        );

        let bad_trigger = send(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "key:",
                "action": "close",
            }),
        );
        assert!(
            bad_trigger.error.is_some(),
            "{label}: expected empty key refusal"
        );

        let bad_duration = send(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": format!("navigate:{detail}"),
                "transition": "dissolve",
                "durationMs": 5000,
            }),
        );
        assert!(
            bad_duration.error.is_some(),
            "{label}: expected duration refusal"
        );

        // Removing the target after authoring leaves a dead target reported by reads.
        call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": format!("navigate:{detail}"),
            }),
        );
        call(&mut server, "remove_node", json!({ "node": detail }));

        let flows = call(&mut server, "list_flows", json!({}));
        assert_eq!(
            flows["flows"][0]["deadTargets"],
            json!([{ "source": btn, "target": detail }]),
            "{label}"
        );
    }
}

#[test]
fn set_interaction_dry_run_replace_remove_clear_and_fixed_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let (home, btn, detail, modal) = seed(&mut server);

        let before = call(&mut server, "get_document", json!({}));
        let preview = call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": format!("navigate:{detail}"),
                "fixed": true,
                "dryRun": true,
            }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert_eq!(
            preview["changes"].as_array().map(Vec::len),
            Some(2),
            "{label}"
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}"
        );

        call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "trigger": "click",
                "action": format!("navigate:{detail}"),
            }),
        );
        call(
            &mut server,
            "set_interaction",
            json!({
                "node": btn,
                "mode": "replace",
                "index": 0,
                "trigger": "press",
                "action": format!("overlay:{modal}"),
            }),
        );
        let report = call(&mut server, "interaction_report", json!({ "node": home }));
        assert_eq!(report["outgoing"][0]["trigger"], json!("press"), "{label}");
        assert_eq!(
            report["outgoing"][0]["action"],
            json!(format!("overlay:{modal}")),
            "{label}"
        );

        let after_remove = call(
            &mut server,
            "set_interaction",
            json!({ "node": btn, "mode": "remove", "index": 0 }),
        );
        assert_eq!(after_remove["count"], json!(0), "{label}");

        call(
            &mut server,
            "set_interaction",
            json!({ "node": btn, "trigger": "key:Enter", "action": "back" }),
        );
        let cleared = call(
            &mut server,
            "set_interaction",
            json!({ "node": btn, "mode": "clear", "fixed": true }),
        );
        assert_eq!(cleared["count"], json!(0), "{label}");
        assert_eq!(cleared["fixed"], json!(true), "{label}");

        let unfixed = call(
            &mut server,
            "set_interaction",
            json!({ "node": btn, "fixed": false }),
        );
        assert_eq!(unfixed["fixed"], json!(false), "{label}");

        let empty_report = call(&mut server, "interaction_report", json!({ "node": home }));
        assert_eq!(empty_report["outgoing"], json!([]), "{label}");
        assert_eq!(empty_report["fixed"], json!([]), "{label}");
    }
}
