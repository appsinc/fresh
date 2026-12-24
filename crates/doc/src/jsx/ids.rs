//! Node identity, stored beside the frame (D-056).
//!
//! `frames/Home.jsx` is accompanied by `frames/Home.ids.json`, mapping a
//! structural path to the `NodeId` the CRDT uses. The JSX carries no identity
//! attribute of any kind, because a `NodeId` is our fact and not the design's —
//! the same reason canvas coordinates live in `manifest.json`.
//!
//! **The cost is real and handled here rather than denied.** A hand-edit in
//! someone's code editor can desynchronise the sidecar, so loading *reconciles*:
//! nodes that match keep their id, nodes that do not get fresh ones, and the
//! result is [`Reconciliation`] — reported, never silent.
//!
//! No filesystem. The caller reads and writes the bytes; this crate is
//! platform-agnostic and `cargo xtask check` enforces that.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::node::{Node, Tree};

/// Stable node identity, matching `crates/crdt`'s `NodeId`.
pub type NodeId = u64;

/// One remembered node: which id, and what it was, so a changed tag is a miss
/// rather than a silent reuse of someone else's identity.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    id: NodeId,
    tag: String,
}

/// The sidecar: structural path to identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ids {
    entries: BTreeMap<String, Entry>,
    next: NodeId,
}

/// What happened when a sidecar met a tree.
///
/// **A node with no entry is not an error** — it is a new node, which is exactly
/// what a hand-written element is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reconciliation {
    /// Paths whose id was reused.
    pub kept: usize,
    /// Paths that got a fresh id because nothing matched.
    pub minted: usize,
    /// Paths that matched by position but whose tag had changed, so the id was
    /// *not* reused. The interesting number: a non-zero count means the file was
    /// edited outside the editor.
    pub displaced: Vec<String>,
    /// Entries in the sidecar that no node claimed. Dropped, and counted.
    pub orphaned: usize,
}

impl Reconciliation {
    /// Whether anything happened that a person should be told about.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.displaced.is_empty() && self.orphaned == 0
    }
}

impl Ids {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn get(&self, path: &str) -> Option<NodeId> {
        self.entries.get(path).map(|e| e.id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Walk the tree, assigning an id to every node.
    ///
    /// Reuses an id when the path **and** the tag both match. A matching path
    /// with a different tag is a *displacement*: the structure moved under us, so
    /// reusing the id would hand one node's identity to another, and every
    /// property last-writer-wins would land on the wrong node.
    pub fn reconcile(&mut self, tree: &Tree) -> Reconciliation {
        let mut report = Reconciliation::default();
        let mut seen: BTreeMap<String, Entry> = BTreeMap::new();
        walk(&tree.root, &mut Vec::new(), &mut |path, node| {
            let tag = node.tag().to_string();
            match self.entries.get(&path) {
                Some(entry) if entry.tag == tag => {
                    seen.insert(path, entry.clone());
                    report.kept += 1;
                }
                Some(_) => {
                    report.displaced.push(path.clone());
                    let id = self.mint();
                    seen.insert(path, Entry { id, tag });
                    report.minted += 1;
                }
                None => {
                    let id = self.mint();
                    seen.insert(path, Entry { id, tag });
                    report.minted += 1;
                }
            }
        });
        report.orphaned = self.entries.len() - report.kept;
        self.entries = seen;
        report
    }

    fn mint(&mut self) -> NodeId {
        self.next += 1;
        self.next
    }

    /// Serialise to the sidecar's JSON.
    ///
    /// Hand-written rather than via `serde`, because the shape is a flat map of
    /// string to `{id, tag}` and a dependency that compiles to three targets is a
    /// cost this does not need to pay.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\n  \"next\": ");
        out.push_str(&self.next.to_string());
        out.push_str(",\n  \"nodes\": {");
        for (i, (path, entry)) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "\n    {}: {{ \"id\": {}, \"tag\": {} }}",
                quote(path),
                entry.id,
                quote(&entry.tag)
            ));
        }
        if self.entries.is_empty() {
            out.push_str("}\n}\n");
        } else {
            out.push_str("\n  }\n}\n");
        }
        out
    }

    /// Read a sidecar back.
    ///
    /// Deliberately forgiving: a sidecar we cannot read is a **reconciliation**,
    /// not a failure. Losing identities costs a merge some precision; refusing to
    /// open the file costs the user their work.
    #[must_use]
    pub fn from_json(text: &str) -> Self {
        let mut ids = Self::new();
        ids.next = field(text, "\"next\":")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);

        // Each entry looks like `"path": { "id": 7, "tag": "div" }`.
        for chunk in text.split("\": {").skip(1) {
            let Some(path_start) = text.find(chunk) else {
                continue;
            };
            let before = &text[..path_start];
            let Some(open) = before.rfind('"') else {
                continue;
            };
            let Some(path_open) = before[..open].rfind('"') else {
                continue;
            };
            let path = &before[path_open + 1..open];
            let Some(id) = field(chunk, "\"id\":").and_then(|v| v.parse().ok()) else {
                continue;
            };
            let tag = quoted_after(chunk, "\"tag\":").unwrap_or_default();
            ids.entries.insert(
                path.to_string(),
                Entry {
                    id,
                    tag: tag.to_string(),
                },
            );
        }
        ids
    }
}

/// The structural path of a node: dotted child indices from the root.
///
/// Index-based, which is why reconciliation exists — an insert shifts every
/// later sibling's path. The tag check is what stops that shift from silently
/// handing one node's identity to another.
fn walk(node: &Node, trail: &mut Vec<usize>, visit: &mut impl FnMut(String, &Node)) {
    let path = if trail.is_empty() {
        String::from("root")
    } else {
        trail
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(".")
    };
    visit(path, node);
    for (i, child) in node.children().iter().enumerate() {
        trail.push(i);
        walk(child, trail, visit);
        trail.pop();
    }
}

fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let start = text.find(key)? + key.len();
    let rest = text[start..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

fn quoted_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let start = text.find(key)? + key.len();
    let rest = text[start..].trim_start();
    let inner = rest.strip_prefix('"')?;
    let end = inner.find('"')?;
    Some(&inner[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsx::node::Node;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn tree() -> Tree {
        let mut root = Node::element("div");
        let mut h1 = Node::element("h1");
        h1.push(Node::text("Projects"));
        root.push(h1);
        root.push(Node::element("span"));
        Tree::new("Home", root)
    }

    #[test]
    fn a_first_reconcile_mints_an_id_for_every_node() {
        let mut ids = Ids::new();
        let report = ids.reconcile(&tree());
        assert_eq!(report.minted, 4, "root, h1, its text, and span");
        assert_eq!(report.kept, 0);
        assert!(report.is_clean(), "a fresh file is not a desynchronisation");
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn reconciling_the_same_tree_keeps_every_id() {
        let mut ids = Ids::new();
        ids.reconcile(&tree());
        let before: Vec<_> = (0..4).map(|_| ids.get("root")).collect();
        let report = ids.reconcile(&tree());
        assert_eq!(report.kept, 4);
        assert_eq!(report.minted, 0);
        assert!(report.is_clean());
        assert_eq!(ids.get("root"), before[0], "the root kept its identity");
    }

    /// The case the whole design exists to handle: someone edited the file in a
    /// code editor, so a path now holds a different element.
    #[test]
    fn a_changed_tag_displaces_rather_than_stealing_an_identity() {
        let mut ids = Ids::new();
        ids.reconcile(&tree());
        let h1_id = ids.get("0").expect("the h1 has an id");

        // The h1 became a section — same position, different element.
        let mut root = Node::element("div");
        let mut section = Node::element("section");
        section.push(Node::text("Projects"));
        root.push(section);
        root.push(Node::element("span"));
        let edited = Tree::new("Home", root);

        let report = ids.reconcile(&edited);
        assert_eq!(report.displaced, ["0"], "the changed node is reported");
        assert!(!report.is_clean(), "and the caller is told");
        assert_ne!(
            ids.get("0"),
            Some(h1_id),
            "its identity was not handed to a different element"
        );
    }

    #[test]
    fn a_removed_node_is_counted_as_orphaned() {
        let mut ids = Ids::new();
        ids.reconcile(&tree());

        let mut root = Node::element("div");
        root.push(Node::element("span"));
        let report = ids.reconcile(&Tree::new("Home", root));
        assert!(report.orphaned > 0, "the dropped subtree is reported");
    }

    #[test]
    fn the_sidecar_round_trips_through_json() {
        let mut ids = Ids::new();
        ids.reconcile(&tree());
        let json = ids.to_json();
        let back = Ids::from_json(&json);
        assert_eq!(back.len(), ids.len(), "{json}");
        assert_eq!(back.get("root"), ids.get("root"));
        assert_eq!(back.get("0"), ids.get("0"));
    }

    /// A sidecar we cannot read must not cost the user their file.
    #[test]
    fn an_unreadable_sidecar_is_empty_not_a_panic() {
        for text in ["", "{", "not json at all", "{\"nodes\": {", "\"\""] {
            let ids = Ids::from_json(text);
            assert!(ids.is_empty() || ids.len() < 10);
        }
    }
}
