//! The theme: reading the document's design variables, and writing one.
//!
//! Split from `document.rs` at the 800-line cap. The seam is a real one: the
//! theme is a node (0036) but it is not a *layer*, and everything here is
//! about the variable table rather than about the tree.

use super::document::{finish, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::{NodeId, Op};
use serde_json::{Map, Value, json};

/// The theme's own tools, appended to [`super::document::all`].
#[must_use]
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "set_token",
            mutates: true,
            scope: Scope::Document,
            description: "Set one of the document's design variables. Style with these \
                          names rather than raw values: a fill naming a literal colour \
                          cannot follow a theme change.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "namespace": {
                        "type": "string",
                        "enum": ["color", "spacing", "radius", "font", "text"],
                        "default": "color",
                    },
                    "token": { "type": "string" },
                    "value": { "type": "string" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["token", "value"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "remove_token",
            mutates: true,
            scope: Scope::Document,
            description: "Remove one of the document's design variables. Layers that \
                          referenced it keep the reference and paint transparent, which \
                          is visible; nothing is silently rewritten.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "namespace": {
                        "type": "string",
                        "enum": ["color", "spacing", "radius", "font", "text"],
                        "default": "color",
                    },
                    "token": { "type": "string" },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["token"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "rename_token",
            mutates: true,
            scope: Scope::Document,
            description: "Rename one of the document's design variables, moving every \
                          class and component source that references it. The name is \
                          the reference in this format, so a rename is one logical \
                          change however many properties carry it; the result's \
                          `references` counts the properties that followed.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "namespace": {
                        "type": "string",
                        "enum": ["color", "spacing", "radius", "font", "text"],
                        "default": "color",
                    },
                    "token": { "type": "string", "description": "The current name." },
                    "to": { "type": "string", "description": "The new name." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["token", "to"],
                "additionalProperties": false,
            }),
        },
    ]
}

pub(super) fn get_tokens<H: Host>(host: &H) -> Result<ToolResult, ToolError> {
    // The document's own theme node wins (0036): it is the live one, and it
    // is what `set_token` writes. The host's parsed theme is the fallback for a
    // document opened against a `theme.css` that is not in the tree yet.
    let carried = document_theme(host.document());
    let theme = match carried.as_ref() {
        Some(theme) => theme,
        None => host.theme().ok_or(ToolError::NoTheme)?,
    };
    // Enumerated here rather than taken from `doc::Namespace::ALL`, which is
    // private. Listing them is the smaller evil: the alternative is widening
    // another track's crate to suit this one. If `crates/doc` gains an owner,
    // making that constant public and deleting this list is the right fix.
    const NAMESPACES: [doc::Namespace; 8] = [
        doc::Namespace::Color,
        doc::Namespace::Spacing,
        doc::Namespace::Radius,
        doc::Namespace::Text,
        doc::Namespace::Font,
        doc::Namespace::FontWeight,
        doc::Namespace::Leading,
        doc::Namespace::Tracking,
    ];

    let mut sets = Map::new();
    for ns in NAMESPACES {
        let names: Vec<&str> = theme.names(ns);
        if !names.is_empty() {
            sets.insert(ns.prefix().to_owned(), json!(names));
        }
    }
    Ok(ToolResult::read(json!({ "tokens": sets })))
}

/// Set one of the document's design variables.
pub(super) fn set_token<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let token = args
        .get("token")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "token",
            expected: "a variable name",
            got: "nothing".to_owned(),
        })?;
    let value = args
        .get("value")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "value",
            expected: "a value",
            got: "nothing".to_owned(),
        })?;
    let namespace = args
        .get("namespace")
        .and_then(Value::as_str)
        .unwrap_or("color");

    // The theme is a node (0036), so this is a property set like any other,
    // and undo therefore works on it for free.
    let Some(node) = theme_node(host.document()) else {
        return Err(ToolError::BadParameter {
            parameter: "token",
            expected: "a document with a theme",
            got: "no theme node".to_owned(),
        });
    };
    let Some(ns) = namespace_of(namespace) else {
        return Err(ToolError::BadParameter {
            parameter: "namespace",
            expected: "one of color, spacing, radius, font, text",
            got: namespace.to_owned(),
        });
    };
    let key = doc::Theme::property(ns, token);
    let from = host.document().get(node, &key).map(ToOwned::to_owned);
    let mut diff = Diff::new();
    diff.push(Change::SetProperty {
        node,
        key: key.clone(),
        from,
        to: value.to_owned(),
    });
    let ops = vec![Op::SetProperty {
        node,
        key,
        value: value.to_owned(),
        stamp: stamp(host),
    }];
    finish(
        host,
        ops,
        diff,
        args,
        json!({ "token": token, "value": value }),
    )
}

/// The document root. `crates/client` calls it `ROOT`; the id is the contract.
const ROOT_NODE: NodeId = 0;

/// The namespace a `set_token` call named.
///
/// The five a designer actually edits. `doc::Namespace::ALL` is private, so
/// this list is the same smaller evil `get_tokens` already takes.
fn namespace_of(name: &str) -> Option<doc::Namespace> {
    match name {
        "color" => Some(doc::Namespace::Color),
        "spacing" => Some(doc::Namespace::Spacing),
        "radius" => Some(doc::Namespace::Radius),
        "font" => Some(doc::Namespace::Font),
        "text" => Some(doc::Namespace::Text),
        _ => None,
    }
}

/// The document's theme node, if it has one.
///
/// A child of the root carrying the reserved tag, which is where
/// `crates/client` puts it and `0036-variables-and-modes.md` specifies. Looked
/// up rather than cached: the node can arrive over sync at any moment.
fn theme_node(doc: &crdt::Document) -> Option<NodeId> {
    doc.children(ROOT_NODE)
        .into_iter()
        .find(|node| doc.get(*node, "tag") == Some(doc::Theme::NODE_TAG))
}

/// The theme the document itself carries, if it carries one.
pub(super) fn document_theme(doc: &crdt::Document) -> Option<doc::Theme> {
    let node = theme_node(doc)?;
    let props = doc.properties(node);
    Some(doc::Theme::from_node(
        props.iter().map(|(k, v)| (k.as_str(), v.as_str())),
    ))
}

/// Remove a design variable: a set to the empty string, which
/// `doc::Theme::declare` reads as absent. The CRDT's four ops carry no
/// property removal (D-035), so "set to nothing" and "gone" are one state,
/// and the removal merges by stamp like any other write.
pub(super) fn remove_token<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let token = args
        .get("token")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "token",
            expected: "a variable name",
            got: "nothing".to_owned(),
        })?;
    let namespace = args
        .get("namespace")
        .and_then(Value::as_str)
        .unwrap_or("color");
    let Some(ns) = namespace_of(namespace) else {
        return Err(ToolError::BadParameter {
            parameter: "namespace",
            expected: "one of color, spacing, radius, font, text",
            got: namespace.to_owned(),
        });
    };
    let Some(node) = theme_node(host.document()) else {
        return Err(ToolError::BadParameter {
            parameter: "token",
            expected: "a document with a theme",
            got: "no theme node".to_owned(),
        });
    };
    let key = doc::Theme::property(ns, token);
    let from = host.document().get(node, &key).map(ToOwned::to_owned);
    if from.as_deref().is_none_or(str::is_empty) {
        return Err(ToolError::BadParameter {
            parameter: "token",
            expected: "a variable the theme has",
            got: token.to_owned(),
        });
    }
    let mut diff = Diff::new();
    diff.push(Change::SetProperty {
        node,
        key: key.clone(),
        from,
        to: String::new(),
    });
    let ops = vec![Op::SetProperty {
        node,
        key,
        value: String::new(),
        stamp: stamp(host),
    }];
    finish(host, ops, diff, args, json!({ "token": token }))
}

/// Rename a design variable, and move **every reference with it**.
///
/// In this format the name is the reference: a class says `bg-page`, so a
/// rename that only moved the theme entry would strand each usage on a name
/// the theme no longer defines, and the fill would vanish. The client's
/// rename follows usages (`client::theme::rename`), and D-020's parity means
/// this tool is the same operation, not an approximation of it.
pub(super) fn rename_token<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let from = args
        .get("token")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "token",
            expected: "the variable's current name",
            got: "nothing".to_owned(),
        })?;
    let to = args
        .get("to")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "to",
            expected: "the variable's new name",
            got: "nothing".to_owned(),
        })?;
    let namespace = args
        .get("namespace")
        .and_then(Value::as_str)
        .unwrap_or("color");
    let Some(ns) = namespace_of(namespace) else {
        return Err(ToolError::BadParameter {
            parameter: "namespace",
            expected: "one of color, spacing, radius, font, text",
            got: namespace.to_owned(),
        });
    };
    if to.is_empty() || to == from {
        return Err(ToolError::BadParameter {
            parameter: "to",
            expected: "a different, non-empty name",
            got: to.to_owned(),
        });
    }
    let Some(node) = theme_node(host.document()) else {
        return Err(ToolError::BadParameter {
            parameter: "token",
            expected: "a document with a theme",
            got: "no theme node".to_owned(),
        });
    };
    let old_key = doc::Theme::property(ns, from);
    let value = host
        .document()
        .get(node, &old_key)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "token",
            expected: "a variable the theme has",
            got: from.to_owned(),
        })?;

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let mut write = |host: &mut H, node: NodeId, key: String, fromv: Option<String>, to: String| {
        diff.push(Change::SetProperty {
            node,
            key: key.clone(),
            from: fromv,
            to: to.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key,
            value: to,
            stamp: stamp(host),
        });
    };
    let new_key = doc::Theme::property(ns, to);
    let had = host.document().get(node, &new_key).map(ToOwned::to_owned);
    write(host, node, new_key, had, value.clone());
    write(host, node, old_key, Some(value), String::new());

    // Every class and component source that referenced the old name follows.
    let mut moved = 0usize;
    for other in host.document().nodes() {
        for (key, follow) in [
            (
                "class",
                doc::theme::follow_class as fn(&str, _, &str, &str) -> String,
            ),
            ("prop:source", doc::theme::follow_words),
        ] {
            if let Some(current) = host.document().get(other, key).map(ToOwned::to_owned) {
                let next = follow(&current, ns, from, to);
                if next != current {
                    moved += 1;
                    write(host, other, key.to_owned(), Some(current), next);
                }
            }
        }
    }

    finish(
        host,
        ops,
        diff,
        args,
        json!({ "token": to, "was": from, "references": moved }),
    )
}
