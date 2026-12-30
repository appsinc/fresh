//! Comments against the live stack: the REST half the app uses and the MCP
//! half an agent uses, on the same rows (D-49, D-50, D-020).

mod support;

use serde_json::{Value, json};
use support::{API, Call, account};

fn mcp_call(token: &str, id: u64, name: &str, args: Value) -> Value {
    let request = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": name, "arguments": args },
    });
    let reply = Call::post(API, "/mcp").bearer(token).json(&request).send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    let reply: Value = serde_json::from_str(&reply.body).expect("JSON");
    assert!(reply.get("error").is_none(), "refused: {reply}");
    reply["result"]["structuredContent"].clone()
}

/// The whole conversation: a person opens a thread over REST, an agent
/// reads it, replies and resolves it over MCP, and both halves read the
/// same rows back — attribution intact in both directions.
#[test]
fn a_thread_crosses_the_surface_and_back() {
    let person = account("comments-live");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    // The person starts a thread, pinned to a node.
    let opened = Call::post(API, format!("/files/{file}/comments"))
        .bearer(&person.token)
        .json(&json!({ "body": "Tighten the header", "nodeId": "7" }))
        .send();
    assert_eq!(opened.status, 201, "{}", opened.body);
    let root = opened.json()["id"].as_str().expect("an id").to_owned();
    assert_eq!(opened.json()["viaAgent"], json!(false));
    assert_eq!(opened.json()["nodeId"], json!("7"));
    assert!(
        opened.json()["author"]
            .as_str()
            .is_some_and(|a| !a.is_empty()),
        "the author's name rides the row: {}",
        opened.body,
    );

    // A stranger can neither read nor write it.
    let stranger = account("comments-stranger");
    let refused = Call::post(API, format!("/files/{file}/comments"))
        .bearer(&stranger.token)
        .json(&json!({ "body": "Not mine" }))
        .send();
    assert_eq!(refused.status, 404, "{}", refused.body);
    let hidden = Call::get(API, format!("/files/{file}/comments"))
        .bearer(&stranger.token)
        .send();
    assert_eq!(
        hidden.json()["count"],
        json!(0),
        "a stranger sees an empty file, not a thread",
    );

    // The agent reads the thread over MCP, replies, and the reply lands on
    // the root even though it names nothing but the root.
    let listed = mcp_call(&person.token, 2, "list_comments", json!({ "file": file }));
    assert_eq!(listed["count"], json!(1), "{listed}");
    assert_eq!(listed["openThreads"], json!(1));

    let replied = mcp_call(
        &person.token,
        3,
        "add_comment",
        json!({ "file": file, "body": "Done: tightened to 12", "replyTo": root }),
    );
    let reply_id = replied["comment"].as_str().expect("an id").to_owned();

    // The person's own list shows the agent's reply, attributed.
    let read = Call::get(API, format!("/files/{file}/comments"))
        .bearer(&person.token)
        .send();
    assert_eq!(read.json()["count"], json!(2), "{}", read.body);
    let rows = read.json()["comments"].as_array().expect("rows").clone();
    let agents = rows
        .iter()
        .find(|r| r["id"] == json!(reply_id.as_str()))
        .expect("the agent's reply is in the list")
        .clone();
    assert_eq!(
        agents["viaAgent"],
        json!(true),
        "an agent's reply is attributed, never passed off as the person's",
    );
    assert_eq!(agents["parentId"], json!(root.as_str()));

    // The agent resolves the thread by the reply's id; the root closes.
    mcp_call(
        &person.token,
        4,
        "resolve_comment",
        json!({ "file": file, "comment": reply_id }),
    );
    let after = Call::get(API, format!("/files/{file}/comments"))
        .bearer(&person.token)
        .send();
    let rows = after.json()["comments"].as_array().expect("rows").clone();
    let closed = rows
        .iter()
        .find(|r| r["id"] == json!(root.as_str()))
        .expect("the root is still listed");
    assert_eq!(closed["resolved"], json!(true), "{}", after.body);

    // And the MCP read agrees: zero open threads.
    let final_list = mcp_call(&person.token, 5, "list_comments", json!({ "file": file }));
    assert_eq!(final_list["openThreads"], json!(0), "{final_list}");
}
