//! `import_paper` and `import_report`, against both hosts.
//!
//! The same fixture `crates/import`'s own suite pins; here the assertions
//! are about what the tools write into a document and read back out of one,
//! identically on the desktop's host and the Durable Object's.

use mcp::{Host, LogHost, MemoryHost, Request, Server};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const ORDERS: &str = include_str!("../../import/tests/fixtures/orders.jsx");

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

#[test]
fn an_import_lands_as_a_page_components_tokens_and_a_report() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);

        let applied = call(
            &mut server,
            "import_paper",
            json!({ "source": ORDERS, "name": "Orders · imported" }),
        );
        assert!(applied["nodes"].as_u64().unwrap() >= 100, "{label}");
        assert_eq!(applied["components"], json!(3), "{label}");
        // An empty document has no theme to conflict with: every token
        // arrives under its own name, `accent` included.
        assert_eq!(applied["counts"]["tokenConflicts"], json!(0), "{label}");
        assert_eq!(applied["counts"]["dropped"], json!(3), "{label}");

        let pages = call(&mut server, "list_pages", json!({}));
        assert_eq!(pages["count"], json!(1), "{label}");
        assert_eq!(
            pages["pages"][0]["name"],
            json!("Orders · imported"),
            "{label}"
        );

        // The components are real definitions an instance can resolve.
        let document = call(&mut server, "get_document", json!({}));
        let nodes = document["nodes"].as_array().expect("nodes");
        let components: Vec<&str> = nodes
            .iter()
            .filter(|n| n["properties"]["tag"] == json!("#component"))
            .filter_map(|n| n["properties"]["prop:name"].as_str())
            .collect();
        assert_eq!(components, ["Button", "Badge", "Avatar"], "{label}");

        // The tokens are readable where every other token lives.
        let tokens = call(&mut server, "get_tokens", json!({}));
        let colours = tokens["tokens"]["color"].as_array().expect("colours");
        for name in ["accent", "edge", "mist"] {
            assert!(colours.contains(&json!(name)), "{label}: {colours:?}");
        }

        // And the report reads back: counts up front, detail capped, total
        // beside count.
        let report = call(&mut server, "import_report", json!({}));
        assert_eq!(report["found"], json!(true), "{label}");
        assert_eq!(report["report"]["counts"]["dropped"], json!(3), "{label}");
        assert_eq!(report["report"]["count"], json!(200), "{label}");
        assert!(report["report"]["total"].as_u64().unwrap() > 200, "{label}");
    }
}

#[test]
fn a_dry_run_imports_nothing_and_a_fresh_document_has_no_report() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);

        let empty = call(&mut server, "import_report", json!({}));
        assert_eq!(empty["found"], json!(false), "{label}");

        let before = call(&mut server, "get_document", json!({}));
        let preview = call(
            &mut server,
            "import_paper",
            json!({ "source": ORDERS, "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}: a dry run wrote anyway"
        );
        assert_eq!(
            call(&mut server, "import_report", json!({}))["found"],
            json!(false),
            "{label}: a dry run stored a report"
        );
    }
}

#[test]
fn text_that_is_not_a_paper_export_is_refused_with_the_reason() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let response = server
            .handle(&request(
                1,
                "tools/call",
                json!({ "name": "import_paper", "arguments": { "source": "not jsx {" } }),
            ))
            .expect("a reply");
        let error = response.error.expect("refused");
        assert!(
            error.message.contains("source"),
            "{label}: {}",
            error.message
        );
    }
}

/// Re-importing the same export updates the components in place rather than
/// declaring duplicates; the page is added again, which is what a person
/// re-running an import expects to see and can delete.
#[test]
fn re_import_updates_components_rather_than_duplicating_them() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        call(&mut server, "import_paper", json!({ "source": ORDERS }));
        call(&mut server, "import_paper", json!({ "source": ORDERS }));

        let document = call(&mut server, "get_document", json!({}));
        let nodes = document["nodes"].as_array().expect("nodes");
        let definitions = nodes
            .iter()
            .filter(|n| n["properties"]["tag"] == json!("#component"))
            .count();
        assert_eq!(definitions, 3, "{label}: one definition per name");

        let pages = call(&mut server, "list_pages", json!({}));
        assert_eq!(pages["count"], json!(2), "{label}");
    }
}
