//! Component resolution: instances expanded, props bound, slots filled.
//!
//! `0004-document-format.md` puts this between parsing and the node tree:
//!
//! ```text
//! parse (oxc) → component resolution → node tree → computed style → layout
//! ```
//!
//! **Expansion is a view, never an edit.** The CRDT owns the authored tree; the
//! expanded tree is derived and thrown away on the next frame. Editing an
//! instance's prop stays a `SetProperty` on the authored node, and serialisation
//! keeps writing the authored tree. If expansion could change what gets written
//! back, a round trip would stop being one — so [`expand`] takes `&Tree` and the
//! authored tree is not reachable from its output.
//!
//! **Failure is per-instance, the way `Frame::Failed` is per-frame.** A missing
//! component, an undeclared prop, a variant value outside its list: none of them
//! may take the document down. The instance is left in place carrying its
//! [`Failure`] so the canvas can draw the error where the component would be,
//! and every sibling still expands.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::class::parse as parse_classes;
use crate::conflict::merge;
use crate::theme::Theme;

use super::cva::parse_binding;
use super::node::{Node, Tree, key};
use super::props::unquote;

/// How deep instances may nest before we stop.
///
/// Not a style limit — a termination guarantee. Cycles are caught by name, but
/// a component that instantiates a *different* component each time can still
/// grow without bound, and the editor must not hang on a document rather than
/// report it.
pub const MAX_DEPTH: usize = 64;

/// How many nodes one expansion may produce.
///
/// A component with a dozen children instantiated a dozen deep is exponential
/// without a cap, and the frame budget is measured in milliseconds.
pub const MAX_NODES: usize = 100_000;

/// Why one instance could not be expanded. The discriminant is the
/// `E-EXP-0NN` number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `<Button/>` with no `components/Button.jsx`.
    UnknownComponent = 1,
    /// A prop the component does not declare.
    UndeclaredProp = 2,
    /// A value outside what the prop's type accepts.
    BadValue = 3,
    /// A slot the component never reads.
    UnknownSlot = 4,
    /// A component that instantiates itself, directly or through others.
    Cycle = 5,
    /// Nesting past [`MAX_DEPTH`], or a tree past [`MAX_NODES`].
    TooDeep = 6,
    /// A `className={…}` binding naming a `cva` table the file does not declare.
    UnknownVariantTable = 7,
}

impl Rule {
    /// The code a message leads with, e.g. `E-EXP-002`.
    #[must_use]
    pub fn code(self) -> String {
        format!("E-EXP-{:03}", self as u8)
    }

    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::UnknownComponent => {
                "no component of this name. A capitalised tag resolves to components/."
            }
            Self::UndeclaredProp => {
                "this prop is not in `export const props`, so no control could show it."
            }
            Self::BadValue => "this value is outside what the prop's type accepts.",
            Self::UnknownSlot => {
                "this slot is not declared as an instance prop, so nothing would render it."
            }
            Self::Cycle => "a component cannot contain itself, directly or through another.",
            Self::TooDeep => "this expands further than the editor will follow.",
            Self::UnknownVariantTable => "no cva table of this name is declared in the file.",
        }
    }
}

/// One instance that did not expand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub rule: Rule,
    /// The component the instance named.
    pub component: String,
    /// The prop, slot or variant value at fault. Empty when the rule is about
    /// the instance as a whole.
    pub detail: String,
}

impl core::fmt::Display for Failure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: <{}>", self.rule.code(), self.component)?;
        if !self.detail.is_empty() {
            write!(f, " {}", self.detail)?;
        }
        write!(f, " {}", self.rule.message())
    }
}

/// Property set on a node that could not be expanded, carrying the message.
///
/// A key rather than a separate tree so the canvas can walk one structure: the
/// node stays where the component would have been, and the renderer draws the
/// error in its place.
pub const FAILURE_KEY: &str = "expand:failure";

/// The components a document can resolve against.
///
/// Built from whatever parsed. A component that would not parse is simply absent
/// — its own `Frame::Failed` already carries the reason, and an instance of it
/// then fails with [`Rule::UnknownComponent`], which is true and actionable.
#[derive(Debug, Clone, Default)]
pub struct Library {
    components: BTreeMap<String, Tree>,
}

impl Library {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, tree: Tree) {
        self.components.insert(tree.name.clone(), tree);
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Tree> {
        self.components.get(name)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.components.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }
}

impl FromIterator<Tree> for Library {
    fn from_iter<I: IntoIterator<Item = Tree>>(iter: I) -> Self {
        let mut library = Self::new();
        for tree in iter {
            library.insert(tree);
        }
        library
    }
}

/// The result of expanding one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    /// The resolved tree. Every instance that could expand has been replaced by
    /// what it renders.
    pub root: Node,
    /// Every instance that could not, in document order. Empty is the happy
    /// case; a non-empty list is still a drawable tree.
    pub failures: Vec<Failure>,
}

/// What a name is bound to inside a component body.
#[derive(Debug, Clone)]
enum Bound {
    /// A literal prop value, JSON-encoded.
    Value(String),
    /// A slot: the elements supplied for it, in order.
    Elements(Vec<Node>),
}

/// The memoization key for one expansion, per `0004-document-format.md`.
///
/// The spec asks for a cache keyed on `(componentId, props-hash)` so an instance
/// whose props are unchanged does not re-expand. This builds the key; the cache
/// belongs to whoever owns the frame budget, because the eviction policy is a
/// rendering concern and not a document one.
///
/// Slot *content* is part of the key: two instances of the same component with
/// the same literal props but different children expand differently, and a key
/// that ignored that would serve one of them the other's tree.
#[must_use]
pub fn memo_key(component: &str, instance: &Node) -> String {
    let mut key = String::from(component);
    for (name, value) in instance.prefixed(key::PROP) {
        key.push('\u{1f}');
        key.push_str(name);
        key.push('=');
        key.push_str(value);
    }
    for (name, value) in instance.prefixed(key::BIND) {
        key.push('\u{1f}');
        key.push_str(name);
        key.push('@');
        key.push_str(value);
    }
    if let Some(class) = instance.get(key::CLASS) {
        key.push('\u{1f}');
        key.push_str(class);
    }
    for child in instance.children() {
        key.push('\u{1e}');
        key.push_str(&child.digest());
    }
    key
}

/// Expand every instance in `tree` against `library`.
///
/// `theme` is needed because settling a class conflict means knowing which
/// utilities exist — a class outside the subset is inert and never merged
/// (D-055).
#[must_use]
pub fn expand(tree: &Tree, library: &Library, theme: &Theme) -> Expansion {
    let mut cx = Cx {
        library,
        theme,
        failures: Vec::new(),
        stack: Vec::new(),
        budget: MAX_NODES,
    };
    // A frame is a root: it has no props of its own, so the outermost scope is
    // empty and any `bind:` in it resolves to nothing.
    let scope = BTreeMap::new();
    let root = cx.node(&tree.root, tree, &scope, 0);
    Expansion {
        root: root.into_iter().next().unwrap_or_else(Node::fragment),
        failures: cx.failures,
    }
}

struct Cx<'a> {
    library: &'a Library,
    theme: &'a Theme,
    failures: Vec<Failure>,
    /// Component names currently being expanded, innermost last. This is what
    /// makes a cycle a named error rather than a stack overflow.
    stack: Vec<String>,
    budget: usize,
}

impl Cx<'_> {
    fn fail(&mut self, rule: Rule, component: &str, detail: &str) -> Node {
        let failure = Failure {
            rule,
            component: component.to_owned(),
            detail: detail.to_owned(),
        };
        let mut node = Node::element(component);
        node.set(FAILURE_KEY, &failure.to_string());
        self.failures.push(failure);
        node
    }

    /// Expand one node into zero or more. Zero happens when a binding resolves
    /// to an unfilled slot, which is empty rather than an error.
    fn node(
        &mut self,
        node: &Node,
        owner: &Tree,
        scope: &BTreeMap<String, Bound>,
        depth: usize,
    ) -> Vec<Node> {
        if self.budget == 0 {
            return vec![self.fail(Rule::TooDeep, node.tag(), "")];
        }
        self.budget -= 1;

        // A text node that is really a binding: `{label}` or `{children}`.
        if node.is_text()
            && let Some((name, _)) = node.prefixed(key::BIND).next()
        {
            return match scope.get(name) {
                Some(Bound::Value(value)) => vec![Node::text(&unquote(value))],
                Some(Bound::Elements(elements)) => elements.clone(),
                // An unfilled slot renders nothing. Not an error: the spec says
                // a slot with nothing in it is empty.
                None => Vec::new(),
            };
        }

        if node.is_component() {
            return vec![self.instance(node, owner, scope, depth)];
        }

        let mut out = node.clone();
        out.clear_children();
        self.resolve_class(&mut out, node, owner, scope);
        for child in node.children() {
            for expanded in self.node(child, owner, scope, depth) {
                out.push(expanded);
            }
        }
        vec![out]
    }

    /// Expand one instance of a component.
    fn instance(
        &mut self,
        instance: &Node,
        owner: &Tree,
        scope: &BTreeMap<String, Bound>,
        depth: usize,
    ) -> Node {
        let name = instance.tag().to_owned();

        if depth >= MAX_DEPTH {
            return self.fail(Rule::TooDeep, &name, "");
        }
        if self.stack.iter().any(|seen| seen == &name) {
            let mut path = self.stack.clone();
            path.push(name.clone());
            return self.fail(Rule::Cycle, &name, &path.join(" → "));
        }
        let Some(component) = self.library.get(&name) else {
            return self.fail(Rule::UnknownComponent, &name, "");
        };

        // Build the inner scope: declared defaults, then what the instance says.
        let mut inner: BTreeMap<String, Bound> = BTreeMap::new();
        for prop in component.props.iter() {
            if let Some(default) = &prop.default {
                inner.insert(prop.name.clone(), Bound::Value(default.clone()));
            }
        }

        for (prop, value) in instance.prefixed(key::PROP) {
            let Some(declared) = component.props.get(prop) else {
                return self.fail(Rule::UndeclaredProp, &name, prop);
            };
            if !declared.ty.accepts(value) {
                return self.fail(Rule::BadValue, &name, &format!("{prop}={}", unquote(value)));
            }
            inner.insert(prop.to_owned(), Bound::Value(value.to_owned()));
        }

        // A `bind:` on an instance forwards one of *this* scope's values.
        for (prop, from) in instance.prefixed(key::BIND) {
            if !component.props.contains(prop) {
                return self.fail(Rule::UndeclaredProp, &name, prop);
            }
            match scope.get(from) {
                Some(bound) => {
                    inner.insert(prop.to_owned(), bound.clone());
                }
                None => {
                    inner.remove(prop);
                }
            }
        }

        // Children: the default slot, plus any child marked for a named one.
        let mut default_slot: Vec<Node> = Vec::new();
        for child in instance.children() {
            let slot = child.prefixed(key::SLOT).next().map(|(n, _)| n.to_owned());
            let mut cleaned = child.clone();
            if let Some(slot) = &slot {
                cleaned.remove(&format!("{}{slot}", key::SLOT));
            }
            let expanded = self.node(&cleaned, owner, scope, depth);
            match slot {
                Some(slot) => {
                    if !component.props.contains(&slot) {
                        return self.fail(Rule::UnknownSlot, &name, &slot);
                    }
                    inner.insert(slot, Bound::Elements(expanded));
                }
                None => default_slot.extend(expanded),
            }
        }
        if !default_slot.is_empty() {
            inner.insert("children".to_owned(), Bound::Elements(default_slot));
        }

        // Expand the component's body in that scope.
        self.stack.push(name.clone());
        let mut expanded = self
            .node(&component.root, component, &inner, depth + 1)
            .into_iter()
            .next()
            .unwrap_or_else(Node::fragment);
        self.stack.pop();

        // The instance's own className is an override over whatever the body
        // resolved to — that is what "an instance setting p-6 over a base p-4"
        // means (`0004-document-format.md`).
        if let Some(over) = instance.get(key::CLASS) {
            let base = expanded.get(key::CLASS).unwrap_or_default().to_owned();
            expanded.set(key::CLASS, &self.merged(&base, over));
        }
        expanded
    }

    /// Settle a node's `className`, resolving a `cva` binding if it has one.
    fn resolve_class(
        &mut self,
        out: &mut Node,
        node: &Node,
        owner: &Tree,
        scope: &BTreeMap<String, Bound>,
    ) {
        let Some(call) = node.get(key::CVA) else {
            return;
        };
        // The binding is consumed: what the renderer needs is classes, and
        // leaving the call behind would invite something downstream to resolve
        // it a second time.
        out.remove(key::CVA);

        let Some(binding) = parse_binding(call) else {
            return;
        };
        let Some(table) = owner.cva.get(&binding.table) else {
            let component = owner.name.clone();
            self.fail(Rule::UnknownVariantTable, &component, &binding.table);
            return;
        };

        let mut selected = BTreeMap::new();
        for (variant, from) in &binding.args {
            if let Some(Bound::Value(value)) = scope.get(from) {
                selected.insert(variant.clone(), unquote(value));
            }
        }

        let resolved = table.resolve(&selected);
        let existing = node.get(key::CLASS).unwrap_or_default();
        let merged = if existing.is_empty() {
            resolved
        } else {
            self.merged(&resolved, existing)
        };
        if merged.is_empty() {
            out.remove(key::CLASS);
        } else {
            out.set(key::CLASS, &merged);
        }
    }

    /// `over` on top of `base`, by the subset's conflict rules.
    fn merged(&self, base: &str, over: &str) -> String {
        let (base_list, _) = parse_classes(base, self.theme);
        let (over_list, _) = parse_classes(over, self.theme);
        let kept = merge(base_list.accepted(), over_list.accepted());

        let mut parts: Vec<String> = kept.iter().map(crate::class::Class::text).collect();
        // Inert classes are preserved from both sides, in order. We do not know
        // what they set, so they can neither override nor be overridden (D-055).
        parts.extend(base_list.inert().iter().cloned());
        parts.extend(over_list.inert().iter().cloned());
        parts.join(" ")
    }
}

/// A node that is the tag it renders, for a text node its content.
///
/// Used only to key a memo, so it needs to be stable and cheap rather than
/// cryptographic.
impl Node {
    fn digest(&self) -> String {
        let mut out = String::new();
        out.push_str(self.tag());
        if let Some(text) = self.get(key::TEXT) {
            out.push(':');
            out.push_str(text);
        }
        if let Some(class) = self.get(key::CLASS) {
            out.push('#');
            out.push_str(class);
        }
        for (name, value) in self.prefixed(key::PROP) {
            out.push('|');
            out.push_str(name);
            out.push('=');
            out.push_str(value);
        }
        for child in self.children() {
            out.push('(');
            out.push_str(&child.digest());
            out.push(')');
        }
        out
    }
}
