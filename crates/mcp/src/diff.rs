//! What a mutating tool *would* do, before it does it.
//!
//! **Dry run is mandatory on every mutating tool** (`0009-mcp-surface.md`).
//! An agent will eventually try to wreck a designer's live file, and the
//! preview is what makes an unlimited free surface safe to offer rather than
//! a liability we tolerate.
//!
//! A diff describes changes in the document's own vocabulary — "set `fill` on
//! node 7 from `#111` to `#f00`" — rather than listing CRDT ops. The ops are
//! the mechanism; a human accepting or rejecting a pending agent change is
//! reading about their design.

use serde::{Deserialize, Serialize};

/// One change, as a person would describe it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    #[serde(rename_all = "camelCase")]
    SetProperty {
        node: u64,
        key: String,
        /// Absent when the property is being set for the first time, which is
        /// different from being set to an empty string and reads differently
        /// in a review.
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        to: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateNode { node: u64, parent: u64 },
    #[serde(rename_all = "camelCase")]
    RemoveNode {
        node: u64,
        /// How many descendants go with it. A removal that silently takes
        /// forty nodes should not look like a removal that takes one.
        descendants: usize,
    },
    #[serde(rename_all = "camelCase")]
    MoveNode {
        node: u64,
        from_parent: u64,
        to_parent: u64,
    },
}

/// Everything a call would change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diff {
    pub changes: Vec<Change>,
}

impl Diff {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, change: Change) {
        self.changes.push(change);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    /// One line per change, for a terminal agent that renders text.
    #[must_use]
    pub fn summary(&self) -> String {
        if self.changes.is_empty() {
            return "no changes".to_owned();
        }
        self.changes
            .iter()
            .map(|c| match c {
                Change::SetProperty {
                    node,
                    key,
                    from,
                    to,
                } => match from {
                    Some(old) => format!("node {node}: {key} {old} → {to}"),
                    None => format!("node {node}: {key} = {to} (new)"),
                },
                Change::CreateNode { node, parent } => {
                    format!("node {node}: created under {parent}")
                }
                Change::RemoveNode { node, descendants } if *descendants > 0 => {
                    format!("node {node}: removed, with {descendants} descendant(s)")
                }
                Change::RemoveNode { node, .. } => format!("node {node}: removed"),
                Change::MoveNode {
                    node,
                    from_parent,
                    to_parent,
                } => {
                    format!("node {node}: moved from {from_parent} to {to_parent}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{Change, Diff};

    #[test]
    fn a_new_property_reads_differently_from_a_changed_one() {
        let mut diff = Diff::new();
        diff.push(Change::SetProperty {
            node: 7,
            key: "fill".to_owned(),
            from: Some("#111".to_owned()),
            to: "#f00".to_owned(),
        });
        diff.push(Change::SetProperty {
            node: 7,
            key: "radius".to_owned(),
            from: None,
            to: "8".to_owned(),
        });

        let text = diff.summary();
        assert!(text.contains("fill #111 → #f00"));
        // Setting something for the first time is not the same as changing it,
        // and a reviewer should be able to see which happened.
        assert!(text.contains("radius = 8 (new)"));
    }

    #[test]
    fn a_removal_says_how_much_goes_with_it() {
        let mut diff = Diff::new();
        diff.push(Change::RemoveNode {
            node: 3,
            descendants: 41,
        });
        // A removal that silently takes forty-one nodes must not look like one
        // that takes none — this is the preview's whole job.
        assert!(diff.summary().contains("41 descendant"));

        let mut single = Diff::new();
        single.push(Change::RemoveNode {
            node: 3,
            descendants: 0,
        });
        assert!(!single.summary().contains("descendant"));
    }

    #[test]
    fn an_empty_diff_says_so_rather_than_being_blank() {
        // A blank preview reads as a broken tool. "no changes" is an answer.
        assert_eq!(Diff::new().summary(), "no changes");
        assert!(Diff::new().is_empty());
    }

    #[test]
    fn a_diff_survives_json() {
        let mut diff = Diff::new();
        diff.push(Change::MoveNode {
            node: 2,
            from_parent: 1,
            to_parent: 9,
        });
        let text = serde_json::to_string(&diff).expect("serialises");
        assert_eq!(serde_json::from_str::<Diff>(&text).expect("parses"), diff);
        // The tag is what lets an agent branch without guessing.
        assert!(text.contains("\"kind\":\"moveNode\""), "{text}");
    }
}
