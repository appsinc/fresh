//! End-to-end Paper import against the live stack (0047, D-020, D-102).
//!
//! Runs `import_paper` against a real Durable Object over `/mcp`, reads the
//! persisted receipts back through `import_report`, and checks that the
//! imported page and report survive a subsequent read without any in-memory
//! side table.

mod support;

use serde_json::{Value, json};
use support::{API, Call, account};

const PAPER_SOURCE: &str = r#"@theme {
  --color-accent: #006FEE;
}

export default function Orders() {
  return (
    <div className="flex flex-col gap-4 p-6 flex-grow-0 [mask-type:luminance]">
      <div className="text-[14px] text-accent">Orders</div>
    </div>
  );
}
"#;

fn mcp_call(token: &str, file: &str, id: u64, name: &str, args: Value) -> Value {
    let request = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": args },
    });
    let reply = Call::post(API, format!("/files/{file}/mcp"))
        .bearer(token)
        .json(&request)
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    let reply: Value = serde_json::from_str(&reply.body).expect("JSON");
    assert!(reply.get("error").is_none(), "refused: {reply}");
    reply["result"]["structuredContent"].clone()
}

#[test]
fn paper_import_and_report_persist_in_the_real_document_room() {
    let person = account("import-live");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    // Dry run reports what would change and leaves the room with no report.
    let preview = mcp_call(
        &person.token,
        &file,
        1,
        "import_paper",
        json!({ "source": PAPER_SOURCE, "dryRun": true }),
    );
    assert_eq!(preview["dryRun"], json!(true), "{preview}");
    let before = mcp_call(
        &person.token,
        &file,
        2,
        "import_report",
        json!({ "detail": true }),
    );
    assert_eq!(
        before["found"],
        json!(false),
        "dry run wrote a report: {before}",
    );

    // Real import lands the page, tokens, and persisted report.
    let landed = mcp_call(
        &person.token,
        &file,
        3,
        "import_paper",
        json!({ "source": PAPER_SOURCE }),
    );
    let counts = &landed["counts"];
    assert!(
        counts["mapped"].as_u64().unwrap_or(0) > 0,
        "expected mapped entries: {landed}",
    );
    assert!(
        counts["normalised"].as_u64().unwrap_or(0) >= 1,
        "expected v3->v4 normalised entry for flex-grow-0: {landed}",
    );
    assert!(
        counts["inert"].as_u64().unwrap_or(0) >= 1,
        "expected inert entry for [mask-type:luminance]: {landed}",
    );

    // A fresh call reads the report straight out of the Durable Object.
    let read = mcp_call(
        &person.token,
        &file,
        4,
        "import_report",
        json!({ "detail": true }),
    );
    assert_eq!(read["found"], json!(true), "{read}");
    assert_eq!(read["report"]["counts"], *counts, "{read}");
    assert!(read["report"]["total"].as_u64().unwrap_or(0) >= 3, "{read}");

    // And the unconfigured remote host refuses import_figma clearly without
    // accepting a personal access token argument.
    let request = json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": {
            "name": "import_figma",
            "arguments": { "fileKey": "AbC123xyz" }
        },
    });
    let reply = Call::post(API, format!("/files/{file}/mcp"))
        .bearer(&person.token)
        .json(&request)
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    let body: Value = serde_json::from_str(&reply.body).expect("JSON");
    let err_msg = body["error"]["message"].as_str().unwrap_or("");
    assert!(
        err_msg.contains("not configured") || body["result"]["isError"] == json!(true),
        "expected clean unconfigured refusal: {body}",
    );
}
