//! The import report: counts up front, detail per node behind them.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

/// What happened to one incoming class, property, or node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Disposition {
    /// Arrived as-is: the subset carries it.
    Mapped,
    /// Rewritten by the one lossless v3 to v4 codemod
    /// (`0004-tailwind-subset.md`), old and new spellings kept.
    Normalised { to: String },
    /// Outside the subset, preserved inert on the node (D-055): the class
    /// string keeps it, the canvas ignores it, the report flags it.
    Inert,
    /// Could not arrive at all. The reason is the parity-gap sentence a
    /// person reads, never an error code.
    Dropped { reason: String },
}

/// One accounted-for item: where it was, what it said, what happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The importing tool's own name for the node (a Figma node id, a JSX
    /// element path), so a person can find it back in the source.
    pub node: String,
    /// The class, property or feature as the source spelled it.
    pub item: String,
    pub disposition: Disposition,
}

/// Every importer ends here. Counts are derived, never stored, so they
/// cannot disagree with the entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub entries: Vec<Entry>,
    /// Token conflicts: same name, different value. Theirs arrived
    /// suffixed, never clobbering (0047's Paper rule); each row is
    /// `(name, ours, theirs, arrived_as)`.
    pub token_conflicts: Vec<(String, String, String, String)>,
}

impl Report {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, node: &str, item: &str, disposition: Disposition) {
        self.entries.push(Entry {
            node: String::from(node),
            item: String::from(item),
            disposition,
        });
    }

    #[must_use]
    pub fn mapped(&self) -> usize {
        self.count(|d| matches!(d, Disposition::Mapped))
    }

    #[must_use]
    pub fn normalised(&self) -> usize {
        self.count(|d| matches!(d, Disposition::Normalised { .. }))
    }

    #[must_use]
    pub fn inert(&self) -> usize {
        self.count(|d| matches!(d, Disposition::Inert))
    }

    #[must_use]
    pub fn dropped(&self) -> usize {
        self.count(|d| matches!(d, Disposition::Dropped { .. }))
    }

    fn count(&self, matches: impl Fn(&Disposition) -> bool) -> usize {
        self.entries
            .iter()
            .filter(|e| matches(&e.disposition))
            .count()
    }

    /// The headline a dialog shows: counts only, never the apology.
    #[must_use]
    pub fn headline(&self) -> String {
        use core::fmt::Write;
        let mut out = String::new();
        let _ = write!(
            out,
            "{} mapped, {} normalised, {} preserved, {} dropped",
            self.mapped(),
            self.normalised(),
            self.inert(),
            self.dropped(),
        );
        if !self.token_conflicts.is_empty() {
            let _ = write!(out, ", {} token conflicts", self.token_conflicts.len());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn counts_derive_from_entries() {
        let mut report = Report::new();
        report.push("1:2", "flex", Disposition::Mapped);
        report.push(
            "1:2",
            "flex-grow-0",
            Disposition::Normalised {
                to: "grow-0".to_string(),
            },
        );
        report.push("1:3", "[mask-type:luminance]", Disposition::Inert);
        report.push(
            "1:4",
            "vector-network",
            Disposition::Dropped {
                reason: "vector networks are post-v1 (D-023 tier 3)".to_string(),
            },
        );
        assert_eq!(
            (
                report.mapped(),
                report.normalised(),
                report.inert(),
                report.dropped()
            ),
            (1, 1, 1, 1),
        );
        assert_eq!(
            report.headline(),
            "1 mapped, 1 normalised, 1 preserved, 1 dropped",
        );
    }

    #[test]
    fn token_conflicts_join_the_headline() {
        let mut report = Report::new();
        report.token_conflicts.push((
            "accent".to_string(),
            "#ECEDEE".to_string(),
            "#006FEE".to_string(),
            "accent-paper".to_string(),
        ));
        assert!(report.headline().ends_with("1 token conflicts"));
    }
}
