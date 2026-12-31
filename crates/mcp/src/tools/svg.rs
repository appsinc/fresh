//! `paste_svg`: the system-clipboard paste, over MCP (D-020).
//!
//! A person pastes raw `<svg>` markup onto the canvas and gets an svg node;
//! an agent has no clipboard, so its equivalent takes the source as an
//! argument and mints the same node through the same reader
//! (`doc::jsx::svg`): the tag, the markup verbatim, the root attributes as
//! props, and a box from the markup's own `width`/`height`/`viewBox` (the
//! desktop additionally asks the rasteriser's preflight, which agrees for
//! any source that declares its size). Recolour afterwards is a class
//! write: `fill-*`/`stroke-*` through `set_properties` or the inspector.

use serde_json::{Value, json};

use super::document::{append_index, finish, live, next_node_id, node_arg, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::Op;

/// The descriptor, registered beside the other document writes.
pub(crate) fn tool() -> Tool {
    Tool {
        name: "paste_svg",
        mutates: true,
        scope: Scope::Document,
        description: "Create an svg node under a parent from raw <svg> markup, the \
                      agent's half of pasting a vector onto the canvas. The markup is \
                      stored verbatim and rasterised by the client; recolour it by \
                      writing fill-* or stroke-* classes. Capped at 64 KiB of source; \
                      bigger artwork belongs in upload_asset as an .svg file. The \
                      node is sized from the markup's width/height or viewBox. \
                      Refused when the text is not a lone <svg> element, or when it \
                      carries content the file could not serialise ({ or }, <style>, \
                      <script>, processing instructions).",
        input_schema: json!({
            "type": "object",
            "properties": {
                "parent": { "type": "integer" },
                "source": { "type": "string", "description": "The <svg>...</svg> markup. An XML prologue is tolerated and dropped." },
                "name": { "type": "string", "default": "Vector", "description": "The layer's name." },
                "dryRun": { "type": "boolean", "default": false },
            },
            "required": ["parent", "source"],
            "additionalProperties": false,
        }),
    }
}

pub(super) fn paste_svg<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let parent = node_arg(args, "parent")?;
    if parent != 0 {
        live(host.document(), parent)?;
    }
    let source = args
        .get("source")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter {
            parameter: "source",
        })?;
    let Some(svg) = doc::jsx::svg::read(source) else {
        return Err(ToolError::BadParameter {
            parameter: "source",
            expected: "a lone <svg> element under 64 KiB, with no braces, <style>, \
                       <script> or processing instructions inside",
            got: source.chars().take(40).collect(),
        });
    };

    let mut props = svg.props();
    props.push((
        "prop:name".to_owned(),
        args.get("name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or("Vector")
            .to_owned(),
    ));
    // 24 when the markup declares no size at all: an icon's conventional
    // box, and the same last resort the desktop paste uses.
    let (w, h) = svg.intrinsic_size().unwrap_or((24.0, 24.0));
    props.push((
        "class".to_owned(),
        format!("w-[{}px] h-[{}px]", w.round() as i64, h.round() as i64),
    ));

    let node = next_node_id(host.document());
    let index = append_index(host.document(), parent);
    let mut diff = Diff::new();
    diff.push(Change::CreateNode { node, parent });
    let mut ops = vec![Op::InsertNode {
        node,
        parent,
        index,
        stamp: stamp(host),
    }];
    for (key, value) in props {
        diff.push(Change::SetProperty {
            node,
            key: key.clone(),
            from: None,
            to: value.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key,
            value,
            stamp: stamp(host),
        });
    }

    // The id and nothing else: the agent has the markup already, and
    // echoing it back would spend its context on bytes it sent us.
    finish(host, ops, diff, args, json!({ "node": node }))
}
