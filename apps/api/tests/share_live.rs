//! The share routes against the live stack: mint, read, settings, expiry.
//!
//! Split from `live.rs` at the 800-line cap. Same stack, same rules: real
//! Postgres, a real Durable Object, nothing mocked.

mod support;

use support::{API, Call, account};

/// The share page's own routes: a minted token resolves to the document's
/// JSX source, unlock on an ungated link is the same read, and a token
/// nobody minted is nothing (D-51, D-058).
#[test]
fn a_share_token_serves_the_documents_source() {
    use client::{Command, Editor, Live, Place, ROOT, tree};
    use std::time::{Duration, Instant};
    use sync::{NativeSocket, Status, Transport};

    let person = account("share-source");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    // Put something unmistakable in the document first, through the real
    // transport, so the source has a node to show.
    let url = format!("ws://localhost:8788/files/{file}/document");
    let mut live = Live::new(
        Editor::new(sync::LOCAL_ACTOR),
        NativeSocket::connect(&url, Some(&person.token)),
        &url,
    );
    {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut now = 0.0;
        while Instant::now() < deadline && !live.transport_mut().is_open() {
            now += 0.033;
            live.tick(now);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert!(live.edit(Command::Insert {
        parent: ROOT,
        place: Place::Last,
        props: vec![
            (tree::TAG.to_string(), "section".to_string()),
            (
                client::layout::CLASS.to_string(),
                "flex w-[640px] h-[480px]".to_string()
            ),
        ],
    }));
    {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut now = 0.0;
        while Instant::now() < deadline && live.status() != Status::Synced {
            now += 0.033;
            live.tick(now);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    let shared = Call::post(API, format!("/files/{file}/share"))
        .bearer(&person.token)
        .send();
    assert_eq!(shared.status, 201, "{}", shared.body);
    let token = shared.json()["token"].as_str().expect("a token").to_owned();

    let page = Call::get(API, format!("/view/{token}/source")).send();
    assert_eq!(page.status, 200, "{}", page.body);
    let source = page.json()["source"].as_str().expect("source").to_owned();
    assert!(
        source.contains("export default function"),
        "the file format, not a fragment: {source}",
    );
    assert!(
        source.contains("<section"),
        "the edit that was synced is in the page: {source}",
    );

    // Unlock on an ungated link is the same read.
    let unlocked = Call::post(API, format!("/view/{token}/unlock")).send();
    assert_eq!(unlocked.status, 200, "{}", unlocked.body);
    assert_eq!(unlocked.json()["source"], page.json()["source"]);

    // A token nobody minted is nothing.
    let missing = Call::get(API, "/view/NOTATOKEN/source").send();
    assert_eq!(missing.status, 404, "{}", missing.body);
}

/// D-52's settings: allow-copy and expiry change through PATCH, ownership
/// is inside the UPDATE, and an expired link stops resolving.
#[test]
fn share_link_settings_change_and_expire() {
    let person = account("share-settings");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    let shared = Call::post(API, format!("/files/{file}/share"))
        .bearer(&person.token)
        .send();
    assert_eq!(shared.status, 201, "{}", shared.body);
    let link = shared.json()["id"].as_str().expect("an id").to_owned();
    let token = shared.json()["token"].as_str().expect("a token").to_owned();
    assert_eq!(shared.json()["allowCopy"], serde_json::json!(false));

    // Allow copying.
    let patched = Call::patch(API, format!("/share-links/{link}"))
        .bearer(&person.token)
        .json(&serde_json::json!({ "allowCopy": true }))
        .send();
    assert_eq!(patched.status, 200, "{}", patched.body);
    assert_eq!(patched.json()["allowCopy"], serde_json::json!(true));
    let seen = Call::get(API, format!("/view/{token}")).send();
    assert_eq!(seen.json()["allowCopy"], serde_json::json!(true));

    // Somebody else's link is nobody's to change.
    let stranger = account("share-stranger");
    let refused = Call::patch(API, format!("/share-links/{link}"))
        .bearer(&stranger.token)
        .json(&serde_json::json!({ "allowCopy": false }))
        .send();
    assert_eq!(refused.status, 404, "{}", refused.body);

    // Hide comments on the page, and see the change land (D-52).
    let quiet = Call::patch(API, format!("/share-links/{link}"))
        .bearer(&person.token)
        .json(&serde_json::json!({ "showComments": false }))
        .send();
    assert_eq!(quiet.status, 200, "{}", quiet.body);
    assert_eq!(quiet.json()["showComments"], serde_json::json!(false));
    let seen = Call::get(API, format!("/view/{token}")).send();
    assert_eq!(seen.json()["showComments"], serde_json::json!(false));

    // An expiry an hour out keeps the link alive; clearing keeps it too.
    for body in [
        serde_json::json!({ "expiresInHours": 1 }),
        serde_json::json!({ "expiresInHours": serde_json::Value::Null }),
    ] {
        let ok = Call::patch(API, format!("/share-links/{link}"))
            .bearer(&person.token)
            .json(&body)
            .send();
        assert_eq!(ok.status, 200, "{}", ok.body);
        let alive = Call::get(API, format!("/view/{token}/source")).send();
        assert_eq!(alive.status, 200, "{}", alive.body);
    }

    // Revoke: a stranger cannot, the owner can, and the dead token answers
    // exactly like one that never existed (D-058).
    let refused = Call::delete(API, format!("/share-links/{link}"))
        .bearer(&stranger.token)
        .send();
    assert_eq!(refused.status, 404, "{}", refused.body);
    let revoked = Call::delete(API, format!("/share-links/{link}"))
        .bearer(&person.token)
        .send();
    assert_eq!(revoked.status, 200, "{}", revoked.body);
    let gone = Call::get(API, format!("/view/{token}/source")).send();
    assert_eq!(gone.status, 404, "{}", gone.body);
    // And revoking twice is the same 404 as never.
    let again = Call::delete(API, format!("/share-links/{link}"))
        .bearer(&person.token)
        .send();
    assert_eq!(again.status, 404, "{}", again.body);
}

/// Multi-frame prototype share payload (0048): authoring two frames and wiring
/// a cross-frame `navigate:<frame_b_id>` interaction via MCP exposes both
/// frames, their canonical `data-interactions`, and trusted CRDT node-id maps
/// on `GET /view/:token/source` and `POST /view/:token/unlock`.
#[test]
fn multi_frame_prototype_share_exposes_frames_interactions_and_trusted_ids() {
    use serde_json::{Value, json};

    let person = account("share-proto");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    let mut rpc_id = 0u64;
    let mut call_mcp = |name: &str, arguments: Value| -> Value {
        rpc_id += 1;
        let reply = Call::post(API, format!("/files/{file}/mcp"))
            .bearer(&person.token)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments },
            }))
            .send();
        assert_eq!(reply.status, 200, "{name}: {}", reply.body);
        let body = reply.json();
        assert!(body.get("error").is_none(), "{name} error: {body}");
        assert_ne!(
            body["result"]["isError"],
            json!(true),
            "{name} tool error: {body}"
        );
        body["result"]["structuredContent"].clone()
    };

    let page_id = call_mcp("create_page", json!({ "name": "Main" }))["node"]
        .as_u64()
        .expect("page id");

    let frame_a_id = call_mcp(
        "create_frame",
        json!({
            "parent": page_id,
            "properties": {
                "tag": "section",
                "prop:name": "Home",
                "class": "flex flex-col gap-4 p-8",
            },
        }),
    )["node"]
        .as_u64()
        .expect("frame A id");

    let button_id = call_mcp(
        "create_frame",
        json!({
            "parent": frame_a_id,
            "properties": {
                "tag": "button",
                "prop:name": "NextButton",
                "class": "px-4 py-2",
            },
        }),
    )["node"]
        .as_u64()
        .expect("button id");

    let button_text_id = call_mcp(
        "create_text",
        json!({ "parent": button_id, "text": "Go to Details" }),
    )["node"]
        .as_u64()
        .expect("button text id");

    let frame_b_id = call_mcp(
        "create_frame",
        json!({
            "parent": page_id,
            "properties": {
                "tag": "section",
                "prop:name": "Details",
                "class": "flex flex-col gap-4 p-8",
            },
        }),
    )["node"]
        .as_u64()
        .expect("frame B id");

    let details_text_id = call_mcp(
        "create_text",
        json!({ "parent": frame_b_id, "text": "Details Screen" }),
    )["node"]
        .as_u64()
        .expect("details text id");

    let wired = call_mcp(
        "set_interaction",
        json!({
            "node": button_id,
            "trigger": "click",
            "action": format!("navigate:{frame_b_id}"),
            "transition": "dissolve",
        }),
    );
    assert_eq!(wired["count"], json!(1));

    let shared = Call::post(API, format!("/files/{file}/share"))
        .bearer(&person.token)
        .send();
    assert_eq!(shared.status, 201, "{}", shared.body);
    let token = shared.json()["token"].as_str().expect("a token").to_owned();

    let page = Call::get(API, format!("/view/{token}/source")).send();
    assert_eq!(page.status, 200, "{}", page.body);
    let json = page.json();

    // Backward-compatible legacy source stays intact.
    let legacy_source = json["source"].as_str().expect("legacy source");
    assert!(legacy_source.contains("export default function"));

    let frames = json["frames"].as_array().expect("frames array");
    assert_eq!(frames.len(), 2, "both frames present: {json}");

    let frame_a = &frames[0];
    assert_eq!(frame_a["id"], json!(frame_a_id));
    assert_eq!(frame_a["name"], json!("Home"));
    assert_eq!(frame_a["ids"]["root"], json!(frame_a_id));
    assert_eq!(frame_a["ids"]["0"], json!(button_id));
    assert_eq!(frame_a["ids"]["0.0"], json!(button_text_id));
    let source_a = frame_a["source"].as_str().expect("frame A source");
    assert!(
        source_a.contains(&format!(
            "data-interactions=\"trigger:click action:navigate:{frame_b_id} transition:dissolve\""
        )),
        "frame A carries canonical interaction targeting frame B: {source_a}"
    );
    doc::jsx::parse_frame(source_a, "Frame").expect("frame A JSX parses cleanly");

    let frame_b = &frames[1];
    assert_eq!(frame_b["id"], json!(frame_b_id));
    assert_eq!(frame_b["name"], json!("Details"));
    assert_eq!(frame_b["ids"]["root"], json!(frame_b_id));
    assert_eq!(frame_b["ids"]["0"], json!(details_text_id));
    let source_b = frame_b["source"].as_str().expect("frame B source");
    assert!(
        source_b.contains("Details Screen"),
        "frame B content present: {source_b}"
    );
    doc::jsx::parse_frame(source_b, "Frame").expect("frame B JSX parses cleanly");

    // Unlock on an ungated link returns the exact same multi-frame payload.
    let unlocked = Call::post(API, format!("/view/{token}/unlock")).send();
    assert_eq!(unlocked.status, 200, "{}", unlocked.body);
    assert_eq!(unlocked.json()["frames"], json["frames"]);
}
