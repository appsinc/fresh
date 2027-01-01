//! `import_paper` and `import_report`: the import, over MCP (D-020).
//!
//! A person pastes a Paper export into the Import dialog; an agent has no
//! dialog, so its equivalent takes the source as an argument and runs the
//! same importer (`import::paper`). Both hands write the same things: a new
//! `#page` carrying the imported tree, a `#component` definition per
//! arriving component, the merged tokens on the `#theme` node, and the
//! report on the document root under [`import::REPORT_KEY`].
//!
//! **The report lives on the document**, not in the host: both MCP hosts
//! rebuild their state from the op log per request, so anything held in
//! memory would be gone before `import_report` could read it, and a side
//! table would exist on one host and not the other. A root property rides
//! the same ops as everything else and survives a restart (D-079). It is
//! stored pre-capped (`import::serial`, 200 entries with `total` beside
//! `count`), so reading it back costs a bounded slice of an agent's context
//! however big the import was.

use serde_json::{Value, json};

use super::document::{append_index, finish, next_node_id, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::{NodeId, Op};

/// The document root, by the same contract every other tool file states.
const ROOT_NODE: NodeId = 0;

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "import_paper",
            mutates: true,
            scope: Scope::Document,
            description: "Import a Paper JSX export into this document as a new page: \
                          the module's components become this document's components, \
                          cva variants arrive as variant tables, an @theme block \
                          merges (a conflicting token arrives suffixed -paper, never \
                          clobbering), Tailwind-mode classes land through the subset \
                          (the one v3 to v4 rename applied and reported), and \
                          inline-style exports convert where an exact utility exists. \
                          Everything else is preserved inert or dropped with a reason \
                          in the import report, which import_report reads back. \
                          Returns the new page id and the headline counts.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "The Paper export: a JSX module, with its @theme block if the file has tokens." },
                    "name": { "type": "string", "description": "The new page's name. Defaults to the export's component name." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["source"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "import_report",
            mutates: false,
            scope: Scope::Document,
            description: "The last import's report for this document: counts up \
                          front, per-item detail capped at 200 entries with total \
                          beside count, and every token conflict. Empty-handed when \
                          nothing was imported.",
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
    ]
}

pub(super) fn import_paper<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let source = args
        .get("source")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter {
            parameter: "source",
        })?;

    let theme = super::theme::document_theme(host.document()).unwrap_or_default();
    let result =
        import::paper::import(source, &theme).map_err(|refused| ToolError::BadParameter {
            parameter: "source",
            expected: "a Paper JSX export: its components as functions, the page as \
                       the default export",
            got: refused.message,
        })?;

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    // Ids are minted as we go; nothing applies until `finish`, so the
    // counter walks forward by hand (the `detach_node` pattern).
    let mut next = next_node_id(host.document());

    // 1. Tokens, onto the #theme node — created first when the document has
    //    none, which a brand-new file does not.
    if !result.tokens.is_empty() {
        let theme_node = match theme_node(host.document()) {
            Some(node) => node,
            None => {
                let node = next;
                next += 1;
                diff.push(Change::CreateNode {
                    node,
                    parent: ROOT_NODE,
                });
                let stamp = stamp(host);
                ops.push(Op::InsertNode {
                    node,
                    parent: ROOT_NODE,
                    index: append_index(host.document(), ROOT_NODE),
                    stamp,
                });
                ops.push(Op::SetProperty {
                    node,
                    key: "tag".to_owned(),
                    value: doc::Theme::NODE_TAG.to_owned(),
                    stamp,
                });
                node
            }
        };
        for (ns, name, value) in &result.tokens {
            let key = doc::Theme::property(*ns, name);
            diff.push(Change::SetProperty {
                node: theme_node,
                key: key.clone(),
                from: host.document().get(theme_node, &key).map(ToOwned::to_owned),
                to: value.clone(),
            });
            ops.push(Op::SetProperty {
                node: theme_node,
                key,
                value: value.clone(),
                stamp: stamp(host),
            });
        }
    }

    // 2. Components, as #component definitions. A name that already exists
    //    gets its source replaced (a re-import updates, never duplicates).
    let mut components = 0usize;
    for component in &result.components {
        let existing = host.document().children(ROOT_NODE).into_iter().find(|n| {
            host.document().get(*n, "tag") == Some("#component")
                && host.document().get(*n, "prop:name") == Some(component.name.as_str())
        });
        let node = match existing {
            Some(node) => node,
            None => {
                let node = next;
                next += 1;
                diff.push(Change::CreateNode {
                    node,
                    parent: ROOT_NODE,
                });
                let stamp = stamp(host);
                ops.push(Op::InsertNode {
                    node,
                    parent: ROOT_NODE,
                    index: append_index(host.document(), ROOT_NODE),
                    stamp,
                });
                ops.push(Op::SetProperty {
                    node,
                    key: "tag".to_owned(),
                    value: "#component".to_owned(),
                    stamp,
                });
                ops.push(Op::SetProperty {
                    node,
                    key: "prop:name".to_owned(),
                    value: component.name.clone(),
                    stamp,
                });
                node
            }
        };
        diff.push(Change::SetProperty {
            node,
            key: "prop:source".to_owned(),
            from: host
                .document()
                .get(node, "prop:source")
                .map(ToOwned::to_owned),
            to: component.source.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key: "prop:source".to_owned(),
            value: component.source.clone(),
            stamp: stamp(host),
        });
        components += 1;
    }

    // 3. The page: a #page node, the imported tree under it.
    let page_name = args
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .unwrap_or(&result.page.name);
    let page = next;
    next += 1;
    diff.push(Change::CreateNode {
        node: page,
        parent: ROOT_NODE,
    });
    let page_stamp = stamp(host);
    ops.push(Op::InsertNode {
        node: page,
        parent: ROOT_NODE,
        index: append_index(host.document(), ROOT_NODE),
        stamp: page_stamp,
    });
    for (key, value) in [
        ("tag", "#page"),
        ("prop:name", page_name),
        // The page layout every page gets: a row that does not stretch its
        // artboards (`crates/client`'s page::LAYOUT, repeated by the same
        // convention the other tool files repeat reserved tags).
        ("class", "flex flex-row items-start gap-[64px]"),
    ] {
        ops.push(Op::SetProperty {
            node: page,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: page_stamp,
        });
    }

    let mut nodes = 0usize;
    let mut stack: Vec<(NodeId, &doc::jsx::Node)> = vec![(page, &result.page.root)];
    while let Some((parent, source)) = stack.pop() {
        let node = next;
        next += 1;
        let stamp = stamp(host);
        diff.push(Change::CreateNode { node, parent });
        ops.push(Op::InsertNode {
            node,
            parent,
            index: append_index(host.document(), parent),
            stamp,
        });
        for (key, value) in source.props() {
            ops.push(Op::SetProperty {
                node,
                key: key.to_owned(),
                value: value.to_owned(),
                stamp,
            });
        }
        nodes += 1;
        for child in source.children().iter().rev() {
            stack.push((node, child));
        }
    }

    // 4. The report, on the root, pre-capped (see the module docs).
    let stored = import::serial::to_string(&result.report);
    diff.push(Change::SetProperty {
        node: ROOT_NODE,
        key: import::REPORT_KEY.to_owned(),
        from: host
            .document()
            .get(ROOT_NODE, import::REPORT_KEY)
            .map(ToOwned::to_owned),
        to: stored.clone(),
    });
    ops.push(Op::SetProperty {
        node: ROOT_NODE,
        key: import::REPORT_KEY.to_owned(),
        value: stored,
        stamp: stamp(host),
    });

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "page": page,
            "nodes": nodes,
            "components": components,
            "counts": import::serial::counts(&result.report),
            "headline": result.report.headline(),
        }),
    )
}

/// The stored report, exactly as the import wrote it.
pub(super) fn import_report<H: Host>(host: &H) -> Result<ToolResult, ToolError> {
    match host.document().get(ROOT_NODE, import::REPORT_KEY) {
        Some(stored) => {
            let report: Value = serde_json::from_str(stored).unwrap_or(Value::Null);
            Ok(ToolResult::read(json!({ "found": true, "report": report })))
        }
        None => Ok(ToolResult::read(json!({
            "found": false,
            "note": "nothing has been imported into this document",
        }))),
    }
}

fn theme_node(doc: &crdt::Document) -> Option<NodeId> {
    doc.children(ROOT_NODE)
        .into_iter()
        .find(|node| doc.get(*node, "tag") == Some(doc::Theme::NODE_TAG))
}
