//! The `@theme` block — our variable system (D-032).
//!
//! Tailwind v4's `@theme` is declarative CSS, which is the whole reason it was
//! chosen: resolving a token from a v3 config would mean executing JavaScript,
//! and D-003 says never write a JavaScript engine.
//!
//! The subset is a set of *families and value forms*, not a frozen value list, so
//! this is where a team's own theme changes what parses without changing the
//! subset (`0004-tailwind-subset.md`).

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A `@theme` namespace. Each one feeds a known set of utility families.
///
/// This list is closed on purpose: an unrecognised namespace in `theme.css` is
/// reported rather than ignored, because a token nobody can resolve is a class
/// that renders wrong with no message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Namespace {
    Color,
    Spacing,
    Text,
    Font,
    FontWeight,
    Tracking,
    Leading,
    Radius,
    Shadow,
    InsetShadow,
    DropShadow,
    Blur,
    Breakpoint,
    Container,
    Aspect,
    Ease,
}

impl Namespace {
    /// The `--prefix-` this namespace owns, without the trailing dash.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Spacing => "spacing",
            Self::Text => "text",
            Self::Font => "font",
            Self::FontWeight => "font-weight",
            Self::Tracking => "tracking",
            Self::Leading => "leading",
            Self::Radius => "radius",
            Self::Shadow => "shadow",
            Self::InsetShadow => "inset-shadow",
            Self::DropShadow => "drop-shadow",
            Self::Blur => "blur",
            Self::Breakpoint => "breakpoint",
            Self::Container => "container",
            Self::Aspect => "aspect",
            Self::Ease => "ease",
        }
    }

    /// Longest prefix first, so `--font-weight-medium` is not read as `--font-*`
    /// with the name `weight-medium`.
    const ALL: [Self; 16] = [
        Self::FontWeight,
        Self::InsetShadow,
        Self::DropShadow,
        Self::Breakpoint,
        Self::Container,
        Self::Spacing,
        Self::Tracking,
        Self::Leading,
        Self::Radius,
        Self::Shadow,
        Self::Aspect,
        Self::Color,
        Self::Blur,
        Self::Ease,
        Self::Font,
        Self::Text,
    ];
}

/// A parsed `theme.css`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theme {
    entries: BTreeMap<(Namespace, String), String>,
    /// `--foo-bar` lines whose namespace we do not know. Reported, never ignored.
    unknown: Vec<String>,
}

impl Theme {
    /// Read the `@theme { … }` block out of a stylesheet.
    ///
    /// Deliberately not a CSS parser: it reads custom-property declarations inside
    /// one at-rule block and nothing else. Anything more would be the engine D-003
    /// refuses.
    #[must_use]
    pub fn parse(css: &str) -> Self {
        let mut theme = Self::default();
        let Some(open) = css.find("@theme") else {
            return theme;
        };
        let Some(brace) = css[open..].find('{') else {
            return theme;
        };
        let body_start = open + brace + 1;
        let body = match css[body_start..].find('}') {
            Some(end) => &css[body_start..body_start + end],
            None => &css[body_start..],
        };

        for line in body.split(';') {
            let line = strip_comments(line).trim().to_string();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let Some(name) = key.strip_prefix("--") else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            match Namespace::ALL.iter().find_map(|ns| {
                name.strip_prefix(ns.prefix())
                    .and_then(|rest| rest.strip_prefix('-').map(|token| (*ns, token)))
            }) {
                Some((ns, token)) => {
                    theme
                        .entries
                        .insert((ns, token.to_string()), value.to_string());
                }
                None => theme.unknown.push(name.to_string()),
            }
        }
        theme
    }

    /// Resolve a token, e.g. `(Color, "accent")` for `bg-accent`.
    #[must_use]
    pub fn get(&self, ns: Namespace, token: &str) -> Option<&str> {
        self.entries
            .get(&(ns, token.to_string()))
            .map(String::as_str)
    }

    /// Every token in a namespace, for "did you mean" and for the inspector's
    /// token picker.
    #[must_use]
    pub fn names(&self, ns: Namespace) -> Vec<&str> {
        self.entries
            .keys()
            .filter(|(n, _)| *n == ns)
            .map(|(_, token)| token.as_str())
            .collect()
    }

    /// Namespaces present in `theme.css` that we do not recognise.
    ///
    /// Our own `crates/ui/tokens.css` currently trips this with `--opacity-*`,
    /// which `0004-tailwind-subset.md` flags as unverified: if `--opacity-*` is
    /// not a v4 namespace, those lines generate no utility in real Tailwind and
    /// the export is not strictly valid `@theme`.
    #[must_use]
    pub fn unknown(&self) -> &[String] {
        &self.unknown
    }

    /// Tokens whose name is closest to `name`, for an error message. Cheap edit
    /// distance: shared prefix length, which is what a typo usually preserves.
    #[must_use]
    pub fn near(&self, ns: Namespace, name: &str) -> Vec<String> {
        let mut scored: Vec<(usize, &str)> = self
            .names(ns)
            .into_iter()
            .map(|token| (shared_prefix(token, name), token))
            .filter(|(score, _)| *score > 0)
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        scored
            .into_iter()
            .take(3)
            .map(|(_, token)| token.to_string())
            .collect()
    }
}

fn shared_prefix(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}

/// Strip `/* … */` from one declaration. The export's header comment sits outside
/// the block, but a per-line comment is legal CSS and would otherwise be read as
/// part of a value.
fn strip_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start..].find("*/") {
            Some(end) => rest = &rest[start + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Runs on every target the crate claims. A bare `#[test]` on wasm32 registers
    // with nothing and reports zero tests, which exits 0 and proves nothing.
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const CSS: &str = r#"
/* header comment, outside the block */
@theme {
  --color-accent: #006FEE;
  --color-text-dim: #A1A1AA;
  --spacing-4: 8px;
  --font-weight-medium: 500;
  --text-ui: 11px;
  --opacity-disabled: 40%;
}
"#;

    #[test]
    fn reads_each_namespace() {
        let theme = Theme::parse(CSS);
        assert_eq!(theme.get(Namespace::Color, "accent"), Some("#006FEE"));
        assert_eq!(theme.get(Namespace::Spacing, "4"), Some("8px"));
        assert_eq!(theme.get(Namespace::Text, "ui"), Some("11px"));
    }

    /// `--font-weight-medium` must not be read as `--font-*` named
    /// `weight-medium`, which is why the namespace table is longest-prefix-first.
    #[test]
    fn longest_prefix_wins() {
        let theme = Theme::parse(CSS);
        assert_eq!(theme.get(Namespace::FontWeight, "medium"), Some("500"));
        assert_eq!(theme.get(Namespace::Font, "weight-medium"), None);
    }

    /// The finding that `0004-tailwind-subset.md` flags: our own export carries a
    /// namespace we cannot place. It must surface, not vanish.
    #[test]
    fn unknown_namespace_is_reported_not_ignored() {
        let theme = Theme::parse(CSS);
        assert_eq!(theme.unknown(), ["opacity-disabled"]);
    }

    #[test]
    fn near_suggests_by_shared_prefix() {
        let theme = Theme::parse(CSS);
        assert_eq!(theme.near(Namespace::Color, "text-dimm"), ["text-dim"]);
    }

    #[test]
    fn no_theme_block_is_empty_not_a_panic() {
        let theme = Theme::parse("body { color: red }");
        assert!(theme.names(Namespace::Color).is_empty());
    }

    /// Malformed input errors or yields nothing; it never panics
    /// (`AGENTS.md`, the `crates/doc` row).
    #[test]
    fn truncated_block_does_not_panic() {
        let theme = Theme::parse("@theme { --color-accent: #006FEE");
        assert_eq!(theme.get(Namespace::Color, "accent"), Some("#006FEE"));
    }
}
