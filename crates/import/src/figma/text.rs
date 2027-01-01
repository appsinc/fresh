//! TEXT nodes, as `#text` layers wearing the section-10 typography classes.
//!
//! The spellings are the ones `crates/client/src/text.rs` resolves:
//! `text-[Npx]`, `font-<family token>`, `font-<weight>`, `leading-[Npx]`,
//! `tracking-[Npx]`, the alignment keywords, the case transforms and the
//! decoration flags. A family lands as a `--font-*` token carrying the real
//! family name, so a build that cannot draw it says so honestly (Phase C's
//! missing-font marker) instead of substituting in silence.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::theme::Namespace;
use serde_json::Value;

use crate::report::Disposition;

use super::classes::num;
use super::map::Ctx;
use super::paint;
use super::value;

/// The typography classes of a TEXT node's `style`, plus its text colour.
pub(super) fn classes(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let style = node.get("style").unwrap_or(&Value::Null);

    if let Some(family) = value::text(style, "fontFamily") {
        let token = ctx.tokens.add(
            Namespace::Font,
            family,
            &alloc::format!("\"{}\"", family.replace('"', "")),
        );
        out.push(alloc::format!("font-{token}"));
    }
    if let Some(weight) = value::number(style, "fontWeight") {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a font weight is 1..=1000 by the format's contract"
        )]
        let weight = libm::round(weight.clamp(1.0, 1000.0)) as u16;
        if weight != 400 {
            if weight.is_multiple_of(100) {
                out.push(alloc::format!("font-{weight}"));
            } else {
                // An odd weight rides through a weight token; the bare form
                // only admits the hundreds.
                let token = ctx.tokens.add(
                    Namespace::FontWeight,
                    &alloc::format!("w{weight}"),
                    &weight.to_string(),
                );
                out.push(alloc::format!("font-{token}"));
            }
        }
    }
    if let Some(size) = value::number(style, "fontSize").filter(|s| *s > 0.0) {
        out.push(alloc::format!("text-[{}px]", num(size)));
    }
    if value::text(style, "lineHeightUnit").is_some_and(|unit| unit != "INTRINSIC_%")
        && let Some(leading) = value::number(style, "lineHeightPx").filter(|l| *l > 0.0)
    {
        out.push(alloc::format!("leading-[{}px]", num(leading)));
    }
    if let Some(tracking) = value::number(style, "letterSpacing").filter(|t| *t != 0.0) {
        out.push(alloc::format!("tracking-[{}px]", num(tracking)));
    }
    match value::text(style, "textAlignHorizontal") {
        Some("CENTER") => out.push("text-center".to_string()),
        Some("RIGHT") => out.push("text-right".to_string()),
        Some("JUSTIFIED") => out.push("text-justify".to_string()),
        _ => {}
    }
    match value::text(style, "textAlignVertical") {
        Some("CENTER") => out.push("align-middle".to_string()),
        Some("BOTTOM") => out.push("align-bottom".to_string()),
        _ => {}
    }
    match value::text(style, "textCase") {
        Some("UPPER") => out.push("uppercase".to_string()),
        Some("LOWER") => out.push("lowercase".to_string()),
        Some("TITLE") => out.push("capitalize".to_string()),
        Some(case @ ("SMALL_CAPS" | "SMALL_CAPS_FORCED")) => ctx.report.push(
            value::id(node),
            &alloc::format!("textCase={case}"),
            Disposition::Dropped {
                reason: "small caps have no class in the subset".to_string(),
            },
        ),
        _ => {}
    }
    match value::text(style, "textDecoration") {
        Some("UNDERLINE") => out.push("underline".to_string()),
        Some("STRIKETHROUGH") => out.push("line-through".to_string()),
        _ => {}
    }
    if value::flag(style, "italic", false) {
        out.push("italic".to_string());
    }
    if value::text(style, "textAutoResize") == Some("TRUNCATE") {
        out.push("truncate".to_string());
    }

    // The text colour is the fill family on a text node, under `text-`.
    let fills = value::items(node, "fills");
    let solid = fills
        .iter()
        .enumerate()
        .rfind(|(_, fill)| value::flag(fill, "visible", true));
    if let Some((at, fill)) = solid {
        if value::text(fill, "type") == Some("SOLID") {
            if let Some(class) = paint::solid(node, fill, at, "text", ctx) {
                out.push(class);
            }
        } else {
            ctx.report.push(
                value::id(node),
                &alloc::format!("fills[{at}]"),
                Disposition::Dropped {
                    reason: "text takes a solid colour; gradient ink is outside the subset"
                        .to_string(),
                },
            );
        }
    }
}

/// Which axes a text node's box fixes, from `textAutoResize`: the default
/// fixes both, `HEIGHT` hugs vertically, `WIDTH_AND_HEIGHT` hugs both.
pub(super) fn fixed_axes(node: &Value) -> (bool, bool) {
    match value::text(node, "textAutoResize") {
        Some("WIDTH_AND_HEIGHT") => (false, false),
        Some("HEIGHT" | "TRUNCATE") => (true, false),
        _ => (true, true),
    }
}

/// The node's characters, as the document stores them.
pub(super) fn content(node: &Value) -> String {
    value::text(node, "characters")
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use doc::theme::Theme;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn vertical_alignment_classes_are_in_the_doc_subset() {
        let theme = Theme::default();
        for class in [
            "align-top",
            "align-middle",
            "align-bottom",
            "align-baseline",
        ] {
            let (_, parsed) = doc::class::parse(class, &theme);
            assert!(
                parsed.rejects().is_empty(),
                "{class} should be accepted: {:?}",
                parsed.rejects()
            );
        }
    }
}
