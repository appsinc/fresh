//! `import_paper` and `import_report`, against both hosts.
//!
//! The same fixture `crates/import`'s own suite pins; here the assertions
//! are about what the tools write into a document and read back out of one,
//! identically on the desktop's host and the Durable Object's.

use mcp::{Host, HostError, LogHost, MemoryHost, Request, Server, ToolError};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const ORDERS: &str = include_str!("../../import/tests/fixtures/orders.jsx");
const FIGMA_COMPONENTS: &str = include_str!("../../import/tests/fixtures/components.json");
const FIGMA_VARS: &str = include_str!("../../import/tests/fixtures/variables-local.json");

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

#[test]
fn sibling_frac_indices_are_distinct_and_strictly_ordered() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        call(&mut server, "import_paper", json!({ "source": ORDERS }));

        let doc = server.host().document();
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
}

#[test]
fn dry_run_diff_includes_set_property_for_created_subtree_nodes() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let response = server
            .handle(&request(
                1,
                "tools/call",
                json!({
                    "name": "import_paper",
                    "arguments": { "source": ORDERS, "dryRun": true },
                }),
            ))
            .expect("a reply");
        assert!(response.error.is_none(), "{label}: {:?}", response.error);
        let result = response.result.expect("a result");
        let summary = result["structuredContent"]["summary"]
            .as_str()
            .expect("diff summary");
        assert!(
            summary.contains("created under"),
            "{label}: missing CreateNode lines"
        );
        assert!(
            summary.contains("tag = div (new)") || summary.contains("class = "),
            "{label}: missing SetProperty lines for created subtree nodes"
        );
    }
}

/// Test host wrapper that returns a fixture `Prepared` from `fetch_figma` and
/// records the arguments it received.
struct FigmaStub<H: Host> {
    inner: H,
    prepared: import::figma::Prepared,
    calls: Vec<(String, bool)>,
}

impl<H: Host> FigmaStub<H> {
    fn new(inner: H, prepared: import::figma::Prepared) -> Self {
        Self {
            inner,
            prepared,
            calls: Vec::new(),
        }
    }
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
        file_key: &str,
        convert_auto_layout: bool,
    ) -> Result<import::figma::Prepared, ToolError> {
        self.calls.push((file_key.to_owned(), convert_auto_layout));
        Ok(self.prepared.clone())
    }
}

fn fixture_figma_prepared() -> import::figma::Prepared {
    let mut prepared = import::figma::map_file(
        FIGMA_COMPONENTS,
        &import::figma::Resources::default(),
        Some(FIGMA_VARS),
    )
    .expect("fixture maps");
    // Add a second page so `pageName` filtering is exercised honestly.
    prepared.pages.push(import::figma::Page {
        name: "Notes".to_owned(),
        frames: Vec::new(),
    });
    prepared
}

#[test]
fn import_figma_refuses_invalid_keys_and_unconfigured_hosts_and_never_takes_a_token() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);

        let missing = server
            .handle(&request(
                1,
                "tools/call",
                json!({ "name": "import_figma", "arguments": {} }),
            ))
            .expect("reply");
        assert!(
            missing
                .error
                .expect("missing fileKey refused")
                .message
                .contains("fileKey"),
            "{label}"
        );

        let bad_key = server
            .handle(&request(
                2,
                "tools/call",
                json!({ "name": "import_figma", "arguments": { "fileKey": "https://example.com/nope" } }),
            ))
            .expect("reply");
        assert!(
            bad_key
                .error
                .expect("invalid url refused")
                .message
                .contains("fileKey"),
            "{label}"
        );

        // Unconfigured host returns HostRefused naming Fresh token connection.
        let unconfigured = server
            .handle(&request(
                3,
                "tools/call",
                json!({ "name": "import_figma", "arguments": { "fileKey": "AbC123xyz" } }),
            ))
            .expect("reply");
        let err = unconfigured.error.expect("unconfigured host refused");
        assert!(
            err.message.contains("not configured"),
            "{label}: {}",
            err.message
        );
        assert_eq!(
            err.data.expect("structured")["reason"],
            json!("hostRefused"),
            "{label}"
        );

        // The schema must not advertise any personal access token parameter.
        let listed = server
            .handle(&request(4, "tools/list", json!({})))
            .expect("reply")
            .result
            .expect("tools");
        let schema = listed["tools"]
            .as_array()
            .expect("array")
            .iter()
            .find(|t| t["name"] == json!("import_figma"))
            .expect("import_figma tool")["inputSchema"]
            .clone();
        assert_eq!(schema["additionalProperties"], json!(false), "{label}");
        let props = schema["properties"].as_object().expect("properties");
        for forbidden in ["token", "accessToken", "figmaToken", "personalAccessToken"] {
            assert!(!props.contains_key(forbidden), "{label}: {forbidden}");
        }
    }
}

#[test]
fn import_figma_lands_pages_components_tokens_and_report_on_both_hosts() {
    let prepared = fixture_figma_prepared();
    let expected_components = prepared.components.len();
    let expected_tokens = prepared.tokens.len();
    assert!(expected_components > 0, "fixture has components");
    assert!(expected_tokens > 0, "fixture has tokens");

    fn run<H: Host>(
        label: &str,
        mut server: Server<FigmaStub<H>>,
        expected_components: usize,
        expected_tokens: usize,
    ) {
        let applied = call(
            &mut server,
            "import_figma",
            json!({
                "fileKey": "https://www.figma.com/design/AbC123xyz/Library?node-id=1-2",
                "convertAutoLayout": true,
            }),
        );
        assert_eq!(applied["fileKey"], json!("AbC123xyz"), "{label}");
        assert_eq!(applied["name"], json!("Library"), "{label}");
        assert_eq!(
            applied["pages"].as_array().map(Vec::len),
            Some(2),
            "{label}"
        );
        assert_eq!(applied["components"], json!(expected_components), "{label}");
        assert_eq!(applied["tokens"], json!(expected_tokens), "{label}");
        assert!(applied["nodes"].as_u64().unwrap() > 0, "{label}");

        // Verify parsed key and convertAutoLayout flag reached the host.
        assert_eq!(
            server.host().calls,
            vec![("AbC123xyz".to_owned(), true)],
            "{label}"
        );

        let pages = call(&mut server, "list_pages", json!({}));
        assert_eq!(pages["count"], json!(2), "{label}");
        assert_eq!(pages["pages"][0]["name"], json!("Library"), "{label}");
        assert_eq!(pages["pages"][1]["name"], json!("Notes"), "{label}");

        let doc_json = call(&mut server, "get_document", json!({}));
        let def_count = doc_json["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter(|n| n["properties"]["tag"] == json!("#component"))
            .count();
        assert_eq!(def_count, expected_components, "{label}");

        let tokens = call(&mut server, "get_tokens", json!({}));
        assert!(
            tokens["tokens"]["color"]
                .as_array()
                .is_some_and(|c| !c.is_empty()),
            "{label}: {tokens}"
        );

        let report = call(&mut server, "import_report", json!({}));
        assert_eq!(report["found"], json!(true), "{label}");
        assert_eq!(
            report["report"]["counts"], applied["counts"],
            "{label}: report matches summary"
        );

        // Re-importing with pageName filters to that page and updates
        // existing components rather than duplicating them.
        let filtered = call(
            &mut server,
            "import_figma",
            json!({ "fileKey": "AbC123xyz", "pageName": "Notes" }),
        );
        assert_eq!(
            filtered["pages"].as_array().map(Vec::len),
            Some(1),
            "{label}"
        );
        let pages_after = call(&mut server, "list_pages", json!({}));
        assert_eq!(pages_after["count"], json!(3), "{label}");
        let doc_after = call(&mut server, "get_document", json!({}));
        let def_count_after = doc_after["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter(|n| n["properties"]["tag"] == json!("#component"))
            .count();
        assert_eq!(def_count_after, expected_components, "{label}");

        // Unknown pageName is refused cleanly.
        let missing_page = server
            .handle(&request(
                9,
                "tools/call",
                json!({
                    "name": "import_figma",
                    "arguments": { "fileKey": "AbC123xyz", "pageName": "NoSuchPage" },
                }),
            ))
            .expect("reply");
        assert!(
            missing_page
                .error
                .expect("unknown pageName refused")
                .message
                .contains("pageName"),
            "{label}"
        );

        // Sibling indices are distinct and strictly ordered.
        let doc = server.host().document();
        let mut parents = vec![0];
        parents.extend(doc.nodes());
        for parent in parents {
            let children = doc.children(parent);
            let indices: Vec<_> = children
                .iter()
                .map(|c| doc.placement(*c).expect("placement").1)
                .collect();
            for pair in indices.windows(2) {
                assert!(pair[0] < pair[1], "{label}: parent {parent}");
            }
        }
    }

    run(
        "memory",
        Server::new(FigmaStub::new(MemoryHost::new(1), prepared.clone())),
        expected_components,
        expected_tokens,
    );
    run(
        "log",
        Server::new(FigmaStub::new(LogHost::replay(&[], 1), prepared)),
        expected_components,
        expected_tokens,
    );
}

#[test]
fn import_figma_dry_run_writes_nothing_on_both_hosts() {
    let prepared = fixture_figma_prepared();
    fn run<H: Host>(label: &str, mut server: Server<FigmaStub<H>>) {
        let before = call(&mut server, "get_document", json!({}));
        let preview = call(
            &mut server,
            "import_figma",
            json!({ "fileKey": "AbC123xyz", "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{label}: dryRun preview must include changes"
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}: dryRun wrote to document"
        );
        assert_eq!(
            call(&mut server, "import_report", json!({}))["found"],
            json!(false),
            "{label}: dryRun stored report"
        );
    }

    run(
        "memory",
        Server::new(FigmaStub::new(MemoryHost::new(1), prepared.clone())),
    );
    run(
        "log",
        Server::new(FigmaStub::new(LogHost::replay(&[], 1), prepared)),
    );
}
