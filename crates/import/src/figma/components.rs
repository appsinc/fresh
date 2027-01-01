//! Components, component sets and instances, into the document's component
//! model: a `#component` definition holding printed JSX source, instances as
//! capitalised tags, and a variant axis as an `export const props` +
//! `cva()` matrix where the set's shape supports one.
//!
//! What fits, maps; what does not is dropped with its reason, never
//! approximated. A set maps to the matrix when its variants share one axis
//! and differ only in their root classes: that is exactly what a `cva`
//! table expresses. Anything richer (multi-axis sets, variants that change
//! structure) keeps its default variant as a plain component and reports
//! the rest, because a matrix that guesses attribution is a matrix that
//! lies in the inspector.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::jsx::node::key;
use doc::jsx::{Cva, Node, Prop, PropType, Props, Tree, quote};
use serde_json::Value;

use crate::report::Disposition;

use super::map::{Ctx, Slot, map_node};
use super::value;

/// What the walk registered, and what `Prepared` carries.
#[derive(Default)]
pub(super) struct Registry {
    /// Figma component id to our component name, for instances.
    by_id: BTreeMap<String, String>,
    /// Figma component id to its variant selection, for matrix instances.
    variants_by_id: BTreeMap<String, BTreeMap<String, String>>,
    /// The definitions, in discovery order.
    pub list: Vec<super::Component>,
    taken: BTreeSet<String>,
    /// False while definitions are being collected, true during the page
    /// walk, where a COMPONENT node places an instance of itself.
    placing: bool,
}

impl Registry {
    pub(super) const fn placing(&self) -> bool {
        self.placing
    }

    pub(super) fn resolve(&self, component_id: &str) -> Option<&str> {
        self.by_id.get(component_id).map(String::as_str)
    }

    pub(super) fn variants_of(&self, component_id: &str) -> Option<&BTreeMap<String, String>> {
        self.variants_by_id.get(component_id)
    }

    /// A unique, capitalised component name from a Figma layer name.
    fn mint(&mut self, wanted: &str) -> String {
        let mut base = String::new();
        let mut boundary = true;
        for c in wanted.chars() {
            if c.is_ascii_alphanumeric() {
                if boundary && c.is_ascii_alphabetic() {
                    base.push(c.to_ascii_uppercase());
                } else if !boundary {
                    base.push(c);
                }
                boundary = false;
            } else {
                boundary = true;
            }
        }
        if !base.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            base = alloc::format!("Component{base}");
        }
        let mut name = base.clone();
        let mut n = 1usize;
        while self.taken.contains(&name) {
            n += 1;
            name = alloc::format!("{base}{n}");
        }
        self.taken.insert(name.clone());
        name
    }
}

/// Register every COMPONENT and COMPONENT_SET in the document, before the
/// page walk, so an instance on page one can reference a component defined
/// on page three.
pub(super) fn collect(document: &Value, ctx: &mut Ctx) {
    ctx.components.placing = false;
    let mut stack: Vec<&Value> = alloc::vec![document];
    while let Some(node) = stack.pop() {
        match value::text(node, "type") {
            Some("COMPONENT_SET") => set(node, ctx),
            Some("COMPONENT") => plain(node, ctx),
            _ => {
                for child in value::items(node, "children") {
                    stack.push(child);
                }
            }
        }
    }
    ctx.components.placing = true;
}

/// A standalone component: its subtree is the definition, verbatim.
fn plain(node: &Value, ctx: &mut Ctx) {
    let Some(mut root) = map_node(node, Slot::definition(), ctx) else {
        return;
    };
    root.remove("prop:name");
    let name = ctx.components.mint(value::name(node));
    if register(&name, Tree::new(&name, root), ctx) {
        ctx.components
            .by_id
            .insert(value::id(node).to_string(), name);
    }
}

/// A component set: one variant axis onto the matrix where the variants
/// differ only in their root classes; anything else keeps the first variant
/// and reports what the matrix could not carry.
fn set(node: &Value, ctx: &mut Ctx) {
    let id = value::id(node).to_string();
    let variants: Vec<&Value> = value::items(node, "children")
        .iter()
        .filter(|child| value::text(child, "type") == Some("COMPONENT"))
        .collect();
    let Some(first) = variants.first() else {
        return;
    };

    let selections: Vec<BTreeMap<String, String>> = variants
        .iter()
        .map(|variant| selection_of(value::name(variant)))
        .collect();
    let axes: BTreeSet<&String> = selections.iter().flat_map(BTreeMap::keys).collect();

    let mapped: Vec<Option<Node>> = variants
        .iter()
        .map(|variant| {
            map_node(variant, Slot::definition(), ctx).map(|mut root| {
                root.remove("prop:name");
                root
            })
        })
        .collect();
    let Some(Some(first_root)) = mapped.first().cloned() else {
        return;
    };

    let single_axis = axes.len() == 1 && selections.iter().all(|s| s.len() == 1);
    let class_only = mapped
        .iter()
        .flatten()
        .all(|root| same_but_class(root, &first_root));

    let name = ctx.components.mint(value::name(node));
    if single_axis && class_only && mapped.iter().all(Option::is_some) {
        matrix(
            node,
            &name,
            &variants,
            &selections,
            &mapped,
            first_root,
            ctx,
        );
        return;
    }

    // The honest fallback: the first variant is the component, the rest of
    // the matrix is reported rather than guessed at.
    let reason = if single_axis {
        "its variants change structure, not only classes, and a guessed matrix lies"
    } else {
        "it varies along more than one axis, and class attribution across axes is ambiguous"
    };
    ctx.report.push(
        &id,
        value::name(node),
        Disposition::Dropped {
            reason: alloc::format!(
                "the component set's matrix did not arrive: {reason}; its first \
                 variant arrived as the component"
            ),
        },
    );
    if register(&name, Tree::new(&name, first_root), ctx) {
        ctx.components
            .by_id
            .insert(value::id(first).to_string(), name);
    }
}

/// Build the cva matrix for a single-axis, class-only set.
fn matrix(
    node: &Value,
    name: &str,
    variants: &[&Value],
    selections: &[BTreeMap<String, String>],
    mapped: &[Option<Node>],
    first_root: Node,
    ctx: &mut Ctx,
) {
    let axis = selections[0].keys().next().cloned().unwrap_or_default();
    let roots: Vec<&Node> = mapped.iter().flatten().collect();

    // The base is every class all variants share, in the first variant's
    // order; each value's classes are its own remainder.
    let lists: Vec<Vec<&str>> = roots
        .iter()
        .map(|root| {
            root.get(key::CLASS)
                .unwrap_or_default()
                .split_whitespace()
                .collect()
        })
        .collect();
    let base: Vec<&str> = lists[0]
        .iter()
        .filter(|class| lists.iter().all(|list| list.contains(class)))
        .copied()
        .collect();

    let mut table = Cva {
        base: base.join(" "),
        ..Cva::default()
    };
    let mut values: Vec<String> = Vec::new();
    for (at, selection) in selections.iter().enumerate() {
        let value = selection.values().next().cloned().unwrap_or_default();
        let own: Vec<&str> = lists[at]
            .iter()
            .filter(|class| !base.contains(class))
            .copied()
            .collect();
        table
            .variants
            .entry(axis.clone())
            .or_default()
            .insert(value.clone(), own.join(" "));
        values.push(value);
    }
    let default = values[0].clone();
    table.defaults.insert(axis.clone(), default.clone());

    let mut root = first_root;
    root.remove(key::CLASS);
    root.set(key::CVA, &alloc::format!("styles({{ {axis} }})"));

    let mut tree = Tree::new(name, root);
    tree.props = Props::new(alloc::vec![Prop {
        name: axis.clone(),
        ty: PropType::Variant {
            values: values.clone()
        },
        default: Some(quote(&default)),
    }]);
    tree.cva.insert("styles".to_string(), table);

    if register(name, tree, ctx) {
        for (at, variant) in variants.iter().enumerate() {
            ctx.components
                .by_id
                .insert(value::id(variant).to_string(), name.to_string());
            ctx.components
                .variants_by_id
                .insert(value::id(variant).to_string(), selections[at].clone());
        }
        ctx.report
            .push(value::id(node), value::name(node), Disposition::Mapped);
    }
}

/// Print, verify, and keep one definition. A source our own parser refuses
/// is a printer bug surfaced honestly: the component is dropped with the
/// parser's sentence rather than stored broken.
fn register(name: &str, mut tree: Tree, ctx: &mut Ctx) -> bool {
    sanitise_text(&mut tree.root, name, ctx);
    let source = doc::jsx::print_frame(&tree);
    match doc::jsx::parse_frame(&source, name) {
        Ok(_) => {
            ctx.components.list.push(super::Component {
                name: name.to_string(),
                source,
            });
            true
        }
        Err(failure) => {
            ctx.report.push(
                name,
                "component definition",
                Disposition::Dropped {
                    reason: alloc::format!(
                        "the definition did not survive serialisation: {failure}"
                    ),
                },
            );
            false
        }
    }
}

/// `Size=Large, State=Hover` into its axis map.
fn selection_of(name: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in name.split(',') {
        if let Some((axis, value)) = pair.split_once('=') {
            out.insert(super::classes::slug(axis.trim()), value.trim().to_string());
        }
    }
    out
}

/// Whether two trees are identical everywhere but their roots' class
/// strings: the shape a cva matrix can express.
fn same_but_class(a: &Node, b: &Node) -> bool {
    let strip = |node: &Node| {
        let mut bare = node.clone();
        bare.remove(key::CLASS);
        bare
    };
    strip(a) == strip(b)
}

/// JSX text cannot carry braces or angle brackets; a component's source is
/// printed JSX, so the rare glyph is substituted and reported rather than
/// breaking the whole definition. Layer names are dropped from definitions
/// for the printer's reason (`crates/mcp`'s `printed` does the same): a raw
/// name is not a JSX attribute value.
fn sanitise_text(node: &mut Node, component: &str, ctx: &mut Ctx) {
    node.remove("prop:name");
    if let Some(text) = node.get(key::TEXT) {
        if text.contains(['{', '}', '<', '>']) {
            let safe: String = text
                .chars()
                .map(|c| match c {
                    '{' | '<' => '(',
                    '}' | '>' => ')',
                    other => other,
                })
                .collect();
            ctx.report.push(
                component,
                text,
                Disposition::Normalised { to: safe.clone() },
            );
            node.set(key::TEXT, &safe);
        }
        return;
    }
    let children: Vec<Node> = node.children().to_vec();
    node.clear_children();
    for mut child in children {
        sanitise_text(&mut child, component, ctx);
        node.push(child);
    }
}

/// An instance in the page walk: a leaf when its component registered and
/// nothing is overridden, the resolved subtree otherwise.
pub(super) fn instance(node: &Value, slot: Slot, ctx: &mut Ctx) -> Option<Node> {
    let component_id = value::text(node, "componentId")
        .unwrap_or_default()
        .to_string();
    let id = value::id(node).to_string();

    let overridden = value::items(node, "overrides")
        .iter()
        .filter(|entry| {
            value::text(entry, "id") != Some(&id)
                && !value::items(entry, "overriddenFields").is_empty()
        })
        .count();
    let registered = ctx
        .components
        .resolve(&component_id)
        .map(ToString::to_string);

    match registered {
        Some(name) if overridden == 0 => {
            let mut leaf = super::map::shell(node, slot, ctx);
            leaf.set(key::TAG, &name);
            if let Some(selection) = ctx.components.variants_of(&component_id).cloned() {
                // The instance's own choices override the variant component's.
                let mut chosen = selection;
                if let Some(properties) = node.get("componentProperties").and_then(Value::as_object)
                {
                    for (prop, property) in properties {
                        if value::text(property, "type") == Some("VARIANT")
                            && let Some(v) = value::text(property, "value")
                        {
                            chosen.insert(super::classes::slug(prop), v.to_string());
                        }
                    }
                }
                for (axis, value) in &chosen {
                    leaf.set(&alloc::format!("{}{axis}", key::PROP), &quote(value));
                }
            }
            ctx.report.push(&id, value::name(node), Disposition::Mapped);
            Some(leaf)
        }
        Some(name) => {
            ctx.report.push(
                &id,
                value::name(node),
                Disposition::Dropped {
                    reason: alloc::format!(
                        "the instance of {name} arrived detached: {overridden} \
                         overridden field(s) inside it cannot ride on an instance"
                    ),
                },
            );
            super::map::frame(node, slot, ctx)
        }
        None => {
            ctx.report.push(
                &id,
                value::name(node),
                Disposition::Dropped {
                    reason: "the instance's component is not in this file (a library \
                             component), so it arrived detached"
                        .to_string(),
                },
            );
            super::map::frame(node, slot, ctx)
        }
    }
}
