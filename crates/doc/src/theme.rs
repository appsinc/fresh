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
            theme.declare(key.trim(), value.trim());
        }
        theme
    }

    /// The tag of the node that holds the theme (`0036-variables-and-modes.md`).
    ///
    /// A reserved tag rather than a reserved id, following the convention
    /// `0004-jsx-subset.md` already set with `#text` and `#frag`: not an element
    /// name, so it cannot collide with one.
    pub const NODE_TAG: &str = "#theme";

    /// Build a theme from a node's properties.
    ///
    /// **The theme is a node in the document**, so that editing a variable is a
    /// `Command` like every other edit — undo, sync and MCP stay one path. A
    /// variable reaching a side file would be the second write path the editing
    /// loop exists to prevent, and it would be the one carrying the values every
    /// other edit depends on.
    ///
    /// Keys are the custom property verbatim (`--color-accent`), so the node and
    /// the serialised `theme.css` carry the same strings and neither has to be
    /// translated into the other.
    pub fn from_node<'a>(props: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        let mut theme = Self::default();
        for (key, value) in props {
            theme.declare(key, value);
        }
        theme
    }

    /// Take one `--name: value` declaration, from CSS or from a node.
    ///
    /// Shared so a theme read from a file and one read from a node cannot drift
    /// on what counts as a known namespace.
    fn declare(&mut self, key: &str, value: &str) {
        let Some(name) = key.strip_prefix("--") else {
            return;
        };
        if value.is_empty() {
            return;
        }
        match Namespace::ALL.iter().find_map(|ns| {
            name.strip_prefix(ns.prefix())
                .and_then(|rest| rest.strip_prefix('-').map(|token| (*ns, token)))
        }) {
            Some((ns, token)) => {
                self.entries
                    .insert((ns, token.to_string()), value.to_string());
            }
            None => self.unknown.push(name.to_string()),
        }
    }

    /// Set a variable's value.
    ///
    /// The in-memory half of an edit. The document half is a `Command::Set` on
    /// the theme node — this is what the canvas reads after one.
    pub fn set(&mut self, ns: Namespace, token: &str, value: &str) {
        self.entries
            .insert((ns, token.to_string()), value.to_string());
    }

    /// The custom-property name a token serialises to.
    #[must_use]
    pub fn property(ns: Namespace, token: &str) -> String {
        alloc::format!("--{}-{}", ns.prefix(), token)
    }

    /// Every token, in namespace then name order.
    ///
    /// Ordered because it is what the tokens panel lists and what `to_css`
    /// writes, and an unordered theme would produce a different file on every
    /// save — a diff of noise in a format whose whole promise is a readable one.
    #[must_use]
    pub fn tokens(&self) -> Vec<(Namespace, &str, &str)> {
        self.entries
            .iter()
            .map(|((ns, token), value)| (*ns, token.as_str(), value.as_str()))
            .collect()
    }

    /// The `@theme { … }` block this theme serialises to.
    ///
    /// The node is the runtime model and the file is what gets written at commit
    /// time — the same split the tree already has with JSX
    /// (`0008-collaboration.md`: CRDT the tree, not the text).
    #[must_use]
    pub fn to_css(&self) -> String {
        let mut out = String::from("@theme {\n");
        for (ns, token, value) in self.tokens() {
            out.push_str("  ");
            out.push_str(&Self::property(ns, token));
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
        out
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

/// Whether a class body (variants already stripped) references `(ns, token)`.
///
/// Resolved through the stem table, never by suffix: `bg-page` ends with
/// `-age`, and a suffix match would hand one token's users to another.
#[must_use]
pub fn refers(body: &str, ns: Namespace, token: &str) -> bool {
    use crate::family::{Match, ValueSpec, lookup};
    match lookup(body) {
        Some(Match::Stem { stem, value, .. }) if value == token => match stem.value {
            ValueSpec::Length { ns: owner, .. }
            | ValueSpec::Color { ns: owner, .. }
            // A stop position (`from-10%`) never equals a token name, so the
            // colour half of the stop stem is the only half that can match.
            | ValueSpec::GradientStop { ns: owner, .. } => owner == ns,
            ValueSpec::MaxWidthStem { .. } => {
                matches!(ns, Namespace::Container | Namespace::Spacing)
            }
            // The width half of border- never names a theme token, so the
            // only namespace a rename can touch here is Colour.
            ValueSpec::BorderStem { .. } => ns == Namespace::Color,
            // `text-` and `font-` are each several families wearing one stem;
            // the theme decides which, so a rename in any of them counts.
            ValueSpec::TextStem => matches!(ns, Namespace::Text | Namespace::Color),
            ValueSpec::FontStem => matches!(ns, Namespace::Font | Namespace::FontWeight),
            _ => false,
        },
        _ => false,
    }
}

/// One class part (`hover:bg-page`) with its token renamed, or `None` when it
/// does not reference the token.
fn follow_part(part: &str, ns: Namespace, from: &str, to: &str) -> Option<String> {
    let (variants, body) = part
        .rsplit_once(':')
        .map_or(("", part), |(head, tail)| (head, tail));
    if !refers(body, ns, from) {
        return None;
    }
    let mut out = String::new();
    if !variants.is_empty() {
        out.push_str(variants);
        out.push(':');
    }
    out.push_str(&body[..body.len() - from.len()]);
    out.push_str(to);
    Some(out)
}

/// A class string with every reference to the token renamed.
#[must_use]
pub fn follow_class(class: &str, ns: Namespace, from: &str, to: &str) -> String {
    let parts: Vec<String> = class
        .split_whitespace()
        .map(|part| follow_part(part, ns, from, to).unwrap_or_else(|| part.to_string()))
        .collect();
    parts.join(" ")
}

/// Free text (a component's JSX source) with every class-shaped word that
/// references the token renamed, everything else byte-identical.
///
/// A word is a maximal run of class characters, which is how a utility sits
/// inside a quoted `className` or a `cva()` table. A word that does not
/// resolve through the stem table to this token passes through untouched, so
/// tags, identifiers and prose stay what they were.
#[must_use]
pub fn follow_words(text: &str, ns: Namespace, from: &str, to: &str) -> String {
    let classy = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                '-' | ':' | '_' | '.' | '/' | '[' | ']' | '%' | '#' | '(' | ')'
            )
    };
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for c in text.chars() {
        if classy(c) {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            match follow_part(&word, ns, from, to) {
                Some(moved) => out.push_str(&moved),
                None => out.push_str(&word),
            }
            word.clear();
        }
        out.push(c);
    }
    if !word.is_empty() {
        match follow_part(&word, ns, from, to) {
            Some(moved) => out.push_str(&moved),
            None => out.push_str(&word),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Runs on every target the crate claims. A bare `#[test]` on wasm32 registers
    // with nothing and reports zero tests, which exits 0 and proves nothing.
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// A reference resolves through the stem table, never by suffix.
    #[test]
    fn refers_is_not_a_suffix_match() {
        assert!(refers("bg-page", Namespace::Color, "page"));
        assert!(!refers("bg-page", Namespace::Color, "age"));
        assert!(refers("p-4", Namespace::Spacing, "4"));
        assert!(!refers("p-4", Namespace::Color, "4"));
        assert!(refers("text-xl", Namespace::Text, "xl"));
        assert!(!refers("rounded", Namespace::Color, "rounded"));
    }

    /// A class follows a rename with its variants intact; prose does not.
    #[test]
    fn a_rename_follows_classes_and_only_classes() {
        assert_eq!(
            follow_class(
                "bg-page hover:bg-page text-ink",
                Namespace::Color,
                "page",
                "canvas"
            ),
            "bg-canvas hover:bg-canvas text-ink",
        );
        assert_eq!(
            follow_words(
                "<div className=\"bg-page\">the page</div>",
                Namespace::Color,
                "page",
                "canvas",
            ),
            "<div className=\"bg-canvas\">the page</div>",
            "the word page in prose is not a class and stays",
        );
    }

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
