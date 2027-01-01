//! Class-string emission: numbers, colours, names, and the final parse gate.
//!
//! Every class the mapper emits goes through `doc::class::parse` before it
//! lands on a node, against the theme the import is building. A class the
//! subset rejects is a mapper bug, and the gate turns that bug into a
//! `Dropped` report entry instead of document state the canvas refuses to
//! draw. The surviving list is the canonical serialisation, so an imported
//! file re-serialises byte-stable from the first save.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::theme::Theme;
use serde_json::Value;

use crate::report::{Disposition, Report};

use super::value;

/// A length or count, at most two decimals, no trailing zeroes: `12`,
/// `12.5`, `0.25`. Class strings are read by people.
pub(super) fn num(v: f64) -> String {
    let negative = v < 0.0;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rounded and bounded by the canvas' own coordinate range"
    )]
    let scaled = libm::round(libm::fabs(v) * 100.0) as u64;
    let whole = scaled / 100;
    let frac = scaled % 100;
    let mut out = String::new();
    if negative && scaled > 0 {
        out.push('-');
    }
    out.push_str(&whole.to_string());
    if frac > 0 {
        out.push('.');
        if frac.is_multiple_of(10) {
            out.push_str(&(frac / 10).to_string());
        } else {
            if frac < 10 {
                out.push('0');
            }
            out.push_str(&frac.to_string());
        }
    }
    out
}

/// `w-[Npx]` and kin.
pub(super) fn px(stem: &str, v: f64) -> String {
    alloc::format!("{stem}-[{}px]", num(v))
}

/// A Figma colour object (`r`/`g`/`b` in 0..=1) as `#RRGGBB`, uppercase,
/// which is how every other path in the product spells a hex.
pub(super) fn hex(colour: &Value) -> Option<String> {
    let channel = |key: &str| -> Option<u8> {
        let v = value::number(colour, key)?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a channel before the cast"
        )]
        Some(libm::round(v.clamp(0.0, 1.0) * 255.0) as u8)
    };
    Some(alloc::format!(
        "#{:02X}{:02X}{:02X}",
        channel("r")?,
        channel("g")?,
        channel("b")?
    ))
}

/// Alpha at or above this threshold is treated as opaque across both tokens
/// and paints, avoiding float noise from the REST API.
pub(super) const OPAQUE_ALPHA: f64 = 0.999;

/// The alpha of a colour object, 1 when absent.
pub(super) fn alpha(colour: &Value) -> f64 {
    value::number(colour, "a").unwrap_or(1.0).clamp(0.0, 1.0)
}

/// A token name from a Figma style or variable name: lowercase, alnum runs
/// joined by one dash (`Brand/Primary 2` becomes `brand-primary-2`).
pub(super) fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut gap = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    if out.is_empty() {
        out.push_str("token");
    }
    out
}

/// The parse gate: utilities in, the canonical class string out.
///
/// Anything the subset rejects is dropped from the node and reported with
/// the parser's own sentence, so nothing lands that the canvas cannot read.
pub(super) fn finish(parts: &[String], theme: &Theme, node: &str, report: &mut Report) -> String {
    let joined = parts.join(" ");
    let (list, parsed) = doc::class::parse(&joined, theme);
    if parsed.rejects().is_empty() {
        return list.text();
    }
    let rejected: Vec<String> = parsed
        .rejects()
        .iter()
        .map(|reject| reject.class().to_string())
        .collect();
    for reject in parsed.rejects() {
        report.push(
            node,
            reject.class(),
            Disposition::Dropped {
                reason: reject.to_string(),
            },
        );
    }
    let kept: Vec<&str> = joined
        .split_whitespace()
        .filter(|part| !rejected.iter().any(|r| r == part))
        .collect();
    let (list, _) = doc::class::parse(&kept.join(" "), theme);
    list.text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn numbers_trim_to_two_decimals() {
        assert_eq!(num(12.0), "12");
        assert_eq!(num(12.5), "12.5");
        assert_eq!(num(0.254), "0.25");
        assert_eq!(num(-3.1000001), "-3.1");
        assert_eq!(num(0.0), "0");
        assert_eq!(num(343.04), "343.04");
    }

    #[test]
    fn colours_read_as_uppercase_hex() {
        let c = json!({ "r": 0.0, "g": 0.43529411764, "b": 0.93333333333, "a": 0.5 });
        assert_eq!(hex(&c).as_deref(), Some("#006FEE"));
        assert!((alpha(&c) - 0.5).abs() < 1e-9);
        assert_eq!(hex(&json!({ "r": 1.0 })), None, "missing channels decline");
    }

    #[test]
    fn slugs_flatten_figma_style_paths() {
        assert_eq!(slug("Brand/Primary 2"), "brand-primary-2");
        assert_eq!(slug("  ink  "), "ink");
        assert_eq!(slug("型"), "token", "nothing usable still names a token");
    }

    #[test]
    fn the_gate_drops_what_the_subset_rejects_and_says_why() {
        let theme = Theme::default();
        let mut report = Report::new();
        let class = finish(
            &["w-[10px]".into(), "bg-nonsensetoken".into()],
            &theme,
            "1:2",
            &mut report,
        );
        assert_eq!(class, "w-[10px]");
        assert_eq!(report.dropped(), 1);
        assert_eq!(report.entries[0].item, "bg-nonsensetoken");
    }
}
