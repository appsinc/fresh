//! Code export and HTML/CSS/Tailwind snippet import MCP tools (Wave 1).
//!
//! Split from `creative.rs` to keep every module well below the 800-line cap.

use std::collections::BTreeMap;

use codegen::{CodeTarget, EmitOptions, SnippetNode};
use crdt::{FracIndex, NodeId, Op};
use serde_json::{Value, json};

use super::document::{append_index, finish, live, next_node_id, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};

#[must_use]
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "export_code",
            mutates: false,
            scope: Scope::Document,
            description: "Emit production code for a node subtree (or the whole document) in \
                          React + Tailwind, HTML + CSS, HTML + Tailwind, SwiftUI, W3C DTCG \
                          design tokens, or WGSL shader source, along with box-model metrics.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Root node id (defaults to 0)." },
                    "target": {
                        "type": "string",
                        "enum": [
                            "react_tailwind",
                            "html_css",
                            "html_tailwind",
                            "swiftui",
                            "tokens_dtcg",
                            "wgsl"
                        ],
                        "description": "Code emission target.",
                    },
                    "max_bytes": { "type": "integer", "minimum": 1, "description": "Byte budget cap." },
                    "max_depth": { "type": "integer", "minimum": 1, "description": "Tree depth cap." },
                    "component_name": { "type": "string", "description": "Optional exported component name." },
                },
                "required": ["target"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "import_html_snippet",
            mutates: true,
            scope: Scope::Document,
            description: "Parse an HTML, inline CSS, <style>, or Tailwind/JSX snippet and insert \
                          its nodes under a parent node via CRDT ops. Supports dryRun previews.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "parent": { "type": "integer", "description": "Parent node id (defaults to 0)." },
                    "html": { "type": "string", "description": "HTML/CSS/Tailwind snippet source." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["html"],
                "additionalProperties": false,
            }),
        },
    ]
}

pub(super) fn export_code<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let root = optional_parent_or_root(host, args, "node")?;

    let target_raw =
        args.get("target")
            .and_then(Value::as_str)
            .ok_or(ToolError::MissingParameter {
                parameter: "target",
            })?;
    let target = CodeTarget::parse(target_raw).ok_or_else(|| ToolError::BadParameter {
        parameter: "target",
        expected: "one of react_tailwind, html_css, html_tailwind, swiftui, tokens_dtcg, wgsl",
        got: target_raw.to_owned(),
    })?;

    let mut opts = EmitOptions::default();
    if let Some(v) = args.get("max_bytes") {
        let n = v
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or_else(|| ToolError::BadParameter {
                parameter: "max_bytes",
                expected: "a positive integer",
                got: v.to_string(),
            })?;
        opts.max_bytes = n as usize;
    }
    if let Some(v) = args.get("max_depth") {
        let n = v
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or_else(|| ToolError::BadParameter {
                parameter: "max_depth",
                expected: "a positive integer",
                got: v.to_string(),
            })?;
        opts.max_depth = n as usize;
    }
    if let Some(v) = args.get("component_name") {
        let name = v.as_str().ok_or_else(|| ToolError::BadParameter {
            parameter: "component_name",
            expected: "a string",
            got: v.to_string(),
        })?;
        if !name.trim().is_empty() {
            opts.component_name = Some(name.to_owned());
        }
    }

    let output = codegen::emit(host.document(), root, target, &opts);
    let box_model = codegen::box_model_summary(host.document(), root);

    Ok(ToolResult::read(json!({
        "target": target_id(output.target),
        "language": output.language,
        "line_count": output.line_count,
        "truncated": output.truncated,
        "warnings": output.warnings,
        "box_model": box_model,
        "code": output.code,
    })))
}

pub(super) fn import_html_snippet<H: Host>(
    host: &mut H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let parent = optional_parent_or_root(host, args, "parent")?;

    let html_val = args
        .get("html")
        .ok_or(ToolError::MissingParameter { parameter: "html" })?;
    let html = html_val.as_str().ok_or_else(|| ToolError::BadParameter {
        parameter: "html",
        expected: "an HTML/CSS/Tailwind snippet string",
        got: html_val.to_string(),
    })?;

    let tree = codegen::import_html_snippet(html).map_err(|err| ToolError::BadParameter {
        parameter: "html",
        expected: "valid HTML, CSS, or Tailwind snippet",
        got: err.to_string(),
    })?;

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let mut created_ids = Vec::new();
    let mut next_id = next_node_id(host.document());
    let mut last_index: BTreeMap<NodeId, FracIndex> = BTreeMap::new();
    let mut last_version = 0_u64;

    for snippet in &tree.nodes {
        stage_snippet_node(
            host,
            parent,
            snippet,
            &mut next_id,
            &mut last_index,
            &mut created_ids,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
    }

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "parent": parent,
            "created_ids": created_ids,
            "count": created_ids.len(),
            "warnings": tree.warnings,
            "version": last_version,
        }),
    )
}

fn optional_parent_or_root<H: Host>(
    host: &H,
    args: &Value,
    parameter: &'static str,
) -> Result<NodeId, ToolError> {
    match args.get(parameter) {
        None => Ok(0),
        Some(v) => {
            let id = v.as_u64().ok_or_else(|| ToolError::BadParameter {
                parameter,
                expected: "an integer node id",
                got: v.to_string(),
            })?;
            if id != 0 {
                live(host.document(), id)?;
            }
            Ok(id)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stage_snippet_node<H: Host>(
    host: &mut H,
    parent: NodeId,
    snippet: &SnippetNode,
    next_id: &mut NodeId,
    last_index: &mut BTreeMap<NodeId, FracIndex>,
    created_ids: &mut Vec<NodeId>,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
    last_version: &mut u64,
) {
    let node = *next_id;
    *next_id += 1;
    created_ids.push(node);

    let index = next_index(host.document(), last_index, parent);
    let ins_stamp = stamp(host);
    *last_version = ins_stamp.lamport;

    diff.push(Change::CreateNode { node, parent });
    ops.push(Op::InsertNode {
        node,
        parent,
        index,
        stamp: ins_stamp,
    });

    let tag = if snippet.tag.is_empty() {
        "div"
    } else {
        snippet.tag.as_str()
    };
    push_prop(host, node, "tag", tag, ops, diff, last_version);

    if !snippet.name.is_empty() {
        push_prop(
            host,
            node,
            "prop:name",
            &snippet.name,
            ops,
            diff,
            last_version,
        );
    }
    if !snippet.classes.is_empty() {
        let joined = snippet.classes.join(" ");
        push_prop(host, node, "class", &joined, ops, diff, last_version);
    }
    if let Some(text) = &snippet.text
        && !text.is_empty()
    {
        push_prop(host, node, "text", text, ops, diff, last_version);
    }

    for child in &snippet.children {
        stage_snippet_node(
            host,
            node,
            child,
            next_id,
            last_index,
            created_ids,
            ops,
            diff,
            last_version,
        );
    }
}

fn push_prop<H: Host>(
    host: &mut H,
    node: NodeId,
    key: &str,
    value: &str,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
    last_version: &mut u64,
) {
    let s = stamp(host);
    *last_version = s.lamport;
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

const fn target_id(target: CodeTarget) -> &'static str {
    match target {
        CodeTarget::ReactTailwind => "react_tailwind",
        CodeTarget::HtmlCss => "html_css",
        CodeTarget::HtmlTailwind => "html_tailwind",
        CodeTarget::SwiftUI => "swiftui",
        CodeTarget::TokensDtcg => "tokens_dtcg",
        CodeTarget::Wgsl => "wgsl",
    }
}
