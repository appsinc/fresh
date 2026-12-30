//! The comment tools: the agent's half of D-49 and D-50.
//!
//! The inventory is the screens': read the threads, start or answer one,
//! close one. Every comment staged here is attributed `via MCP` by the
//! transports — attribution is the transport's fact, never an argument an
//! agent could set or omit (D-49).

use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crate::workspace::{Command, Kind, Workspace};
use serde_json::{Value, json};

use super::workspace::{file_of, refused, required, text};

/// The three tools, read first.
#[must_use]
pub(crate) fn all() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_comments",
            mutates: false,
            scope: Scope::Workspace,
            description: "A file's comment threads. Flat rows, oldest first: `parentId` \
                          carries the threading, `nodeId` says what a thread is pinned \
                          to, `resolved` which are closed.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "The file to read." },
                },
                "required": ["file"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "add_comment",
            mutates: true,
            scope: Scope::Workspace,
            description: "A new comment thread on a file, or a reply when `replyTo` names \
                          one. Pin it to a node with `node`. Attributed 'via MCP' in the \
                          product, always.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "The file to comment on." },
                    "body": { "type": "string", "description": "What to say. At most 4000 bytes." },
                    "node": { "type": "string", "description": "Pin the thread to this node id. \
                                                                 Ignored on a reply." },
                    "replyTo": { "type": "string", "description": "Answer this thread's root \
                                                                    instead of starting one." },
                },
                "required": ["file", "body"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "resolve_comment",
            mutates: true,
            scope: Scope::Workspace,
            description: "Close a thread by its root comment's id.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "The file the thread is on." },
                    "comment": { "type": "string", "description": "The thread's root id." },
                },
                "required": ["file", "comment"],
                "additionalProperties": false,
            }),
        },
    ]
}

/// Dispatch, by name.
///
/// # Errors
/// The tool's own reason, structured so an agent can fix itself.
pub(crate) fn call<W: Workspace>(
    host: &mut W,
    name: &str,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    match name {
        "list_comments" => list_comments(host, args),
        "add_comment" => add_comment(host, args),
        "resolve_comment" => resolve_comment(host, args),
        _ => Err(super::document::unknown(name)),
    }
}

fn list_comments<W: Workspace>(host: &W, args: &Value) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    let comments = host.comments();
    let open = comments
        .iter()
        .filter(|c| c.parent_id.is_none() && !c.resolved)
        .count();
    Ok(ToolResult::read(json!({
        "file": file.id,
        "comments": comments,
        "count": comments.len(),
        "openThreads": open,
    })))
}

fn add_comment<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    let body = required(args, "body")?;
    if body.len() > 4000 {
        return Err(ToolError::BadParameter {
            parameter: "body",
            expected: "at most 4000 bytes",
            got: format!("{} bytes", body.len()),
        });
    }
    let parent = match text(args, "replyTo") {
        Some(root) => {
            let Some(target) = host.comments().iter().find(|c| c.id == root) else {
                return Err(ToolError::BadParameter {
                    parameter: "replyTo",
                    expected: "a comment id on this file",
                    got: root,
                });
            };
            // Answer the root even when a reply's id was given: a thread is
            // one level deep, the store's shape.
            Some(target.parent_id.clone().unwrap_or(target.id.clone()))
        }
        None => None,
    };
    // A reply inherits its pin; `node` means nothing on one.
    let node = if parent.is_none() {
        text(args, "node")
    } else {
        None
    };

    let id = host.mint(Kind::Comment);
    host.stage(Command::AddComment {
        id: id.clone(),
        file: file.id.clone(),
        body,
        node: node.clone(),
        parent: parent.clone(),
    })
    .map_err(refused)?;

    Ok(ToolResult::read(json!({
        "comment": id,
        "file": file.id,
        "replyTo": parent,
        "node": node,
    })))
}

fn resolve_comment<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    let id = required(args, "comment")?;
    let Some(target) = host.comments().iter().find(|c| c.id == id) else {
        return Err(ToolError::BadParameter {
            parameter: "comment",
            expected: "a comment id on this file",
            got: id,
        });
    };
    let root = target.parent_id.clone().unwrap_or(target.id.clone());
    host.stage(Command::ResolveComment {
        id: root.clone(),
        file: file.id.clone(),
    })
    .map_err(refused)?;
    Ok(ToolResult::read(json!({
        "resolved": root,
        "file": file.id,
    })))
}
