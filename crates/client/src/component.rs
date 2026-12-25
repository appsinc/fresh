//! Components in the document, and the instances that select from them.
//!
//! `0038-variants-and-components.md` is normative. `0010-roadmap.md` names the
//! hard part — *"override preservation across swaps is deceptively hard and is
//! exactly where competitors lose designers' trust"* — and the answer is a
//! storage decision rather than an algorithm:
//!
//! **An instance's `class` holds overrides and nothing else.** Composition
//! happens at read time, `merge(cva.resolve(selection), overrides)`. If a write
//! ever stored the *resolved* classes on an instance, changing a variant would
//! have to rewrite them, and whatever the designer had overridden would go with
//! them. That is not a bug to fix later; it is decided on the first write.
//!
//! So the property worth testing is not "overrides survive a variant change".
//! It is that **no write path can bake a resolved class into an instance** —
//! which is stronger, and is what `tests/components.rs` asserts.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;
use doc::class::parse as parse_classes;
use doc::conflict::merge;
use doc::jsx::{Cva, Library, PropType, Tree, parse_frame};
use doc::theme::Theme;

use crate::command::{Command, Place};
use crate::editor::{Editor, ROOT};
use crate::tree::TAG;

/// The tag marking a component definition. Not an element name, so it cannot
/// collide — the convention `#text` and `#frag` set, and `#theme` followed.
pub const TAG_VALUE: &str = "#component";
/// The property holding a component's JSX, verbatim.
pub const SOURCE: &str = "prop:source";
/// The property holding a component's name.
pub const NAME: &str = "prop:name";

/// Every component definition node in the document.
#[must_use]
pub fn nodes(editor: &Editor) -> Vec<NodeId> {
    editor
        .children(ROOT)
        .into_iter()
        .filter(|node| editor.document().get(*node, TAG) == Some(TAG_VALUE))
        .collect()
}

/// The components this document can resolve against.
///
/// Parsed on demand, like a class string is. A component that will not parse is
/// simply absent, and an instance of it then fails with `UnknownComponent` —
/// which is true, actionable, and already what `jsx::expand` reports.
#[must_use]
pub fn library(editor: &Editor) -> Library {
    nodes(editor)
        .into_iter()
        .filter_map(|node| {
            let name = editor.document().get(node, NAME)?;
            let source = editor.document().get(node, SOURCE)?;
            parse_frame(source, name).ok()
        })
        .collect()
}

/// The command that adds a component definition.
#[must_use]
pub fn declare(name: &str, source: &str) -> Command {
    Command::Insert {
        parent: ROOT,
        // First, beside the theme: definitions are not layers and their place
        // among layers is meaningless, but one that moved would make every
        // document diff noisier than the edit that caused it.
        place: Place::First,
        props: alloc::vec![
            (TAG.to_string(), TAG_VALUE.to_string()),
            (NAME.to_string(), name.to_string()),
            (SOURCE.to_string(), source.to_string()),
        ],
    }
}

/// The component a node is an instance of, if it is one.
///
/// A node's `tag` is its element name, which for an instance **is** the
/// component's name — `<Button />`. So this is a library lookup rather than a
/// separate property: one fact, stored once.
#[must_use]
pub fn component_of<'a>(editor: &Editor, node: NodeId, library: &'a Library) -> Option<&'a Tree> {
    library.get(editor.document().get(node, TAG)?)
}

/// What an instance has selected, from its `prop:` properties.
///
/// Only the props the component declares as variants. A `prop:` that is not a
/// variant is a text or boolean prop and is not part of the class selection.
#[must_use]
pub fn selection(editor: &Editor, node: NodeId, tree: &Tree) -> BTreeMap<String, String> {
    tree.props
        .iter()
        .filter(|prop| matches!(prop.ty, PropType::Variant { .. }))
        .filter_map(|prop| {
            let key = alloc::format!("prop:{}", prop.name);
            let value = editor.document().get(node, &key)?;
            // **Empty means unset**, repo-wide. There is no op for "unset", so
            // the inverse of a `Set` that created a property is the empty
            // string (`crates/client/src/editor.rs`) — which means undoing a
            // variant selection leaves `prop:variant = ""`. Reading that as a
            // *selection* would override the component's default with nothing
            // and the instance would lose its variant classes entirely.
            // `Theme::from_node` already skips empties for the same reason.
            (!value.is_empty()).then(|| (prop.name.clone(), value.to_string()))
        })
        .collect()
}

/// One axis the inspector draws: a variant prop and its values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Axis {
    pub name: String,
    /// In declaration order, which is the order the panel lists them.
    pub values: Vec<String>,
    /// What this instance has, with the component's default filled in.
    pub selected: String,
}

/// The variant axes of an instance, with its current selection.
///
/// Declaration order, not name order: `Props` keeps the order the component
/// was written in, and that is the order a designer expects to read.
#[must_use]
pub fn axes(editor: &Editor, node: NodeId, tree: &Tree) -> Vec<Axis> {
    let chosen = selection(editor, node, tree);
    let defaults = table(tree)
        .map(|cva| cva.effective(&chosen))
        .unwrap_or(chosen);
    tree.props
        .iter()
        .filter_map(|prop| {
            let PropType::Variant { values } = &prop.ty else {
                return None;
            };
            let selected = defaults
                .get(&prop.name)
                .cloned()
                .or_else(|| prop.default.as_ref().map(|d| doc::jsx::unquote(d)))
                .or_else(|| values.first().cloned())
                .unwrap_or_default();
            Some(Axis {
                name: prop.name.clone(),
                values: values.clone(),
                selected,
            })
        })
        .collect()
}

/// The component's `cva()` table.
///
/// A component declares at most one that drives its root. More than one is
/// legal and common — a table per element — but only the first is the root's,
/// and the root is what an instance's class merges with.
#[must_use]
pub fn table(tree: &Tree) -> Option<&Cva> {
    tree.cva.values().next()
}

/// An instance's overrides — its own `class`, which is all it ever stores.
#[must_use]
pub fn overrides(editor: &Editor, node: NodeId) -> &str {
    editor
        .document()
        .get(node, crate::layout::CLASS)
        .unwrap_or_default()
}

/// The classes an instance actually renders with.
///
/// `merge(resolved, overrides)` — the instance wins, by the same conflict rules
/// an instance override has always used (`0004-document-format.md`). This is
/// the only place the two halves meet, and they meet on **read**.
#[must_use]
pub fn classes(editor: &Editor, node: NodeId, library: &Library, theme: &Theme) -> String {
    let own = overrides(editor, node);
    // Canonical even when there is nothing to compose, so an instance of a
    // missing component and an ordinary node produce the same spelling. A
    // reader that got merge order from one path and canonical order from the
    // other would be comparing strings that mean the same thing.
    let resolved = component_of(editor, node, library)
        .and_then(|tree| Some((tree, table(tree)?)))
        .map_or_else(String::new, |(tree, cva)| {
            cva.resolve(&selection(editor, node, tree))
        });

    let (base, _) = parse_classes(&resolved, theme);
    let (over, _) = parse_classes(own, theme);
    let kept = merge(base.accepted(), over.accepted());

    let mut parts: Vec<String> = kept.iter().map(doc::class::Class::text).collect();
    // Inert classes from both sides, in order. We do not know what they set, so
    // they can neither override nor be overridden (D-055).
    parts.extend(base.inert().iter().cloned());
    parts.extend(over.inert().iter().cloned());
    parts.join(" ")
}

/// The command that selects a variant value on an instance.
///
/// A `Command::Set` on a `prop:`, which is what the attribute serialises to. It
/// cannot touch `class`, which is why overrides survive — not because anything
/// is careful, but because this write has no access to them.
///
/// `None` when the node is not an instance, or the component does not declare
/// that axis — so a caller leaves the control disabled rather than writing a
/// prop nothing reads.
#[must_use]
pub fn set_variant(
    editor: &Editor,
    node: NodeId,
    library: &Library,
    axis: &str,
    value: &str,
) -> Option<Command> {
    let tree = component_of(editor, node, library)?;
    let prop = tree.props.get(axis)?;
    if !prop.ty.accepts(value) {
        return None;
    }
    Some(Command::Set {
        node,
        key: alloc::format!("prop:{axis}"),
        value: value.to_string(),
    })
}

/// The command that swaps an instance to a different component.
///
/// Sets the tag and nothing else. The instance's `class` is untouched, so
/// overrides survive by construction, and a selection the new component does
/// not declare is **kept rather than deleted**: `Cva::resolve` ignores a value
/// it does not know, so the instance renders correctly and swapping back
/// restores it. Deleting it would make a swap lossy in a way a designer cannot
/// see until they swap back — the exact shape of losing their trust.
#[must_use]
pub fn swap(editor: &Editor, node: NodeId, component: &str) -> Option<Command> {
    editor.is_live(node).then(|| Command::Set {
        node,
        key: TAG.to_string(),
        value: component.to_string(),
    })
}
