//! The theme: reading the document's design variables, and writing one.
//!
//! Split from `document.rs` at the 800-line cap. The seam is a real one: the
//! theme is a node (0036) but it is not a *layer*, and everything here is
//! about the variable table rather than about the tree.

use super::document::{finish, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{ToolError, ToolResult};
use crdt::{NodeId, Op};
use serde_json::{Map, Value, json};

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
fn document_theme(doc: &crdt::Document) -> Option<doc::Theme> {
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
