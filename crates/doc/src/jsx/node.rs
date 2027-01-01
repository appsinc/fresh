//! The node tree.
//!
//! Shaped by `crates/crdt` as built, not by what would be convenient here:
//! **every property value is a `String`**, so the key namespace carries the
//! structure. `0004-jsx-subset.md` fixes that namespace and this is it.
//!
//! The tree is recursive rather than an arena because the CRDT already owns
//! identity and order — `NodeId` survives moves and a `FracIndex` orders
//! siblings. Duplicating that here would be a second source of truth for the
//! one question the CRDT exists to answer.

use alloc::collections::BTreeMap;

use super::cva::Cva;
use super::props::Props;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Property keys with meaning to the compiler. Prefixed keys (`prop:`, `bind:`,
/// `slot:`) are open-ended and checked by prefix.
pub mod key {
    /// Element name, or `#text`, or `#frag`.
    pub const TAG: &str = "tag";
    /// The full `className` string, inert classes included.
    pub const CLASS: &str = "class";
    /// Text content, for a `#text` node.
    pub const TEXT: &str = "text";
    /// An `svg` element's inner markup, verbatim. The sibling of [`TEXT`]:
    /// content the subset stores without modelling. Parsing captures the
    /// bytes between the tags and printing emits them back unchanged, so
    /// the round-trip property holds for artwork no class describes.
    pub const SVG: &str = "svg";
    /// The `cva` binding call on `className`.
    pub const CVA: &str = "cva";
    /// A preserved leading comment.
    pub const COMMENT: &str = "comment";
    /// A literal prop, JSON-encoded so the type survives the `String`.
    pub const PROP: &str = "prop:";
    /// A prop *reference*, by referenced name.
    pub const BIND: &str = "bind:";
    /// Marks the node as filling a named slot.
    pub const SLOT: &str = "slot:";
}

/// The tag of a text node. Not a legal element name, so it cannot collide.
pub const TEXT_TAG: &str = "#text";
/// The tag of a fragment. Produces no node of its own when rendered.
pub const FRAGMENT_TAG: &str = "#frag";

/// One node: a bag of last-writer-wins properties, plus children in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    props: BTreeMap<String, String>,
    children: Vec<Node>,
}

impl Node {
    /// An element node.
    #[must_use]
    pub fn element(tag: &str) -> Self {
        let mut node = Self::default();
        node.set(key::TAG, tag);
        node
    }

    /// A text node. Its content is a property, not a child.
    #[must_use]
    pub fn text(content: &str) -> Self {
        let mut node = Self::element(TEXT_TAG);
        node.set(key::TEXT, content);
        node
    }

    #[must_use]
    pub fn fragment() -> Self {
        Self::element(FRAGMENT_TAG)
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.props.insert(key.to_string(), value.to_string());
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.props.get(key).map(String::as_str)
    }

    #[must_use]
    pub fn tag(&self) -> &str {
        self.get(key::TAG).unwrap_or_default()
    }

    #[must_use]
    pub fn is_text(&self) -> bool {
        self.tag() == TEXT_TAG
    }

    #[must_use]
    pub fn is_fragment(&self) -> bool {
        self.tag() == FRAGMENT_TAG
    }

    /// Whether this is a component instance rather than a host element.
    ///
    /// The JSX rule: a capitalised name resolves to a component, a lowercase one
    /// is a host element. `#text` and `#frag` are neither.
    #[must_use]
    pub fn is_component(&self) -> bool {
        self.tag().chars().next().is_some_and(char::is_uppercase)
    }

    pub fn push(&mut self, child: Self) {
        self.children.push(child);
    }

    /// Drop a property. Used by expansion, which consumes a `cva` binding once
    /// it has turned it into classes.
    pub fn remove(&mut self, key: &str) {
        self.props.remove(key);
    }

    /// Drop every child, keeping the properties. Expansion rebuilds a node's
    /// children from their expansions rather than editing them in place.
    pub fn clear_children(&mut self) {
        self.children.clear();
    }

    #[must_use]
    pub fn children(&self) -> &[Self] {
        &self.children
    }

    /// Every property, in key order. `BTreeMap`, so this is deterministic — which
    /// is half of why serialisation can be byte-stable.
    pub fn props(&self) -> impl Iterator<Item = (&str, &str)> {
        self.props.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Props with a given prefix, with the prefix stripped: `prop:`, `bind:`,
    /// `slot:`.
    pub fn prefixed<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.props
            .iter()
            .filter_map(move |(k, v)| k.strip_prefix(prefix).map(|name| (name, v.as_str())))
    }

    /// Depth-first count, this node included. For budgets and for tests that
    /// care about the shape rather than the content.
    #[must_use]
    pub fn len(&self) -> usize {
        1 + self.children.iter().map(Self::len).sum::<usize>()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// A parsed frame or component file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// The component's name, which must match the file name.
    pub name: String,
    /// Props declared in `export const props`, in declaration order.
    ///
    /// This is the type system (D-019 rules out TypeScript), and the order is
    /// also the canonical attribute order on serialise. It carries the types,
    /// the defaults and a variant's values — all three are what the inspector
    /// draws a control from and what expansion validates against, and all three
    /// used to be dropped on the floor the moment the file was printed back.
    pub props: Props,
    /// The `cva()` tables declared at the top level, by binding name.
    ///
    /// On the tree rather than on a node because one table is usually shared by
    /// several elements, and because a table that is declared and unused still
    /// has to survive a round trip.
    pub cva: BTreeMap<String, Cva>,
    /// What the component returns.
    pub root: Node,
}

impl Tree {
    #[must_use]
    pub fn new(name: &str, root: Node) -> Self {
        Self {
            name: name.to_string(),
            props: Props::default(),
            cva: BTreeMap::new(),
            root,
        }
    }

    /// The declared prop names, in declaration order.
    #[must_use]
    pub fn declared(&self) -> Vec<String> {
        self.props.names()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_text_node_keeps_its_content_in_a_property() {
        let node = Node::text("Projects");
        assert!(node.is_text());
        assert_eq!(node.get(key::TEXT), Some("Projects"));
        assert!(
            node.children().is_empty(),
            "text is a property, not a child"
        );
    }

    /// The JSX rule, and it decides whether a tag resolves to `components/` or to
    /// a host element.
    #[test]
    fn capitalisation_decides_component_from_host_element() {
        assert!(Node::element("ProjectCard").is_component());
        assert!(!Node::element("div").is_component());
        assert!(!Node::text("x").is_component());
        assert!(!Node::fragment().is_component());
    }

    #[test]
    fn prefixed_props_strip_their_prefix() {
        let mut node = Node::element("Card");
        node.set("prop:count", "3");
        node.set("prop:open", "true");
        node.set("bind:title", "title");
        let props: Vec<_> = node.prefixed(key::PROP).collect();
        assert_eq!(props, [("count", "3"), ("open", "true")]);
        let binds: Vec<_> = node.prefixed(key::BIND).collect();
        assert_eq!(binds, [("title", "title")]);
    }

    #[test]
    fn len_counts_the_whole_subtree() {
        let mut root = Node::element("div");
        let mut inner = Node::element("span");
        inner.push(Node::text("hi"));
        root.push(inner);
        assert_eq!(root.len(), 3);
    }
}
