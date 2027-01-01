//! Tiny typed accessors over `serde_json::Value`.
//!
//! The REST file document is walked as a `Value` rather than deserialised
//! into structs on purpose: Figma adds fields continuously, and a struct
//! that refuses a new field is an importer that breaks on every API week.
//! A missing or mistyped field here is a default, never a panic, which is
//! what lets the fuzz test promise "arbitrary JSON never panics".

use alloc::vec::Vec;
use serde_json::Value;

/// A string field, or `None`.
pub(super) fn text<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node.get(key).and_then(Value::as_str)
}

/// A number field, or `None`.
pub(super) fn number(node: &Value, key: &str) -> Option<f64> {
    node.get(key).and_then(Value::as_f64)
}

/// A boolean field, with the default Figma documents for its absence.
pub(super) fn flag(node: &Value, key: &str, default: bool) -> bool {
    node.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// An array field, empty when absent or not an array.
pub(super) fn items<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The node's Figma id, for report entries. Figma always sends one; "?"
/// keeps a mangled fixture walking rather than panicking.
pub(super) fn id(node: &Value) -> &str {
    text(node, "id").unwrap_or("?")
}

/// The node's layer name, with the id as the honest fallback.
pub(super) fn name(node: &Value) -> &str {
    text(node, "name").unwrap_or("Layer")
}

/// `absoluteBoundingBox` as `(x, y, w, h)`.
pub(super) fn bbox(node: &Value) -> Option<(f64, f64, f64, f64)> {
    let b = node.get("absoluteBoundingBox")?;
    Some((
        number(b, "x")?,
        number(b, "y")?,
        number(b, "width")?,
        number(b, "height")?,
    ))
}
