//! `import_paper`, `import_figma` and `import_report`: import, over MCP (D-020).
//!
//! A person pastes a Paper export or connects Figma in the Import dialog; an
//! agent has no dialog, so its equivalents take the Paper source or Figma file
//! key as an argument and run the same importers (`import::paper`,
//! `import::figma`). Both write the same things: `#page` nodes carrying the
//! imported trees, a `#component` definition per arriving component, merged
//! tokens on the `#theme` node, and the report on the document root under
//! [`import::REPORT_KEY`].
//!
//! `import_figma` never accepts a Figma personal access token as an argument;
//! credentials stay on the host behind [`Host::fetch_figma`].
//!
//! **The report lives on the document**, not in the host: both MCP hosts
//! rebuild their state from the op log per request, so anything held in
//! memory would be gone before `import_report` could read it, and a side
//! table would exist on one host and not the other. A root property rides
//! the same ops as everything else and survives a restart (D-079). It is
//! stored pre-capped (`import::serial`, 200 entries with `total` beside
//! `count`), so reading it back costs a bounded slice of an agent's context
//! however big the import was.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::document::{append_index, finish, next_node_id, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::{FracIndex, NodeId, Op};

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
            name: "import_figma",
            mutates: true,
            scope: Scope::Document,
            description: "Import a Figma file into this document using the host's configured \
                          Figma connection. Never accepts a personal access token as an \
                          argument; connect one in Fresh first. Writes pages, components, \
                          theme tokens, and the report that import_report reads back. \
                          Returns the new page ids and headline counts.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "fileKey": {
                        "type": "string",
                        "description": "A Figma file URL (/file/... or /design/...) or bare alphanumeric file key.",
                    },
                    "pageName": {
                        "type": "string",
                        "description": "Optional page name to import from the Figma file. Defaults to all pages.",
                    },
                    "convertAutoLayout": {
                        "type": "boolean",
                        "default": false,
                        "description": "Run pure-absolute frames through auto-layout inference during mapping.",
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["fileKey"],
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
    // Ids and sibling indices are tracked as we go; nothing applies until
    // `finish`, so both walk forward by hand instead of rereading the
    // unchanged document on every insert.
    let mut next = next_node_id(host.document());
    let mut last_index: BTreeMap<NodeId, FracIndex> = BTreeMap::new();

    // 1. Tokens, onto the #theme node, created first when the document has
    //    none, which a brand-new file does not.
    if !result.tokens.is_empty() {
        let theme_node = ensure_theme_node(host, &mut next, &mut last_index, &mut ops, &mut diff);
        for (ns, name, value) in &result.tokens {
            let key = doc::Theme::property(*ns, name);
            write_token(host, theme_node, &key, value, &mut ops, &mut diff);
        }
    }

    // 2. Components, as #component definitions. A name that already exists
    //    gets its source replaced (a re-import updates, never duplicates).
    let mut components = 0usize;
    for component in &result.components {
        write_component(
            host,
            &component.name,
            &component.source,
            &mut next,
            &mut last_index,
            &mut ops,
            &mut diff,
        );
        components += 1;
    }

    // 3. The page: a #page node, the imported tree under it.
    let page_name = args
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .unwrap_or(&result.page.name);
    let page = create_page_node(
        host,
        page_name,
        &mut next,
        &mut last_index,
        &mut ops,
        &mut diff,
    );

    let mut nodes = 0usize;
    let mut stack: Vec<(NodeId, &doc::jsx::Node)> = vec![(page, &result.page.root)];
    while let Some((parent, source)) = stack.pop() {
        let node = insert_node_props(
            host,
            parent,
            source.props(),
            &mut next,
            &mut last_index,
            &mut ops,
            &mut diff,
        );
        nodes += 1;
        for child in source.children().iter().rev() {
            stack.push((node, child));
        }
    }

    // 4. The report, on the root, pre-capped (see the module docs).
    write_report(host, &result.report, &mut ops, &mut diff);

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

pub(super) fn import_figma<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let raw_key =
        args.get("fileKey")
            .and_then(Value::as_str)
            .ok_or(ToolError::MissingParameter {
                parameter: "fileKey",
            })?;
    let file_key = import::figma::file_key(raw_key).ok_or_else(|| ToolError::BadParameter {
        parameter: "fileKey",
        expected: "a Figma file URL (/file/... or /design/...) or bare alphanumeric file key",
        got: raw_key.to_owned(),
    })?;
    let convert_auto_layout = args
        .get("convertAutoLayout")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let page_filter = args
        .get("pageName")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty());

    let prepared = host.fetch_figma(&file_key, convert_auto_layout)?;
    let selected_pages: Vec<&import::figma::Page> = match page_filter {
        Some(wanted) => {
            let matched: Vec<_> = prepared
                .pages
                .iter()
                .filter(|page| page.name == wanted)
                .collect();
            if matched.is_empty() {
                return Err(ToolError::BadParameter {
                    parameter: "pageName",
                    expected: "a page name present in the Figma file",
                    got: wanted.to_owned(),
                });
            }
            matched
        }
        None => prepared.pages.iter().collect(),
    };

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let mut next = next_node_id(host.document());
    let mut last_index: BTreeMap<NodeId, FracIndex> = BTreeMap::new();

    if !prepared.tokens.is_empty() {
        let theme_node = ensure_theme_node(host, &mut next, &mut last_index, &mut ops, &mut diff);
        for (key, value) in &prepared.tokens {
            write_token(host, theme_node, key, value, &mut ops, &mut diff);
        }
    }

    let mut components = 0usize;
    for component in &prepared.components {
        write_component(
            host,
            &component.name,
            &component.source,
            &mut next,
            &mut last_index,
            &mut ops,
            &mut diff,
        );
        components += 1;
    }

    let mut pages = Vec::with_capacity(selected_pages.len());
    let mut nodes = 0usize;
    for page in selected_pages {
        let page_id = create_page_node(
            host,
            &page.name,
            &mut next,
            &mut last_index,
            &mut ops,
            &mut diff,
        );
        pages.push(page_id);
        for frame in &page.frames {
            let mut stack: Vec<(NodeId, &import::figma::WireNode)> = vec![(page_id, frame)];
            while let Some((parent, wire)) = stack.pop() {
                let node = insert_node_props(
                    host,
                    parent,
                    wire.props.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                    &mut next,
                    &mut last_index,
                    &mut ops,
                    &mut diff,
                );
                nodes += 1;
                for child in wire.children.iter().rev() {
                    stack.push((node, child));
                }
            }
        }
    }

    write_report(host, &prepared.report, &mut ops, &mut diff);

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "fileKey": file_key,
            "name": prepared.name,
            "pages": pages,
            "nodes": nodes,
            "components": components,
            "tokens": prepared.tokens.len(),
            "counts": import::serial::counts(&prepared.report),
            "headline": prepared.report.headline(),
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

fn ensure_theme_node<H: Host>(
    host: &mut H,
    next: &mut NodeId,
    last_index: &mut BTreeMap<NodeId, FracIndex>,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) -> NodeId {
    if let Some(node) = theme_node(host.document()) {
        return node;
    }
    let node = *next;
    *next += 1;
    let index = next_index(host.document(), last_index, ROOT_NODE);
    diff.push(Change::CreateNode {
        node,
        parent: ROOT_NODE,
    });
    diff.push(Change::SetProperty {
        node,
        key: "tag".to_owned(),
        from: None,
        to: doc::Theme::NODE_TAG.to_owned(),
    });
    let s = stamp(host);
    ops.push(Op::InsertNode {
        node,
        parent: ROOT_NODE,
        index,
        stamp: s,
    });
    ops.push(Op::SetProperty {
        node,
        key: "tag".to_owned(),
        value: doc::Theme::NODE_TAG.to_owned(),
        stamp: s,
    });
    node
}

fn write_token<H: Host>(
    host: &mut H,
    theme_node: NodeId,
    key: &str,
    value: &str,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) {
    diff.push(Change::SetProperty {
        node: theme_node,
        key: key.to_owned(),
        from: host.document().get(theme_node, key).map(ToOwned::to_owned),
        to: value.to_owned(),
    });
    ops.push(Op::SetProperty {
        node: theme_node,
        key: key.to_owned(),
        value: value.to_owned(),
        stamp: stamp(host),
    });
}

fn write_component<H: Host>(
    host: &mut H,
    name: &str,
    source: &str,
    next: &mut NodeId,
    last_index: &mut BTreeMap<NodeId, FracIndex>,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) {
    let existing = host.document().children(ROOT_NODE).into_iter().find(|n| {
        host.document().get(*n, "tag") == Some("#component")
            && host.document().get(*n, "prop:name") == Some(name)
    });
    let node = match existing {
        Some(node) => node,
        None => {
            let node = *next;
            *next += 1;
            let index = next_index(host.document(), last_index, ROOT_NODE);
            diff.push(Change::CreateNode {
                node,
                parent: ROOT_NODE,
            });
            diff.push(Change::SetProperty {
                node,
                key: "tag".to_owned(),
                from: None,
                to: "#component".to_owned(),
            });
            diff.push(Change::SetProperty {
                node,
                key: "prop:name".to_owned(),
                from: None,
                to: name.to_owned(),
            });
            let s = stamp(host);
            ops.push(Op::InsertNode {
                node,
                parent: ROOT_NODE,
                index,
                stamp: s,
            });
            ops.push(Op::SetProperty {
                node,
                key: "tag".to_owned(),
                value: "#component".to_owned(),
                stamp: s,
            });
            ops.push(Op::SetProperty {
                node,
                key: "prop:name".to_owned(),
                value: name.to_owned(),
                stamp: s,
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
        to: source.to_owned(),
    });
    ops.push(Op::SetProperty {
        node,
        key: "prop:source".to_owned(),
        value: source.to_owned(),
        stamp: stamp(host),
    });
}

fn create_page_node<H: Host>(
    host: &mut H,
    page_name: &str,
    next: &mut NodeId,
    last_index: &mut BTreeMap<NodeId, FracIndex>,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) -> NodeId {
    let page = *next;
    *next += 1;
    let page_index = next_index(host.document(), last_index, ROOT_NODE);
    diff.push(Change::CreateNode {
        node: page,
        parent: ROOT_NODE,
    });
    let page_stamp = stamp(host);
    ops.push(Op::InsertNode {
        node: page,
        parent: ROOT_NODE,
        index: page_index,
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
        diff.push(Change::SetProperty {
            node: page,
            key: key.to_owned(),
            from: None,
            to: value.to_owned(),
        });
        ops.push(Op::SetProperty {
            node: page,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: page_stamp,
        });
    }
    page
}

fn insert_node_props<'a, H: Host>(
    host: &mut H,
    parent: NodeId,
    props: impl Iterator<Item = (&'a str, &'a str)>,
    next: &mut NodeId,
    last_index: &mut BTreeMap<NodeId, FracIndex>,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) -> NodeId {
    let node = *next;
    *next += 1;
    let index = next_index(host.document(), last_index, parent);
    let s = stamp(host);
    diff.push(Change::CreateNode { node, parent });
    ops.push(Op::InsertNode {
        node,
        parent,
        index,
        stamp: s,
    });
    for (key, value) in props {
        diff.push(Change::SetProperty {
            node,
            key: key.to_owned(),
            from: None,
            to: value.to_owned(),
        });
        ops.push(Op::SetProperty {
            node,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: s,
        });
    }
    node
}

fn write_report<H: Host>(
    host: &mut H,
    report: &import::report::Report,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
) {
    let stored = import::serial::to_string(report);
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
}

fn next_index(
    doc: &crdt::Document,
    last: &mut BTreeMap<NodeId, FracIndex>,
    parent: NodeId,
) -> FracIndex {
    let index = match last.get(&parent) {
        Some(prev) => FracIndex::between(Some(prev), None),
        None => append_index(doc, parent),
    };
    last.insert(parent, index.clone());
    index
}

fn theme_node(doc: &crdt::Document) -> Option<NodeId> {
    doc.children(ROOT_NODE)
        .into_iter()
        .find(|node| doc.get(*node, "tag") == Some(doc::Theme::NODE_TAG))
}
