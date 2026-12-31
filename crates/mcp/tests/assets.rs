//! The asset tools over the surface (0045): upload stages, place writes.
//!
//! `upload_asset` is asserted by what it stages, like every workspace write:
//! the command is the tool's output and the transport carries it out.
//! `place_image` runs on both document hosts, because the class it writes is
//! the one the canvas draws and the printer serialises, and a difference
//! between transports is exactly what D-020 refuses.

use mcp::workspace::{Command, FileRow, Workspace};
use mcp::{Host, LogHost, MemoryHost, MemoryWorkspace, Request, Server};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const WS: &str = "work_01";
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x42];

/// `PNG`, as the tool takes it.
fn payload() -> String {
    use base64ct::{Base64, Encoding};
    Base64::encode_string(PNG)
}

/// The name those bytes always get.
fn expected_name() -> String {
    doc::assets::name_for(PNG, "image/png").expect("png mints")
}

fn workspace_server() -> Server<MemoryHost, MemoryWorkspace> {
    Server::with_workspace(
        MemoryHost::new(1),
        MemoryWorkspace::with(
            WS,
            Vec::new(),
            vec![FileRow {
                id: "file_01".to_owned(),
                name: "Checkout flow".to_owned(),
                project: None,
                updated_at: 1_700_000_200,
                archived: false,
            }],
        ),
    )
}

fn request(name: &str, args: Value) -> Request {
    Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(1)),
        method: "tools/call".to_owned(),
        params: Some(json!({ "name": name, "arguments": args })),
    }
}

fn call<H: Host, W: Workspace>(server: &mut Server<H, W>, name: &str, args: Value) -> Value {
    let reply = server.handle(&request(name, args)).expect("a reply");
    assert!(reply.error.is_none(), "{name} errored: {:?}", reply.error);
    reply.result.expect("a result")["structuredContent"].clone()
}

fn call_err<H: Host, W: Workspace>(server: &mut Server<H, W>, name: &str, args: Value) -> Value {
    let reply = server.handle(&request(name, args)).expect("a reply");
    let error = reply.error.expect("expected a refusal");
    error.data.expect("a refusal carries its reason")
}

// ---- upload_asset ------------------------------------------------------------

#[test]
fn an_upload_stages_the_bytes_and_returns_the_name_and_size_only() {
    let mut server = workspace_server();
    let result = call(
        &mut server,
        "upload_asset",
        json!({ "file": "file_01", "data": payload(), "contentType": "image/png" }),
    );

    assert_eq!(result["name"], json!(expected_name()));
    assert_eq!(result["size"], json!(PNG.len()));
    // The budget rule: name and size, and not the payload back.
    assert_eq!(
        result.as_object().map(serde_json::Map::len),
        Some(2),
        "{result}"
    );

    let staged = &server.workspace().staged;
    assert_eq!(staged.len(), 1);
    match &staged[0] {
        Command::UploadAsset {
            file,
            name,
            content_type,
            bytes,
        } => {
            assert_eq!(file, "file_01");
            assert_eq!(*name, expected_name());
            assert_eq!(content_type, "image/png");
            assert_eq!(bytes, PNG, "the decoded bytes travel to the transport");
        }
        other => panic!("staged {other:?}"),
    }
}

#[test]
fn a_data_url_carries_its_own_type() {
    let mut server = workspace_server();
    let result = call(
        &mut server,
        "upload_asset",
        json!({ "file": "file_01", "data": format!("data:image/png;base64,{}", payload()) }),
    );
    assert_eq!(result["name"], json!(expected_name()));
}

#[test]
fn the_cap_the_types_and_the_file_are_all_refused_with_reasons() {
    let mut server = workspace_server();

    // Over 4 MiB decoded: refused, and the reason points at the HTTP route.
    let oversized = {
        use base64ct::{Base64, Encoding};
        Base64::encode_string(&vec![0u8; 4 * 1024 * 1024 + 1])
    };
    let refused = call_err(
        &mut server,
        "upload_asset",
        json!({ "file": "file_01", "data": oversized, "contentType": "image/png" }),
    );
    assert_eq!(refused["reason"], json!("badParameter"));
    assert_eq!(refused["parameter"], json!("data"));

    // A type off the list.
    let wrong = call_err(
        &mut server,
        "upload_asset",
        json!({ "file": "file_01", "data": payload(), "contentType": "video/mp4" }),
    );
    assert_eq!(wrong["parameter"], json!("contentType"));

    // A file this caller cannot see: the same answer as one that is absent.
    let foreign = call_err(
        &mut server,
        "upload_asset",
        json!({ "file": "file_99", "data": payload(), "contentType": "image/png" }),
    );
    assert_eq!(foreign["reason"], json!("noSuchFile"));

    // Garbage that is not base64.
    let garbage = call_err(
        &mut server,
        "upload_asset",
        json!({ "file": "file_01", "data": "not base64!!!", "contentType": "image/png" }),
    );
    assert_eq!(garbage["reason"], json!("badParameter"));

    assert!(
        server.workspace().staged.is_empty(),
        "nothing staged by a refusal"
    );
}

// ---- place_image, on both document hosts -------------------------------------

fn hosts() -> Vec<(&'static str, Box<dyn Host>)> {
    vec![
        ("memory", Box::new(MemoryHost::new(1))),
        ("log", Box::new(LogHost::replay(&[], 1))),
    ]
}

#[test]
fn placing_under_a_parent_creates_a_drawable_image_node() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let name = expected_name();
        let made = call(
            &mut server,
            "place_image",
            json!({ "parent": 0, "asset": name, "alt": "Team photo" }),
        );
        let node = made["node"].as_u64().expect("an id");
        assert_eq!(
            made["class"],
            json!(format!("bg-[url(assets/{name})]")),
            "{label}: the acknowledgement names the class written, not the tree",
        );

        let shown = call(&mut server, "get_node", json!({ "node": node }));
        let class = shown["properties"]["class"].as_str().expect("a class");
        assert!(
            class.contains(&format!("bg-[url(assets/{name})]")),
            "{label}: {class}"
        );
        assert!(
            class.contains("w-[240px]") && class.contains("h-[240px]"),
            "{label}: a frame with no size is invisible: {class}",
        );
        assert_eq!(
            shown["properties"]["prop:alt"],
            json!("Team photo"),
            "{label}"
        );
        assert_eq!(shown["properties"]["prop:name"], json!("Image"), "{label}");
    }
}

#[test]
fn filling_a_node_replaces_the_standing_image_and_keeps_the_rest() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let old = "00000000000000000000000000000000.png";
        let node = call(
            &mut server,
            "create_frame",
            json!({ "parent": 0, "properties": {
                "class": format!("flex flex-col bg-[url(assets/{old})] rounded-[8px]")
            } }),
        )["node"]
            .as_u64()
            .expect("an id");

        let name = expected_name();
        call(
            &mut server,
            "place_image",
            json!({ "node": node, "asset": name }),
        );

        let class = call(&mut server, "get_node", json!({ "node": node }))["properties"]["class"]
            .as_str()
            .expect("a class")
            .to_owned();
        assert!(
            class.contains(&format!("bg-[url(assets/{name})]")),
            "{label}: {class}"
        );
        assert!(
            !class.contains(old),
            "{label}: one image fill per node: {class}",
        );
        assert!(
            class.contains("flex flex-col") && class.contains("rounded-[8px]"),
            "{label}: everything else survives: {class}",
        );
    }
}

#[test]
fn a_name_nobody_minted_and_an_ambiguous_target_are_refused() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let refused = call_err(
            &mut server,
            "place_image",
            json!({ "parent": 0, "asset": "../../etc/passwd" }),
        );
        assert_eq!(refused["reason"], json!("badParameter"), "{label}");
        assert_eq!(refused["parameter"], json!("asset"), "{label}");

        // Both node and parent, or neither: the tool cannot guess which
        // edit was meant.
        let both = call_err(
            &mut server,
            "place_image",
            json!({ "node": 1, "parent": 0, "asset": expected_name() }),
        );
        assert_eq!(both["reason"], json!("badParameter"), "{label}");
        let neither = call_err(
            &mut server,
            "place_image",
            json!({ "asset": expected_name() }),
        );
        assert_eq!(neither["reason"], json!("badParameter"), "{label}");
    }
}

#[test]
fn a_dry_run_previews_the_class_without_writing_it() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let node = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("an id");
        let before = call(&mut server, "get_document", json!({}));

        let preview = call(
            &mut server,
            "place_image",
            json!({ "node": node, "asset": expected_name(), "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{label}: previewed nothing",
        );
        assert_eq!(
            before,
            call(&mut server, "get_document", json!({})),
            "{label}: applied anyway",
        );
    }
}
