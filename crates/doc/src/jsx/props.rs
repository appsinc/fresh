//! `export const props` — the type system.
//!
//! D-019 rules out TypeScript and `0004-document-format.md` asks for typed
//! props, so the types are declarative data rather than annotations. This object
//! is parseable without executing anything and maps 1:1 onto Figma's component
//! properties (`0013-figma-parity.md` §11).
//!
//! **Four type names, and there is no fifth** (`0004-jsx-subset.md`). A fifth is
//! refused rather than ignored: silently dropping a declaration the author wrote
//! means the inspector shows no control for it and nobody can tell why.
//!
//! Until this existed the parser kept only the prop *names*, in declaration
//! order, because that is all serialisation needed. Expansion needs the types,
//! the defaults and the variant values, so this is where they stop being thrown
//! away.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A declared prop's type. Exactly the four the spec names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropType {
    Boolean,
    Text,
    /// An element — filled by a named slot.
    Instance,
    /// One of a closed list. `values` is in declaration order, which is the
    /// order the inspector shows them in.
    Variant {
        values: Vec<String>,
    },
}

impl PropType {
    /// The spelling used in `export const props`.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Text => "text",
            Self::Instance => "instance",
            Self::Variant { .. } => "variant",
        }
    }

    /// Parse a type name. `None` for anything outside the four.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "boolean" => Some(Self::Boolean),
            "text" => Some(Self::Text),
            "instance" => Some(Self::Instance),
            "variant" => Some(Self::Variant { values: Vec::new() }),
            _ => None,
        }
    }

    /// Whether `value` is one this prop can hold.
    ///
    /// Values arrive JSON-encoded, because the CRDT store is stringly-typed and
    /// `3`, `"3"` and `true` have to survive the round trip distinguishably
    /// (`0004-jsx-subset.md`, "Property keys").
    #[must_use]
    pub fn accepts(&self, value: &str) -> bool {
        match self {
            Self::Boolean => value == "true" || value == "false",
            // Any JSON string, and we do not police its content.
            Self::Text => true,
            // An instance prop holds an element, which lives in a slot rather
            // than in `prop:`. Nothing literal is a legal value.
            Self::Instance => false,
            Self::Variant { values } => {
                let bare = unquote(value);
                values.iter().any(|v| v == &bare)
            }
        }
    }
}

/// One declared prop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prop {
    pub name: String,
    pub ty: PropType,
    /// The literal default, JSON-encoded. `None` when the declaration omits one
    /// — an instance prop usually has no default, and an unfilled slot is empty
    /// rather than an error.
    pub default: Option<String>,
}

/// Every prop a component declares, in declaration order.
///
/// Order matters twice: it is the canonical attribute order on serialise, and
/// it is the order the inspector lists controls in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Props {
    declared: Vec<Prop>,
}

impl Props {
    #[must_use]
    pub fn new(declared: Vec<Prop>) -> Self {
        Self { declared }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Prop> {
        self.declared.iter().find(|p| p.name == name)
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Prop> {
        self.declared.iter()
    }

    /// The names, in declaration order. What `Tree::declared` used to be, kept
    /// so serialisation does not have to care about the rest.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.declared.iter().map(|p| p.name.clone()).collect()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.declared.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.declared.len()
    }
}

/// Strip one layer of JSON string quoting, if present.
///
/// `prop:` values are JSON-encoded, so a variant selection arrives as
/// `"primary"` rather than `primary`. Comparing against the declared values
/// without this would never match, and the mismatch would look like a bad
/// variant rather than a bad comparison.
#[must_use]
pub fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return value.to_string();
    }
    // Undo exactly what `quote` applies. A plain slice would leave `\"` in the
    // text and the round-trip property would fail on any value containing a
    // quote — which a text prop certainly will.
    let inner = &value[1..value.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(escaped) => out.push(escaped),
            None => out.push('\\'),
        }
    }
    out
}

/// JSON-encode a bare string as a prop value.
#[must_use]
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn the_four_type_names_and_no_fifth() {
        for name in ["boolean", "text", "instance", "variant"] {
            assert!(PropType::from_name(name).is_some(), "{name} is one of four");
        }
        // The spec is explicit that there is no fifth. A new one is a spec
        // change, not something a component file may introduce on its own.
        for name in ["number", "color", "string", "Boolean", ""] {
            assert!(PropType::from_name(name).is_none(), "{name} is not");
        }
    }

    #[test]
    fn a_boolean_takes_only_the_two_json_literals() {
        let ty = PropType::Boolean;
        assert!(ty.accepts("true"));
        assert!(ty.accepts("false"));
        // JSON-encoded, so the *string* "true" is not the boolean.
        assert!(!ty.accepts("\"true\""));
        assert!(!ty.accepts("1"));
    }

    #[test]
    fn a_variant_takes_only_its_declared_values() {
        let ty = PropType::Variant {
            values: vec!["primary".to_string(), "ghost".to_string()],
        };
        assert!(ty.accepts("\"primary\""), "values arrive JSON-encoded");
        assert!(ty.accepts("primary"), "and bare, from a defaulted value");
        assert!(!ty.accepts("\"secondary\""), "outside the closed list");
    }

    #[test]
    fn an_instance_holds_no_literal() {
        // It is filled by a slot, so there is no literal it could accept. If
        // this ever returns true, a slot has been written into `prop:` and the
        // element is about to be rendered as its own source text.
        assert!(!PropType::Instance.accepts("\"<Icon/>\""));
        assert!(!PropType::Instance.accepts("true"));
    }

    #[test]
    fn quoting_round_trips() {
        for raw in ["primary", "a \"quoted\" word", "with\\slash", "two\nlines"] {
            assert_eq!(unquote(&quote(raw)), raw, "{raw}");
        }
    }

    #[test]
    fn unquoting_a_bare_value_leaves_it_alone() {
        assert_eq!(unquote("primary"), "primary");
        assert_eq!(unquote("true"), "true");
        assert_eq!(unquote("\"\""), "");
    }

    #[test]
    fn props_keep_declaration_order() {
        let props = Props::new(vec![
            Prop {
                name: "variant".to_string(),
                ty: PropType::Text,
                default: None,
            },
            Prop {
                name: "label".to_string(),
                ty: PropType::Text,
                default: Some("\"Button\"".to_string()),
            },
        ]);
        // Declaration order is the canonical attribute order and the inspector's
        // control order, so it is not an implementation detail.
        assert_eq!(props.names(), ["variant", "label"]);
        assert_eq!(
            props.get("label").and_then(|p| p.default.as_deref()),
            Some("\"Button\"")
        );
        assert!(!props.contains("missing"));
    }
}
