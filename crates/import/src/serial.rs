//! The report as JSON: what gets stored on the document and what a tool
//! returns.
//!
//! **Counts up front, detail capped, `total` beside `count`.** A tool result
//! is spent from the agent's context, and an import of a big page can
//! account for thousands of classes. The headline is always complete; the
//! per-entry detail stops at [`DETAIL_CAP`] and says so, because a truncated
//! list that looks complete is worse than an error (AGENTS.md, the Paper
//! `find_nodes` trap).

use serde_json::{Value, json};

use crate::report::{Disposition, Report};

/// How many entries the serialised detail carries. The in-memory [`Report`]
/// keeps everything; this cap is about what goes on the wire and into the
/// document, where the full list would be paid for on every read.
pub const DETAIL_CAP: usize = 200;

/// The headline counts alone: what a dialog or a tool result leads with.
#[must_use]
pub fn counts(report: &Report) -> Value {
    json!({
        "mapped": report.mapped(),
        "normalised": report.normalised(),
        "inert": report.inert(),
        "dropped": report.dropped(),
        "tokenConflicts": report.token_conflicts.len(),
    })
}

/// The whole report as JSON: counts, headline, capped detail, conflicts.
#[must_use]
pub fn to_json(report: &Report) -> Value {
    let entries: Vec<Value> = report
        .entries
        .iter()
        .take(DETAIL_CAP)
        .map(|entry| {
            let (disposition, extra) = match &entry.disposition {
                Disposition::Mapped => ("mapped", None),
                Disposition::Normalised { to } => ("normalised", Some(("to", to.clone()))),
                Disposition::Inert => ("inert", None),
                Disposition::Dropped { reason } => ("dropped", Some(("reason", reason.clone()))),
            };
            let mut object = json!({
                "node": entry.node,
                "item": entry.item,
                "disposition": disposition,
            });
            if let Some((key, value)) = extra {
                object[key] = json!(value);
            }
            object
        })
        .collect();
    let conflicts: Vec<Value> = report
        .token_conflicts
        .iter()
        .map(|(name, ours, theirs, arrived_as)| {
            json!({
                "name": name,
                "ours": ours,
                "theirs": theirs,
                "arrivedAs": arrived_as,
            })
        })
        .collect();
    json!({
        "counts": counts(report),
        "headline": report.headline(),
        "entries": entries,
        "count": entries.len(),
        "total": report.entries.len(),
        "tokenConflicts": conflicts,
    })
}

/// The string form, for a document property.
#[must_use]
pub fn to_string(report: &Report) -> String {
    to_json(report).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Disposition;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn detail_is_capped_and_total_stands_beside_count() {
        let mut report = Report::new();
        for i in 0..(DETAIL_CAP + 7) {
            report.push(&format!("node-{i}"), "flex", Disposition::Mapped);
        }
        let value = to_json(&report);
        assert_eq!(value["count"], json!(DETAIL_CAP));
        assert_eq!(value["total"], json!(DETAIL_CAP + 7));
        assert_eq!(value["counts"]["mapped"], json!(DETAIL_CAP + 7));
    }

    #[test]
    fn every_disposition_serialises_with_its_payload() {
        let mut report = Report::new();
        report.push("a", "flex", Disposition::Mapped);
        report.push(
            "a",
            "flex-grow-0",
            Disposition::Normalised {
                to: "grow-0".to_owned(),
            },
        );
        report.push("b", "[mask-type:luminance]", Disposition::Inert);
        report.push(
            "c",
            "import",
            Disposition::Dropped {
                reason: "only cva and relative imports mean anything here".to_owned(),
            },
        );
        report.token_conflicts.push((
            "accent".to_owned(),
            "#ECEDEE".to_owned(),
            "#006FEE".to_owned(),
            "accent-paper".to_owned(),
        ));
        let value = to_json(&report);
        assert_eq!(value["entries"][1]["to"], json!("grow-0"));
        assert!(
            value["entries"][3]["reason"]
                .as_str()
                .is_some_and(|r| r.contains("cva"))
        );
        assert_eq!(
            value["tokenConflicts"][0]["arrivedAs"],
            json!("accent-paper")
        );
        assert_eq!(value["counts"]["tokenConflicts"], json!(1));
    }
}
