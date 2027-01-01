//! Colour usage across class strings: the model behind D-32's Selection
//! colours (0043).
//!
//! Pure class-string work, in `doc` so the desktop panel and the MCP tool
//! share one definition of "a use" and one rewrite (D-020). A use is one
//! colour-valued class part, variant-prefixed parts included: `hover:bg-accent`
//! is a use of `accent` exactly as `bg-accent` is, because replacing a colour
//! that left the hover state behind would be a replace that lies.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::family::{Match, ValueSpec, lookup};
use crate::theme::{Namespace, Theme, follow_class};

/// One colour a class string references.
///
/// `token` is the Colour-namespace name when the part is token-bound
/// (`bg-accent`), and `None` for an arbitrary value (`bg-[#17C964]`).
/// `value` is what it resolves to through the theme: the hex the swatch
/// shows, kept as written (`#17C964`) rather than parsed, so the panel and
/// the rewrite agree byte-for-byte about identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColourRef {
    pub token: Option<String>,
    pub value: String,
}

/// Every colour use in one class string, one entry per referencing part.
///
/// Callers aggregate across nodes; this stays per-string so the count the
/// panel shows is the count the rewrite will touch, by construction.
#[must_use]
pub fn uses(class: &str, theme: &Theme) -> Vec<ColourRef> {
    let mut out = Vec::new();
    for part in class.split_whitespace() {
        let body = part.rsplit_once(':').map_or(part, |(_, tail)| tail);
        let Some(Match::Stem { stem, value, .. }) = lookup(body) else {
            continue;
        };
        if !colour_family(&stem.value, &value) {
            continue;
        }
        if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            // Arbitrary colour: identity is the literal value.
            out.push(ColourRef {
                token: None,
                value: inner.to_string(),
            });
        } else if let Some(resolved) = theme.get(Namespace::Color, &value) {
            out.push(ColourRef {
                token: Some(value.to_string()),
                value: resolved.to_string(),
            });
        }
        // A keyword (transparent, current) or an unknown token resolves to
        // nothing the swatch could show, and a replace could not keep its
        // meaning, so it is not a use.
    }
    out
}

/// The class string with every use of `from` rebound to the colour token
/// `to`: token-bound uses rename in place (the rename walk's own mapper),
/// arbitrary uses become token-bound (`bg-[#17C964]` to `bg-accent`).
#[must_use]
pub fn rebind(class: &str, from: &ColourRef, to: &str, theme: &Theme) -> String {
    match &from.token {
        Some(token) => follow_class(class, Namespace::Color, token, to),
        None => {
            let parts: Vec<String> = class
                .split_whitespace()
                .map(|part| {
                    rebind_part(part, &from.value, to, theme).unwrap_or_else(|| part.to_string())
                })
                .collect();
            parts.join(" ")
        }
    }
}

/// Whether this stem-and-value pair is a colour use at all. `text-` wears
/// two families on one stem (sizes and colours); an arbitrary value counts
/// only when it is written as a colour, and a token value is settled by the
/// caller resolving it through the Colour namespace.
fn colour_family(spec: &ValueSpec, value: &str) -> bool {
    match spec {
        ValueSpec::Color { .. } => true,
        ValueSpec::TextStem | ValueSpec::BorderStem { .. } => value
            .strip_prefix('[')
            .is_none_or(|inner| inner.starts_with('#') || inner.starts_with("rgb")),
        _ => false,
    }
}

/// One part with its arbitrary colour value rebound, or `None` when it does
/// not carry exactly that value in a colour family.
fn rebind_part(part: &str, value: &str, to: &str, _theme: &Theme) -> Option<String> {
    let (variants, body) = part
        .rsplit_once(':')
        .map_or(("", part), |(head, tail)| (head, tail));
    let Some(Match::Stem { stem, value: v, .. }) = lookup(body) else {
        return None;
    };
    if !colour_family(&stem.value, &v) {
        return None;
    }
    let inner = v.strip_prefix('[').and_then(|x| x.strip_suffix(']'))?;
    if inner != value {
        return None;
    }
    let stem_text = &body[..body.len() - v.len()];
    let mut out = String::new();
    if !variants.is_empty() {
        out.push_str(variants);
        out.push(':');
    }
    out.push_str(stem_text);
    out.push_str(to);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn theme() -> Theme {
        Theme::parse(
            r"
@theme {
  --color-accent: #006FEE;
  --color-accent-bright: #338EF7;
  --color-ink: #11181C;
}
",
        )
    }

    #[test]
    fn uses_count_tokens_arbitraries_and_variants() {
        let theme = theme();
        let found = uses(
            "flex bg-accent hover:bg-accent text-ink border-[#17C964] p-4",
            &theme,
        );
        assert_eq!(found.len(), 4, "{found:?}");
        assert_eq!(
            found
                .iter()
                .filter(|u| u.token.as_deref() == Some("accent"))
                .count(),
            2,
            "the hover state is a use too",
        );
        assert!(
            found
                .iter()
                .any(|u| u.token.is_none() && u.value == "#17C964"),
            "the arbitrary colour is a use with no token",
        );
    }

    #[test]
    fn keywords_and_unknown_tokens_are_not_uses() {
        let theme = theme();
        assert!(uses("bg-transparent border-current bg-nonsense", &theme).is_empty());
    }

    #[test]
    fn rebind_renames_a_token_everywhere_it_appears() {
        let theme = theme();
        let from = ColourRef {
            token: Some("accent".into()),
            value: "#006FEE".into(),
        };
        assert_eq!(
            rebind(
                "bg-accent hover:bg-accent text-ink",
                &from,
                "accent-bright",
                &theme
            ),
            "bg-accent-bright hover:bg-accent-bright text-ink",
        );
    }

    #[test]
    fn rebind_binds_an_arbitrary_colour_to_a_token() {
        let theme = theme();
        let from = ColourRef {
            token: None,
            value: "#17C964".into(),
        };
        assert_eq!(
            rebind(
                "border-[#17C964] hover:bg-[#17C964] bg-[#FF0000]",
                &from,
                "accent",
                &theme
            ),
            "border-accent hover:bg-accent bg-[#FF0000]",
        );
    }
}
