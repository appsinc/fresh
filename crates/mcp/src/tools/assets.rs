//! The asset tools (0045): bytes in, an image fill written.
//!
//! Two tools, one per half of the product. `upload_asset` is a workspace
//! tool: it decodes the payload, mints the content-addressed name
//! (`doc::assets`, the same function every other path calls), and stages the
//! bytes for the transport to carry out: R2 remotely, the cache and the
//! upload queue locally. `place_image` is a document tool: it writes the
//! `bg-[url(assets/<name>)]` class and the alt text, and never sees bytes.
//!
//! # Why `place_image` does not take bytes
//!
//! On the remote transport a document tool runs inside the file's Durable
//! Object, which has no workspace half to stage an upload through
//! (`Server`'s `NoWorkspace` is its honest shape). A `data:` form that
//! worked locally and failed remotely would split the one surface D-020
//! promises, so the bytes go through `upload_asset` first on both, and the
//! tool descriptions say so.

use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crate::workspace::{Command, Workspace};
use base64ct::{Base64, Encoding};
use crdt::Op;
use serde_json::{Value, json};

use super::document::{append_index, finish, live, next_node_id, node_arg, stamp};
use super::workspace::{file_of, refused, text};

/// The decoded cap: 4 MiB.
///
/// Smaller than the HTTP route's 10 MiB on purpose: a tool argument is paid
/// for out of the agent's own context, and 4 MiB of image is already some
/// five and a half million base64 characters. Anything bigger should reach
/// the API route directly, not travel through a conversation.
pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;

/// Both descriptors, document half first.
pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "place_image",
            mutates: true,
            scope: Scope::Document,
            description: "Give a node an image fill, or create an image node under a \
                          parent. Takes an asset name from upload_asset and writes the \
                          bg-[url(assets/<name>)] class (replacing any image fill the \
                          node already had) plus optional alt text. Pass `node` to fill \
                          an existing layer, or `parent` to create a 240x240 image frame \
                          to resize afterwards. Bytes go through upload_asset first; \
                          this tool never carries them.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Fill this existing node." },
                    "parent": { "type": "integer", "description": "Or create a new image frame under this one." },
                    "asset": { "type": "string", "description": "The name upload_asset returned." },
                    "alt": { "type": "string", "description": "What the image shows, for the exported page's accessibility." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["asset"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "upload_asset",
            mutates: true,
            scope: Scope::Workspace,
            description: "Upload image bytes for a file's assets, as base64 (a data: URL \
                          is accepted too). Capped at 4 MiB decoded, and mind your own \
                          budget well before that: the payload travels through your \
                          context, and 4 MiB of image is millions of characters. Types: \
                          png, jpeg, gif, webp, svg. Returns { name, size } only; place \
                          the image with place_image. The same bytes always get the same \
                          name, so re-uploading is free.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "File id from list_files." },
                    "data": { "type": "string", "description": "Base64 of the image bytes, or a data: URL." },
                    "contentType": { "type": "string", "description": "image/png, image/jpeg, image/gif, image/webp or image/svg+xml. Optional when `data` is a data: URL." },
                    "workspace": { "type": "string", "description": "Workspace id from list_workspaces. Omit to use the one you are in." },
                },
                "required": ["file", "data"],
                "additionalProperties": false,
            }),
        },
    ]
}

// ---- upload_asset (workspace half) ------------------------------------------

pub(super) fn upload_asset<W: Workspace>(
    host: &mut W,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    let raw = args
        .get("data")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter { parameter: "data" })?;

    // A data: URL carries its own type; a bare payload needs the argument.
    let (payload, url_type) = split_data_url(raw);
    let content_type = match text(args, "contentType").or(url_type) {
        Some(ct) => ct,
        None => {
            return Err(ToolError::MissingParameter {
                parameter: "contentType",
            });
        }
    };

    let bytes = Base64::decode_vec(payload).map_err(|_| ToolError::BadParameter {
        parameter: "data",
        expected: "base64, or a base64 data: URL",
        got: "something that does not decode".to_owned(),
    })?;
    if bytes.is_empty() {
        return Err(ToolError::BadParameter {
            parameter: "data",
            expected: "image bytes",
            got: "an empty payload".to_owned(),
        });
    }
    if bytes.len() > MAX_BYTES {
        return Err(ToolError::BadParameter {
            parameter: "data",
            expected: "at most 4 MiB decoded; send bigger images to POST /files/:id/assets",
            got: format!("{} bytes", bytes.len()),
        });
    }

    let Some(name) = doc::assets::name_for(&bytes, &content_type) else {
        return Err(ToolError::BadParameter {
            parameter: "contentType",
            expected: "image/png, image/jpeg, image/gif, image/webp or image/svg+xml",
            got: content_type,
        });
    };

    let size = bytes.len();
    host.stage(Command::UploadAsset {
        file: file.id,
        name: name.clone(),
        content_type,
        bytes,
    })
    .map_err(refused)?;

    // The name and the size, and nothing else: the agent's next step is
    // place_image, and echoing the payload back would spend its context on
    // bytes it already has.
    Ok(ToolResult::read(json!({ "name": name, "size": size })))
}

/// The payload and the content type of a `data:` URL, or the input unchanged.
fn split_data_url(raw: &str) -> (&str, Option<String>) {
    let Some(rest) = raw.strip_prefix("data:") else {
        return (raw, None);
    };
    let Some((header, payload)) = rest.split_once(',') else {
        return (raw, None);
    };
    let mime = header.split(';').next().unwrap_or_default();
    (payload, Some(mime.to_owned()))
}

// ---- place_image (document half) --------------------------------------------

pub(super) fn place_image<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let asset = args
        .get("asset")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter { parameter: "asset" })?;
    // Only a name the pipeline could have minted: anything else is a class
    // the canvas would try to fetch and the server would refuse.
    if !doc::assets::is_name(asset) {
        return Err(ToolError::BadParameter {
            parameter: "asset",
            expected: "a name from upload_asset (<32 hex>.<ext>)",
            got: asset.to_owned(),
        });
    }
    let alt = text(args, "alt");

    match (args.get("node"), args.get("parent")) {
        (Some(_), None) => fill_node(host, args, asset, alt),
        (None, Some(_)) => create_image(host, args, asset, alt),
        _ => Err(ToolError::BadParameter {
            parameter: "node",
            expected: "exactly one of `node` (fill it) or `parent` (create under it)",
            got: args.to_string(),
        }),
    }
}

/// Write the image fill onto an existing node.
fn fill_node<H: Host>(
    host: &mut H,
    args: &Value,
    asset: &str,
    alt: Option<String>,
) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let current = host.document().get(node, "class").unwrap_or_default();
    // One image fill per node: the subset carries one url(), so a standing
    // one is replaced rather than joined.
    let mut kept: Vec<&str> = current
        .split_whitespace()
        .filter(|token| doc::assets::name_in_class(token).is_none())
        .collect();
    let class_token = doc::assets::class_for(asset);
    kept.push(&class_token);
    let class = kept.join(" ");

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    push_set(host, &mut ops, &mut diff, node, "class", &class);
    if let Some(alt) = &alt {
        push_set(host, &mut ops, &mut diff, node, "prop:alt", alt);
    }

    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": node, "class": class_token }),
    )
}

/// Create an image frame under a parent.
fn create_image<H: Host>(
    host: &mut H,
    args: &Value,
    asset: &str,
    alt: Option<String>,
) -> Result<ToolResult, ToolError> {
    let parent = node_arg(args, "parent")?;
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

    let class_token = doc::assets::class_for(asset);
    // A size, because a frame with no size lays out at zero and the image is
    // in the tree and invisible: the same trap create_text documents.
    // bg-cover so the bytes fill the box before any fit control exists.
    let class = format!("{class_token} bg-cover w-[240px] h-[240px]");
    push_set(host, &mut ops, &mut diff, node, "class", &class);
    push_set(host, &mut ops, &mut diff, node, "prop:name", "Image");
    if let Some(alt) = &alt {
        push_set(host, &mut ops, &mut diff, node, "prop:alt", alt);
    }

    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": node, "class": class_token }),
    )
}

/// One property write, into both the ops and the diff.
fn push_set<H: Host>(
    host: &mut H,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
    node: crdt::NodeId,
    key: &str,
    value: &str,
) {
    diff.push(Change::SetProperty {
        node,
        key: key.to_owned(),
        from: host.document().get(node, key).map(ToOwned::to_owned),
        to: value.to_owned(),
    });
    ops.push(Op::SetProperty {
        node,
        key: key.to_owned(),
        value: value.to_owned(),
        stamp: stamp(host),
    });
}
