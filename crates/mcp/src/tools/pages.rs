//! Pages, over MCP.
//!
//! D-100: a page is a node under the root tagged `#page`, and each one
//! serialises to its own JSX file. A rename is `set_properties` writing
//! `prop:name`, like any other name, so there is no `rename_page` here: a
//! second way to say the same thing is a second thing every agent has to read
//! before it can choose.

use super::document::{append_index, finish, next_node_id, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{ToolError, ToolResult};
use crdt::{NodeId, Op};
use serde_json::{Value, json};

/// The reserved tag marking a page. The same constant `crates/client` uses;
/// repeated rather than depended on, because this crate compiles to three
/// targets and must not grow a dependency to read one string (D-027).
const TAG_VALUE: &str = "#page";

/// The class a new page carries: a row that does not stretch its artboards.
const LAYOUT: &str = "flex flex-row items-start gap-[64px]";

/// The document root.
const ROOT_NODE: NodeId = 0;

/// Every page, as ids and names.
///
/// **Ids and names, not subtrees.** A tool result is spent from the agent's
/// context: an agent picks a page here and fetches the one it wants.
pub(super) fn list_pages<H: Host>(host: &H) -> Result<ToolResult, ToolError> {
    let doc = host.document();
    let pages: Vec<Value> = doc
        .children(ROOT_NODE)
        .into_iter()
        .filter(|node| doc.get(*node, "tag") == Some(TAG_VALUE))
        .map(|node| {
            json!({
                "id": node,
                "name": doc.get(node, "prop:name").unwrap_or("Page"),
                "layers": doc.children(node).len(),
            })
        })
        .collect();
    Ok(ToolResult::read(
        json!({ "pages": pages, "count": pages.len() }),
    ))
}

/// Add a page.
pub(super) fn create_page<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let name = args.get("name").and_then(Value::as_str).unwrap_or("Page");
    let node = next_node_id(host.document());
    let index = append_index(host.document(), ROOT_NODE);
    let stamp = stamp(host);

    let mut diff = Diff::new();
    diff.push(Change::CreateNode {
        node,
        parent: ROOT_NODE,
    });
    let ops = vec![
        Op::InsertNode {
            node,
            parent: ROOT_NODE,
            index,
            stamp,
        },
        Op::SetProperty {
            node,
            key: "tag".to_owned(),
            value: TAG_VALUE.to_owned(),
            stamp,
        },
        Op::SetProperty {
            node,
            key: "prop:name".to_owned(),
            value: name.to_owned(),
            stamp,
        },
        Op::SetProperty {
            node,
            key: "class".to_owned(),
            value: LAYOUT.to_owned(),
            stamp,
        },
    ];
    finish(host, ops, diff, args, json!({ "node": node, "name": name }))
}
