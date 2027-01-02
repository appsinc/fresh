//! The document tools: the node tree an agent reads and edits.
//!
//! Split from the workspace half when `tools.rs` outgrew one file. The
//! registry in `super` is still the only list; these are its entries.
//!
//! **Intent, not primitives** (`0009-mcp-surface.md`). The set is closed:
//! adding one is a decision, because every tool is something an agent will
//! lean on and we will have to keep behaving the same way forever.
//!
//! What is deliberately *not* here yet, and why — so the gaps read as choices
//! rather than oversights:
//!
//! - `add_breakpoint_variant`: responsive breakpoint variants do not exist
//!   in the tree yet. A tool that pretends to apply them would be a tool that
//!   lies.
//! - `generate_image`, `generate_svg` — **we never call a model** (D-036). If
//!   these ever exist they are the agent's own generation being placed, not
//!   ours being invoked.
//! - `create_component`, `apply_preset` — `crates/doc` can expand components,
//!   but nothing yet stores a component *library* for a tool to add to.

use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::{FracIndex, NodeId, Op, Stamp};
use serde_json::{Value, json};

/// The document tools, reads first — an agent that mutates before it looks
/// is the one that wrecks a file.
#[must_use]
pub fn all() -> Vec<Tool> {
    let mut out = vec![
        Tool {
            name: "get_document",
            mutates: false,
            scope: Scope::Document,
            description: "The resolved node tree: every live node, its parent, and its \
                          properties. Start here — read before you write.",
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        Tool {
            name: "get_node",
            mutates: false,
            scope: Scope::Document,
            description: "One node with its properties and children.",
            input_schema: json!({
                "type": "object",
                "properties": { "node": { "type": "integer", "description": "Node id." } },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "get_tokens",
            mutates: false,
            scope: Scope::Document,
            description: "The design token set this document is built against — colours, \
                          spacing, type. Style with these names, never with raw values.",
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        Tool {
            name: "replace_colour",
            mutates: true,
            scope: Scope::Document,
            description: "Rebind every use of one colour across the given nodes and their \
                          subtrees to a theme token: bg, text, border, gradient stops, \
                          hover states included. The MCP half of the inspector's Selection \
                          colours replace. Pass dryRun to preview.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "nodes": {
                        "description": "A node id, or a list of root node ids.",
                    },
                    "from": {
                        "type": "object",
                        "description": "{\"token\": name} for a bound colour, {\"value\": \"#RRGGBB\"} for an arbitrary one.",
                    },
                    "to": { "type": "string", "description": "The colour token to bind to." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["nodes", "from", "to"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "set_properties",
            mutates: true,
            scope: Scope::Document,
            description: "Set one or more properties on a node, as one undoable step. \
                          Pass dryRun to see the diff without applying it.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "properties": {
                        "type": "object",
                        "description": "Property name to value.",
                        "additionalProperties": { "type": "string" },
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node", "properties"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_frame",
            mutates: true,
            scope: Scope::Document,
            description: "Create a frame under a parent, optionally with properties. \
                          Frames are the structural unit; everything else lives inside one.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "parent": { "type": "integer" },
                    "properties": { "type": "object", "additionalProperties": { "type": "string" } },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["parent"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_text",
            mutates: true,
            scope: Scope::Document,
            description: "Create a text layer under a parent. Takes the words; the tag and \
                          the class are this tool's job. Use it rather than create_frame \
                          with a tag: a node tagged anything else is not a text node, and \
                          one with no words lays out at zero height.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "parent": { "type": "integer" },
                    "text": { "type": "string" },
                    "properties": {
                        "type": "object",
                        "description": "Extra properties, such as a class string.",
                        "additionalProperties": { "type": "string" },
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["parent", "text"],
                "additionalProperties": false,
            }),
        },
        super::svg::tool(),
        Tool {
            name: "resize_node",
            mutates: true,
            scope: Scope::Document,
            description: "Set a node's width or height in pixels. Writes the arbitrary \
                          length the class string carries, which is what the canvas and \
                          the exported JSX both read. Omit one to leave that axis alone.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "width": { "type": "number", "minimum": 1 },
                    "height": { "type": "number", "minimum": 1 },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "duplicate_node",
            mutates: true,
            scope: Scope::Document,
            description: "Copy a node and everything inside it, placing the copy next to \
                          the original. Deep: a copy without its children is an empty box \
                          where the thing was.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "group_nodes",
            mutates: true,
            scope: Scope::Document,
            description: "Wrap sibling nodes in a new frame, where the first of them was. \
                          Refuses nodes from different parents: a group spanning parents \
                          moves nodes out of frames they were deliberately put in.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "nodes": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 2,
                    },
                    "name": { "type": "string", "default": "Group" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["nodes"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "list_pages",
            mutates: false,
            scope: Scope::Document,
            description: "The document's pages, in order. A page is the level a layer \
                          tree is rooted at, and each one writes its own JSX file.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_page",
            mutates: true,
            scope: Scope::Document,
            description: "Add a page. Its layers are its children, and it serialises to \
                          a file of its own.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "Page" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_component",
            mutates: true,
            scope: Scope::Document,
            description: "Make a component out of a node's subtree and leave an instance \
                          of it in the node's place. The node keeps its id; its children \
                          become the component's.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "name": {
                        "type": "string",
                        "description": "Capitalised, unique. Defaults to the layer's name.",
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "place_instance",
            mutates: true,
            scope: Scope::Document,
            description: "Place an instance of a declared component under a parent.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "parent": { "type": "integer" },
                    "component": { "type": "string" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["parent", "component"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "detach_node",
            mutates: true,
            scope: Scope::Document,
            description: "Turn an instance back into the layers its component draws. The \
                          node keeps its id and stops following the component.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "search_nodes",
            mutates: false,
            scope: Scope::Document,
            description: "Find nodes by name or text content, case-insensitive. Returns \
                          ids and names, not subtrees: fetch the one you want with \
                          get_node. Capped at 50 matches — `total` beside `count` says \
                          when the cap bit, so a truncated result cannot look complete.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": {
                        "type": "integer",
                        "default": 50,
                        "maximum": 50,
                        "description": "At most this many matches, hard-capped at 50.",
                    },
                },
                "required": ["query"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "get_jsx",
            mutates: false,
            scope: Scope::Document,
            description: "One node's subtree as JSX source, byte-identical to \
                          what the client's Copy as JSX copies and what a commit \
                          would write. For structure, use get_node instead.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "move_node",
            mutates: true,
            scope: Scope::Document,
            description: "Reparent a node, or reorder it among its siblings. Identity \
                          survives the move, so references and comments follow it. \
                          Every frame is auto layout, so a node's position among its \
                          siblings is its position on the canvas: pass `before` to put \
                          it ahead of a particular sibling, or omit it to append.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "parent": { "type": "integer" },
                    "before": {
                        "type": "integer",
                        "description": "A child of `parent` to land immediately before. \
                                        A sibling rather than an index, because an index \
                                        another edit has already shifted is a silent \
                                        mistake and a missing sibling is a clear one.",
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node", "parent"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "remove_node",
            mutates: true,
            scope: Scope::Document,
            description: "Remove a node and its descendants. Removal is permanent — undo \
                          re-creates under a new id rather than resurrecting this one.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
    ];
    out.extend(super::reads::tools());
    out.extend(super::theme::tools());
    out
}

/// Run a tool by name.
///
/// # Errors
/// [`ToolError`], structured so the caller can branch on it.
pub fn call<H: Host>(host: &mut H, name: &str, args: &Value) -> Result<ToolResult, ToolError> {
    match name {
        "get_document" => super::reads::get_document(host),
        "get_node" => super::reads::get_node(host, args),
        "get_tokens" => super::theme::get_tokens(host),
        "search_nodes" => super::reads::search_nodes(host, args),
        "select_same" => super::reads::select_same(host, args),
        "get_jsx" => super::reads::get_jsx(host, args),
        "list_pages" => super::pages::list_pages(host),
        "create_page" => super::pages::create_page(host, args),
        "create_component" => super::components::create_component(host, args),
        "place_instance" => super::components::place_instance(host, args),
        "detach_node" => super::components::detach_node(host, args),
        "set_properties" => set_properties(host, args),
        "create_frame" => create_frame(host, args),
        "create_text" => create_text(host, args),
        "paste_svg" => super::svg::paste_svg(host, args),
        "resize_node" => resize_node(host, args),
        "duplicate_node" => super::structure::duplicate_node(host, args),
        "group_nodes" => super::structure::group_nodes(host, args),
        "set_token" => super::theme::set_token(host, args),
        "remove_token" => super::theme::remove_token(host, args),
        "rename_token" => super::theme::rename_token(host, args),
        "replace_colour" => super::colour::replace_colour(host, args),
        "move_node" => move_node(host, args),
        "remove_node" => remove_node(host, args),
        "place_image" => super::assets::place_image(host, args),
        "convert_to_auto_layout" => super::autolayout::convert_to_auto_layout(host, args),
        "set_interaction" => super::proto::set_interaction(host, args),
        "list_flows" => super::proto::list_flows(host, args),
        "interaction_report" => super::proto::interaction_report(host, args),
        "import_paper" => super::import::import_paper(host, args),
        "import_figma" => super::import::import_figma(host, args),
        "import_report" => super::import::import_report(host),
        "export_tokens" | "check_a11y" => {
            super::invite_ready::call(host, name, args).unwrap_or_else(|| Err(unknown(name)))
        }
        // Unknown here is not unknown everywhere — `super::call` tries the
        // workspace half next, and only it can say a name is nobody's.
        _ => super::creative::call(host, name, args).unwrap_or_else(|| Err(unknown(name))),
    }
}

/// The error for a name this half does not serve.
pub(crate) fn unknown(name: &str) -> ToolError {
    ToolError::BadParameter {
        parameter: "name",
        expected: "a known tool",
        got: format!("{name:?}"),
    }
}

// ---- writes ----------------------------------------------------------------

fn set_properties<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let properties =
        args.get("properties")
            .and_then(Value::as_object)
            .ok_or(ToolError::MissingParameter {
                parameter: "properties",
            })?;

    let mut diff = Diff::new();
    let mut ops = Vec::with_capacity(properties.len());
    // Sorted, so the same call produces the same diff every time — an agent
    // diffing two previews should not see map iteration order.
    let mut entries: Vec<_> = properties.iter().collect();
    entries.sort_by_key(|(k, _)| k.as_str());

    for (key, value) in entries {
        let value = value.as_str().ok_or(ToolError::BadParameter {
            parameter: "properties",
            expected: "string values",
            got: value.to_string(),
        })?;
        diff.push(Change::SetProperty {
            node,
            key: key.clone(),
            from: host.document().get(node, key).map(ToOwned::to_owned),
            to: value.to_owned(),
        });
        ops.push(Op::SetProperty {
            node,
            key: key.clone(),
            value: value.to_owned(),
            stamp: stamp(host),
        });
    }

    finish(host, ops, diff, args, json!({ "node": node }))
}

/// Set a node's width or height.
///
/// **The class string, not a separate property.** A node's size *is* its
/// class (0034): writing a width anywhere else would be a size the serialised
/// JSX does not carry, so the design and the code it exports would disagree
/// about how wide the thing is.
fn resize_node<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let axis = |name: &'static str| -> Option<f64> { args.get(name).and_then(Value::as_f64) };
    let (width, height) = (axis("width"), axis("height"));
    if width.is_none() && height.is_none() {
        return Err(ToolError::BadParameter {
            parameter: "width",
            expected: "a width, a height, or both",
            got: "neither".to_owned(),
        });
    }

    let current = host.document().get(node, "class").unwrap_or_default();
    let mut kept: Vec<String> = current
        .split_whitespace()
        .filter(|c| {
            let sized = |p: &str| c.starts_with(p) && c.ends_with("px]");
            !(width.is_some() && sized("w-[") || height.is_some() && sized("h-["))
        })
        .map(ToOwned::to_owned)
        .collect();
    if let Some(w) = width {
        kept.push(format!("w-[{}px]", w.round() as i64));
    }
    if let Some(h) = height {
        kept.push(format!("h-[{}px]", h.round() as i64));
    }

    let mut forwarded = args.clone();
    if let Some(object) = forwarded.as_object_mut() {
        object.remove("width");
        object.remove("height");
        object.insert("properties".to_owned(), json!({ "class": kept.join(" ") }));
    }
    set_properties(host, &forwarded)
}

/// Create a text layer.
///
/// **A thin wrapper over [`create_frame`], and worth existing.** A text node is
/// a node tagged `#text` carrying a `text` property, and getting either wrong
/// produces something that is in the layer tree and invisible on the canvas:
/// the wrong tag draws a frame glyph on a layer calling itself text, and no
/// content lays out at zero height. Both of those are mistakes I made by hand
/// before this tool existed, which is the argument for encoding them once.
fn create_text<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "text",
            expected: "the words the layer says",
            got: "nothing".to_owned(),
        })?;

    let mut properties = args
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    properties.insert("tag".to_owned(), Value::String("#text".to_owned()));
    properties.insert("text".to_owned(), Value::String(text.to_owned()));
    properties
        .entry("prop:name".to_owned())
        .or_insert_with(|| Value::String("Text".to_owned()));
    // A colour, so the words are not painted the shade of the box behind them.
    properties
        .entry("class".to_owned())
        .or_insert_with(|| Value::String("text-ink".to_owned()));

    let mut forwarded = args.clone();
    if let Some(object) = forwarded.as_object_mut() {
        object.insert("properties".to_owned(), Value::Object(properties));
        object.remove("text");
    }
    create_frame(host, &forwarded)
}

fn create_frame<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let parent = node_arg(args, "parent")?;
    // The root is id 0 and is not a node anybody inserted, so it is allowed to
    // be absent from the document while still being a valid parent.
    if parent != 0 {
        live(host.document(), parent)?;
    }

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

    if let Some(properties) = args.get("properties").and_then(Value::as_object) {
        let mut entries: Vec<_> = properties.iter().collect();
        entries.sort_by_key(|(k, _)| k.as_str());
        for (key, value) in entries {
            let value = value.as_str().ok_or(ToolError::BadParameter {
                parameter: "properties",
                expected: "string values",
                got: value.to_string(),
            })?;
            diff.push(Change::SetProperty {
                node,
                key: key.clone(),
                from: None,
                to: value.to_owned(),
            });
            ops.push(Op::SetProperty {
                node,
                key: key.clone(),
                value: value.to_owned(),
                stamp: stamp(host),
            });
        }
    }

    finish(host, ops, diff, args, json!({ "node": node }))
}

fn move_node<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    let parent = node_arg(args, "parent")?;
    live(host.document(), node)?;
    if parent != 0 {
        live(host.document(), parent)?;
    }

    // A node cannot be moved inside its own subtree. The CRDT would accept the
    // ops and the tree would stop being a tree.
    if parent == node || descends_from(host.document(), parent, node) {
        return Err(ToolError::WouldCycle { node, parent });
    }

    let from_parent = host.document().placement(node).map_or(0, |(p, _)| p);
    let index = match args.get("before").and_then(Value::as_u64) {
        Some(before) => before_index(host.document(), parent, before, node)?,
        None => append_index(host.document(), parent),
    };
    let mut diff = Diff::new();
    diff.push(Change::MoveNode {
        node,
        from_parent,
        to_parent: parent,
    });

    let ops = vec![Op::MoveNode {
        node,
        parent,
        index,
        stamp: stamp(host),
    }];
    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": node, "parent": parent }),
    )
}

fn remove_node<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let descendants = subtree(host.document(), node);
    let mut diff = Diff::new();
    diff.push(Change::RemoveNode {
        node,
        descendants: descendants.len(),
    });

    // Only the node itself: the CRDT treats a removed parent's subtree as
    // detached, and tombstoning each descendant separately would make undo
    // re-create them individually under new ids.
    let ops = vec![Op::RemoveNode {
        node,
        stamp: stamp(host),
    }];
    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": node, "descendants": descendants.len() }),
    )
}

// ---- shared ----------------------------------------------------------------

/// Apply, or preview. The single place `dryRun` is honoured, so a tool cannot
/// forget to support it.
pub(crate) fn finish<H: Host>(
    host: &mut H,
    ops: Vec<Op>,
    diff: Diff,
    args: &Value,
    applied: Value,
) -> Result<ToolResult, ToolError> {
    if args.get("dryRun").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(ToolResult::previewed(diff));
    }
    host.apply(&ops)
        .map_err(|e| ToolError::HostRefused { message: e.message })?;
    Ok(ToolResult::applied(applied, diff))
}

pub(crate) fn stamp<H: Host>(host: &mut H) -> Stamp {
    Stamp::new(host.next_lamport(), host.actor())
}

pub(super) fn node_arg(args: &Value, name: &'static str) -> Result<NodeId, ToolError> {
    let value = args
        .get(name)
        .ok_or(ToolError::MissingParameter { parameter: name })?;
    value.as_u64().ok_or_else(|| ToolError::BadParameter {
        parameter: name,
        expected: "an integer node id",
        got: value.to_string(),
    })
}

/// A node that exists and has not been removed.
pub(super) fn live(doc: &crdt::Document, node: NodeId) -> Result<(), ToolError> {
    if doc.is_removed(node) {
        return Err(ToolError::NodeRemoved { node });
    }
    if !doc.nodes().contains(&node) {
        return Err(ToolError::NoSuchNode { node });
    }
    Ok(())
}

/// Ids are allocated by the host's document rather than by the caller, so two
/// agents cannot pick the same one.
pub(super) fn next_node_id(doc: &crdt::Document) -> NodeId {
    doc.nodes().iter().copied().max().unwrap_or(0) + 1
}

/// The index that lands a node immediately before `before`, among `parent`'s
/// children.
///
/// **A sibling, not an ordinal.** An index that another edit has already
/// shifted is a silent mistake; a sibling that is not there is a clear one,
/// and this says so.
fn before_index(
    doc: &crdt::Document,
    parent: NodeId,
    before: u64,
    moving: NodeId,
) -> Result<FracIndex, ToolError> {
    let siblings: Vec<NodeId> = doc
        .children(parent)
        .into_iter()
        .filter(|child| *child != moving)
        .collect();
    let at = siblings
        .iter()
        .position(|child| *child == before)
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "before",
            expected: "a child of `parent`",
            got: before.to_string(),
        })?;
    let low = at
        .checked_sub(1)
        .and_then(|previous| siblings.get(previous))
        .and_then(|node| doc.placement(*node))
        .map(|(_, index)| index);
    let high = doc.placement(before).map(|(_, index)| index);
    Ok(FracIndex::between(low.as_ref(), high.as_ref()))
}

pub(super) fn append_index(doc: &crdt::Document, parent: NodeId) -> FracIndex {
    let siblings = doc.children(parent);
    let last = siblings
        .last()
        .and_then(|n| doc.placement(*n))
        .map(|(_, i)| i);
    FracIndex::between(last.as_ref(), None)
}

fn descends_from(doc: &crdt::Document, candidate: NodeId, ancestor: NodeId) -> bool {
    let mut current = candidate;
    // Bounded by the node count, so a cycle already in the tree cannot hang us.
    for _ in 0..doc.nodes().len().saturating_add(1) {
        match doc.placement(current) {
            Some((parent, _)) if parent == ancestor => return true,
            Some((parent, _)) => current = parent,
            None => return false,
        }
    }
    false
}

pub(super) fn subtree(doc: &crdt::Document, root: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack = doc.children(root);
    while let Some(node) = stack.pop() {
        if doc.is_removed(node) {
            continue;
        }
        found.push(node);
        stack.extend(doc.children(node));
    }
    found
}
