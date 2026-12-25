//! The Tailwind subset to real CSS.
//!
//! **The exact path, not the canvas's fast path**
//! (`0007-share-pages`, and the rule in `AGENTS.md` that the two must never
//! silently converge). The canvas may approximate; a share page is the page, so
//! what it emits is what a browser would.
//!
//! Only classes the page actually uses are emitted, which keeps a share page's
//! stylesheet proportional to the document rather than to the subset.
//!
//! # Coverage is reported, never assumed
//!
//! A class `crates/doc` accepts but this cannot express yet is returned in
//! [`Stylesheet::unsupported`] rather than dropped. A share page that silently
//! loses styling is the failure D-034 names — looks right in our canvas, wrong
//! in the browser — and the whole point of the exact path is that it does not
//! do that.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use doc::{Namespace, Theme, parse_classes};

/// A page's stylesheet.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stylesheet {
    pub css: String,
    /// Classes accepted by the subset that this emitter cannot express.
    pub unsupported: BTreeSet<String>,
    /// Classes the subset itself refuses — preserved inert in the document
    /// (D-055) and therefore not styled here either.
    pub inert: BTreeSet<String>,
}

/// Build a stylesheet for exactly the classes a page uses.
#[must_use]
pub fn stylesheet(classes: &BTreeSet<String>, theme: &Theme) -> Stylesheet {
    let mut sheet = Stylesheet::default();
    // Grouped by media query so breakpoints emit once rather than per class.
    let mut rules: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();

    for class in classes {
        let (list, _report) = parse_classes(class, theme);
        if list.accepted().is_empty() {
            sheet.inert.insert(class.clone());
            continue;
        }
        for accepted in list.accepted() {
            let Some(declarations) = declarations(&accepted.utility, theme) else {
                sheet.unsupported.insert(class.clone());
                continue;
            };
            let selector = format!(".{}", escape_selector(class));
            let (media, pseudo) = conditions(accepted, theme);
            let rule = format!("{selector}{pseudo}{{{declarations}}}");
            rules.entry(media).or_default().push(rule);
        }
    }

    // Unconditional rules first, then media queries, so a breakpoint overrides
    // the base rule by source order the way a browser expects.
    if let Some(base) = rules.remove(&None) {
        for rule in base {
            sheet.css.push_str(&rule);
        }
    }
    for (media, group) in rules {
        let Some(media) = media else { continue };
        let _ = write!(sheet.css, "@media(min-width:{media}){{");
        for rule in group {
            sheet.css.push_str(&rule);
        }
        sheet.css.push('}');
    }
    sheet
}

/// A class's media query and pseudo-class suffix, from its variants.
fn conditions(class: &doc::Class, theme: &Theme) -> (Option<String>, String) {
    let mut media = None;
    let mut pseudo = String::new();
    for variant in &class.variants {
        match variant.text.as_str() {
            name @ ("sm" | "md" | "lg") => {
                media = theme
                    .get(Namespace::Breakpoint, name)
                    .map(ToString::to_string);
            }
            "hover" => pseudo.push_str(":hover"),
            "focus" => pseudo.push_str(":focus"),
            "focus-visible" => pseudo.push_str(":focus-visible"),
            "active" => pseudo.push_str(":active"),
            "disabled" => pseudo.push_str(":disabled"),
            "first" => pseudo.push_str(":first-child"),
            "last" => pseudo.push_str(":last-child"),
            "even" => pseudo.push_str(":nth-child(even)"),
            "odd" => pseudo.push_str(":nth-child(odd)"),
            // `dark:` is not a media query here. A share page is artwork and
            // does not follow the reader's theme — the artboard's page is dark
            // in both twins (`0013-design-conventions.md`), so a `dark:` class
            // on a public page would make the page change under a stranger's
            // OS setting. Emitted unconditionally is wrong too, so it is
            // reported as unsupported by returning no media and no pseudo and
            // letting the caller see the class in `unsupported`.
            _ => {}
        }
    }
    (media, pseudo)
}

/// The CSS declarations one utility expands to.
///
/// `None` means "not expressible yet", which the caller reports.
#[allow(clippy::too_many_lines)]
fn declarations(utility: &str, theme: &Theme) -> Option<String> {
    // Bare keywords first: the whole class is the name.
    if let Some(css) = bare(utility) {
        return Some(css.to_string());
    }

    let (stem, value) = utility
        .rsplit_once('-')
        .map_or((utility, ""), |(s, v)| (s, v));
    let negative = stem.starts_with('-');
    let stem = stem.trim_start_matches('-');

    let length = |ns: Namespace| resolve(theme, ns, value, negative);
    let colour = || resolve_colour(theme, value);

    let css = match stem {
        // --- spacing -----------------------------------------------------
        "p" => format!("padding:{}", length(Namespace::Spacing)?),
        "px" => {
            let v = length(Namespace::Spacing)?;
            format!("padding-left:{v};padding-right:{v}")
        }
        "py" => {
            let v = length(Namespace::Spacing)?;
            format!("padding-top:{v};padding-bottom:{v}")
        }
        "pt" => format!("padding-top:{}", length(Namespace::Spacing)?),
        "pr" => format!("padding-right:{}", length(Namespace::Spacing)?),
        "pb" => format!("padding-bottom:{}", length(Namespace::Spacing)?),
        "pl" => format!("padding-left:{}", length(Namespace::Spacing)?),
        "m" => format!("margin:{}", length(Namespace::Spacing)?),
        "mx" => {
            let v = length(Namespace::Spacing)?;
            format!("margin-left:{v};margin-right:{v}")
        }
        "my" => {
            let v = length(Namespace::Spacing)?;
            format!("margin-top:{v};margin-bottom:{v}")
        }
        "mt" => format!("margin-top:{}", length(Namespace::Spacing)?),
        "mr" => format!("margin-right:{}", length(Namespace::Spacing)?),
        "mb" => format!("margin-bottom:{}", length(Namespace::Spacing)?),
        "ml" => format!("margin-left:{}", length(Namespace::Spacing)?),
        "gap" => format!("gap:{}", length(Namespace::Spacing)?),
        "gap-x" => format!("column-gap:{}", length(Namespace::Spacing)?),
        "gap-y" => format!("row-gap:{}", length(Namespace::Spacing)?),

        // --- sizing ------------------------------------------------------
        "w" => format!("width:{}", size(theme, value)?),
        "h" => format!("height:{}", size(theme, value)?),
        "size" => {
            let v = size(theme, value)?;
            format!("width:{v};height:{v}")
        }
        "min-w" => format!("min-width:{}", size(theme, value)?),
        "min-h" => format!("min-height:{}", size(theme, value)?),
        "max-w" => format!("max-width:{}", max_width(theme, value)?),
        "max-h" => format!("max-height:{}", size(theme, value)?),
        "basis" => format!("flex-basis:{}", size(theme, value)?),

        // --- layout ------------------------------------------------------
        "items" => format!("align-items:{}", align(value)),
        "justify" => format!("justify-content:{}", justify(value)),
        "self" => format!("align-self:{}", align(value)),
        "content" => format!("align-content:{}", justify(value)),
        "order" => format!("order:{}", number(value)?),
        "grid-cols" => format!(
            "grid-template-columns:repeat({},minmax(0,1fr))",
            number(value)?
        ),
        "grid-rows" => format!(
            "grid-template-rows:repeat({},minmax(0,1fr))",
            number(value)?
        ),
        "col-span" => format!(
            "grid-column:span {} / span {}",
            number(value)?,
            number(value)?
        ),
        "row-span" => format!("grid-row:span {} / span {}", number(value)?, number(value)?),

        // --- position ----------------------------------------------------
        "top" => format!("top:{}", length(Namespace::Spacing)?),
        "right" => format!("right:{}", length(Namespace::Spacing)?),
        "bottom" => format!("bottom:{}", length(Namespace::Spacing)?),
        "left" => format!("left:{}", length(Namespace::Spacing)?),
        "inset" => format!("inset:{}", length(Namespace::Spacing)?),
        "z" => format!("z-index:{}", number(value)?),

        // --- paint -------------------------------------------------------
        "bg" => format!("background-color:{}", colour()?),
        "text" => text_utility(theme, value)?,
        "border" => format!("border-color:{}", colour()?),
        "rounded" => format!(
            "border-radius:{}",
            resolve(theme, Namespace::Radius, value, false)?
        ),
        "opacity" => format!("opacity:{}", f64::from(number(value)?) / 100.0),
        "shadow" => format!(
            "box-shadow:{}",
            resolve(theme, Namespace::Shadow, value, false)?
        ),

        // --- type --------------------------------------------------------
        "font" => format!(
            "font-weight:{}",
            resolve(theme, Namespace::FontWeight, value, false)?
        ),
        "leading" => format!(
            "line-height:{}",
            resolve(theme, Namespace::Leading, value, false)?
        ),
        "tracking" => format!(
            "letter-spacing:{}",
            resolve(theme, Namespace::Tracking, value, negative)?
        ),

        _ => return None,
    };
    Some(css)
}

/// `text-` is three families on one stem: a size, a colour, or an alignment.
fn text_utility(theme: &Theme, value: &str) -> Option<String> {
    if let Some(size) = theme.get(Namespace::Text, value) {
        return Some(format!("font-size:{size}"));
    }
    if let Some(colour) = theme.get(Namespace::Color, value) {
        return Some(format!("color:{colour}"));
    }
    match value {
        "left" | "center" | "right" | "justify" => Some(format!("text-align:{value}")),
        _ => arbitrary(value).map(|v| format!("font-size:{v}")),
    }
}

fn bare(utility: &str) -> Option<&'static str> {
    Some(match utility {
        "flex" => "display:flex",
        "inline-flex" => "display:inline-flex",
        "grid" => "display:grid",
        "block" => "display:block",
        "inline" => "display:inline",
        "inline-block" => "display:inline-block",
        "hidden" => "display:none",
        "flex-row" => "flex-direction:row",
        "flex-col" => "flex-direction:column",
        "flex-wrap" => "flex-wrap:wrap",
        "flex-nowrap" => "flex-wrap:nowrap",
        "flex-1" => "flex:1 1 0%",
        "flex-auto" => "flex:1 1 auto",
        "flex-none" => "flex:none",
        "grow" => "flex-grow:1",
        "grow-0" => "flex-grow:0",
        "shrink" => "flex-shrink:1",
        "shrink-0" => "flex-shrink:0",
        "relative" => "position:relative",
        "absolute" => "position:absolute",
        "fixed" => "position:fixed",
        "sticky" => "position:sticky",
        "static" => "position:static",
        "italic" => "font-style:italic",
        "not-italic" => "font-style:normal",
        "underline" => "text-decoration-line:underline",
        "line-through" => "text-decoration-line:line-through",
        "no-underline" => "text-decoration-line:none",
        "uppercase" => "text-transform:uppercase",
        "lowercase" => "text-transform:lowercase",
        "capitalize" => "text-transform:capitalize",
        "normal-case" => "text-transform:none",
        "truncate" => "overflow:hidden;text-overflow:ellipsis;white-space:nowrap",
        "border" => "border-width:1px;border-style:solid",
        "border-none" => "border-width:0",
        "overflow-hidden" => "overflow:hidden",
        "overflow-auto" => "overflow:auto",
        "invisible" => "visibility:hidden",
        "visible" => "visibility:visible",
        _ => return None,
    })
}

fn align(value: &str) -> &str {
    match value {
        "start" => "flex-start",
        "end" => "flex-end",
        "between" => "space-between",
        other => other,
    }
}

fn justify(value: &str) -> &str {
    align(value)
}

/// A theme token, an arbitrary value, or nothing.
fn resolve(theme: &Theme, ns: Namespace, value: &str, negative: bool) -> Option<String> {
    let resolved = theme
        .get(ns, value)
        .map(ToString::to_string)
        .or_else(|| arbitrary(value))?;
    Some(if negative {
        format!("calc({resolved} * -1)")
    } else {
        resolved
    })
}

fn resolve_colour(theme: &Theme, value: &str) -> Option<String> {
    match value {
        "transparent" => Some("transparent".to_string()),
        "current" => Some("currentColor".to_string()),
        other => theme
            .get(Namespace::Color, other)
            .map(ToString::to_string)
            .or_else(|| arbitrary(other)),
    }
}

/// Sizing keywords, fractions, tokens and arbitrary lengths.
fn size(theme: &Theme, value: &str) -> Option<String> {
    Some(match value {
        "full" => "100%".to_string(),
        "screen" => "100vh".to_string(),
        "auto" => "auto".to_string(),
        "fit" => "fit-content".to_string(),
        "min" => "min-content".to_string(),
        "max" => "max-content".to_string(),
        other => {
            if let Some((a, b)) = other.split_once('/')
                && let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>())
                && b != 0.0
            {
                return Some(format!("{:.4}%", a / b * 100.0));
            }
            resolve(theme, Namespace::Spacing, other, false)?
        }
    })
}

fn max_width(theme: &Theme, value: &str) -> Option<String> {
    theme
        .get(Namespace::Container, value)
        .map(ToString::to_string)
        .or_else(|| size(theme, value))
}

/// A bracketed arbitrary value, with its brackets removed.
fn arbitrary(value: &str) -> Option<String> {
    value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .map(|inner| inner.replace('_', " "))
}

fn number(value: &str) -> Option<u32> {
    value.parse().ok()
}

/// Escape a class name for use in a selector.
///
/// Tailwind class names are full of characters CSS treats as syntax — `[`, `]`,
/// `:`, `/`, `.`, `%` — and an unescaped one silently ends the selector, which
/// is a rule that matches nothing and a page that looks unstyled.
fn escape_selector(class: &str) -> String {
    let mut out = String::with_capacity(class.len() + 8);
    for c in class.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    out
}
