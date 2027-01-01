//! Which class wins when two set the same thing.
//!
//! `0004-document-format.md`: *"Class conflict resolution uses `tailwind-merge`
//! semantics: an instance setting `p-6` over a base `p-4` resolves the way every
//! Tailwind developer already expects."*
//!
//! This is that rule as data. Three things decide it, and all three matter:
//!
//! 1. **The group.** Two classes conflict when they write the same property.
//!    For a stem that is the stem itself — `p-4` and `p-6` are both `p`.
//!    [`family::Section`] is far too coarse to use: it puts `absolute` and
//!    `top-4` in the same bucket, and those do not conflict at all.
//! 2. **Shorthands.** `p` also writes what `px` and `pt` write, so `p-6` after
//!    `px-2` replaces it. The relation is one-way: `px-2` after `p-6` narrows
//!    the sides it names and leaves the rest of `p-6` standing, which is why
//!    [`Group::overrides`] is directional.
//! 3. **The variants.** `hover:p-4` and `p-4` do not conflict. Different states
//!    are different declarations, and merging across them would silently drop a
//!    hover style — the exact bug tailwind-merge exists to avoid.
//!
//! Inert classes never take part. A class outside the subset is preserved as
//! written (D-055) and we do not know what it sets, so claiming it conflicts
//! with something would be a guess that deletes an author's class.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::class::Class;
use crate::family::{self, Match};
use crate::theme::{Namespace, Theme};

/// Bare utilities that write the same property, so the last one wins.
///
/// A stem's group is its own name, which needs no table. Bare keywords do: no
/// part of `flex-row` says it is a flex-direction, and nothing in `absolute`
/// says it is a position.
const BARE_GROUPS: &[(&str, &[&str])] = &[
    (
        "position",
        &["static", "relative", "absolute", "fixed", "sticky"],
    ),
    // One background-image per node: the bare radial and conic forms share
    // the group the gradient stems resolve to in `group_of_with`.
    ("bg:image", &["bg-radial", "bg-conic"]),
    (
        "display",
        &[
            "flex",
            "inline-flex",
            "block",
            "inline-block",
            "inline",
            "grid",
            "inline-grid",
            "hidden",
            "contents",
        ],
    ),
    (
        "flex-direction",
        &[
            "flex-row",
            "flex-row-reverse",
            "flex-col",
            "flex-col-reverse",
        ],
    ),
    (
        "flex-wrap",
        &["flex-wrap", "flex-wrap-reverse", "flex-nowrap"],
    ),
    // One border-style per node: the four keywords all write the same
    // property, so a later one replaces an earlier one instead of the two
    // surviving side by side in canonical order (0043's dash control
    // depends on the last write winning).
    (
        "border:style",
        &[
            "border-solid",
            "border-dashed",
            "border-dotted",
            "border-none",
        ],
    ),
    (
        "justify-content",
        &[
            "justify-start",
            "justify-end",
            "justify-center",
            "justify-between",
            "justify-around",
            "justify-evenly",
        ],
    ),
    (
        "align-items",
        &[
            "items-start",
            "items-end",
            "items-center",
            "items-baseline",
            "items-stretch",
        ],
    ),
    (
        "align-self",
        &[
            "self-auto",
            "self-start",
            "self-end",
            "self-center",
            "self-stretch",
            "self-baseline",
        ],
    ),
    (
        "text-align",
        &["text-left", "text-center", "text-right", "text-justify"],
    ),
    ("font-style", &["italic", "not-italic"]),
    (
        "text-decoration",
        &["underline", "overline", "line-through", "no-underline"],
    ),
    (
        "text-transform",
        &["uppercase", "lowercase", "capitalize", "normal-case"],
    ),
    // font-variant-numeric: spacing and figure style are two independent
    // axes, so tabular/proportional replace each other while lining and
    // oldstyle do the same beside them, exactly as the CSS keywords compose.
    ("figure-spacing", &["tabular-nums", "proportional-nums"]),
    ("figure-style", &["lining-nums", "oldstyle-nums"]),
    (
        "white-space",
        &[
            "whitespace-normal",
            "whitespace-nowrap",
            "whitespace-pre",
            "whitespace-pre-line",
            "whitespace-pre-wrap",
        ],
    ),
    (
        "overflow",
        &[
            "overflow-auto",
            "overflow-hidden",
            "overflow-visible",
            "overflow-scroll",
            "overflow-clip",
        ],
    ),
    (
        "overflow-x",
        &[
            "overflow-x-auto",
            "overflow-x-hidden",
            "overflow-x-visible",
            "overflow-x-scroll",
            "overflow-x-clip",
        ],
    ),
    (
        "overflow-y",
        &[
            "overflow-y-auto",
            "overflow-y-hidden",
            "overflow-y-visible",
            "overflow-y-scroll",
            "overflow-y-clip",
        ],
    ),
    ("visibility", &["visible", "invisible", "collapse"]),
    ("list-style", &["list-none", "list-disc", "list-decimal"]),
    ("list-position", &["list-inside", "list-outside"]),
    (
        "object-fit",
        &[
            "object-contain",
            "object-cover",
            "object-fill",
            "object-none",
            "object-scale-down",
        ],
    ),
    // The image fill's tile switch (0045): one of the two per node, so the
    // Tile control's write replaces the standing keyword instead of
    // accumulating a contradiction.
    ("bg-repeat", &["bg-repeat", "bg-no-repeat"]),
];

/// How many shorthands override this stem — its depth in the cascade.
///
/// `p` is overridden by nothing (0), `px` by `p` (1), `pt` by `p` and `py` (2).
/// Canonical serialisation orders ascending by this, so a shorthand is always
/// written *before* the sides that override it and the narrower utility wins —
/// which is what Tailwind's own stylesheet does, and why `class="pt-6 p-4"`
/// and `class="p-4 pt-6"` render identically in a browser.
///
/// **Not the `STEMS` index.** That array is ordered longest-first so matching
/// can prefer `pt` over `p` on `pt-6`, and matching order is the *opposite* of
/// cascade order for this family. One array cannot serve both.
#[must_use]
pub fn override_depth(name: &str) -> usize {
    SHORTHANDS
        .iter()
        .filter(|(_, overridden)| overridden.contains(&name))
        .count()
}

/// Shorthand stems, and the stems each one also writes.
///
/// Directional on purpose: `p` overrides `px`, and `px` does **not** override
/// `p`. Writing `p-4 px-2` means "4 all round, except 2 on the sides", and a
/// merge that dropped `p-4` there would change the design.
const SHORTHANDS: &[(&str, &[&str])] = &[
    ("p", &["px", "py", "pt", "pr", "pb", "pl", "ps", "pe"]),
    ("px", &["pl", "pr", "ps", "pe"]),
    ("py", &["pt", "pb"]),
    ("m", &["mx", "my", "mt", "mr", "mb", "ml", "ms", "me"]),
    ("mx", &["ml", "mr", "ms", "me"]),
    ("my", &["mt", "mb"]),
    (
        "inset",
        &[
            "inset-x", "inset-y", "top", "right", "bottom", "left", "start", "end",
        ],
    ),
    ("inset-x", &["left", "right", "start", "end"]),
    ("inset-y", &["top", "bottom"]),
    ("gap", &["gap-x", "gap-y"]),
    (
        "rounded",
        &[
            "rounded-t",
            "rounded-r",
            "rounded-b",
            "rounded-l",
            "rounded-tl",
            "rounded-tr",
            "rounded-br",
            "rounded-bl",
            "rounded-s",
            "rounded-e",
        ],
    ),
    ("rounded-t", &["rounded-tl", "rounded-tr"]),
    ("rounded-r", &["rounded-tr", "rounded-br"]),
    ("rounded-b", &["rounded-bl", "rounded-br"]),
    ("rounded-l", &["rounded-tl", "rounded-bl"]),
    (
        "border",
        &[
            "border-x", "border-y", "border-t", "border-r", "border-b", "border-l",
        ],
    ),
    ("border-x", &["border-l", "border-r"]),
    ("border-y", &["border-t", "border-b"]),
    ("size", &["w", "h"]),
    (
        "scroll-m",
        &[
            "scroll-mx",
            "scroll-my",
            "scroll-mt",
            "scroll-mr",
            "scroll-mb",
            "scroll-ml",
        ],
    ),
    (
        "scroll-p",
        &[
            "scroll-px",
            "scroll-py",
            "scroll-pt",
            "scroll-pr",
            "scroll-pb",
            "scroll-pl",
        ],
    ),
];

/// What a class writes, for the purpose of deciding conflicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The group name — a stem name, or a bare utility's property.
    pub name: String,
    /// The variants the class is under, canonically ordered. A class only
    /// conflicts with another carrying exactly these.
    pub variants: Vec<String>,
}

impl Group {
    /// Whether a class in this group replaces one in `other` when it comes
    /// after it.
    ///
    /// Directional: a shorthand replaces the longhands it covers, never the
    /// reverse.
    #[must_use]
    pub fn overrides(&self, other: &Self) -> bool {
        if self.variants != other.variants {
            return false;
        }
        if self.name == other.name {
            return true;
        }
        SHORTHANDS
            .iter()
            .any(|(short, covered)| *short == self.name && covered.contains(&other.name.as_str()))
    }
}

/// The group a class writes, or `None` when we cannot tell.
///
/// `None` means "never merge this": an arbitrary-value class or anything whose
/// stem we do not recognise keeps its place rather than being dropped on a
/// guess.
#[must_use]
pub fn group_of(class: &Class) -> Option<Group> {
    group_of_with(class, None)
}

/// [`group_of`], with the theme that splits the overloaded stems.
///
/// Whether an arbitrary value is a length: `[48px]`, `[1.5rem]`, `[2em]`.
/// What separates an arbitrary size from an arbitrary colour on the stems
/// that carry both.
fn arbitrary_length(value: &str) -> bool {
    let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
        return false;
    };
    ["px", "rem", "em"].iter().any(|unit| {
        inner
            .strip_suffix(unit)
            .is_some_and(|n| n.parse::<f32>().is_ok())
    })
}

/// **`text-` and `font-` are several properties wearing one stem**, and which
/// property a class writes depends on what its value resolves to: `text-xl`
/// is a size, `text-ink` a colour, `text-center` an alignment, and only the
/// theme can say which is which. Without it the group is the stem, and the
/// Typography panel's first write deleted the node's size and colour.
#[must_use]
pub fn group_of_with(class: &Class, theme: Option<&Theme>) -> Option<Group> {
    let variants = {
        let mut v: Vec<String> = class.variants.iter().map(|x| x.text.clone()).collect();
        v.sort();
        v
    };
    let name = match family::lookup(&class.utility)? {
        Match::Stem { stem, value, .. } => match (stem.name, theme) {
            ("text", Some(theme)) => {
                if matches!(value.as_str(), "left" | "center" | "right" | "justify") {
                    "text:align".to_string()
                } else if theme.get(Namespace::Text, &value).is_some() || arbitrary_length(&value) {
                    // A token the theme sizes, or an arbitrary length:
                    // `text-[48px]` is a size (the Scale tool writes it),
                    // and grouping it with colour deleted the ink beside
                    // it while leaving the old size standing.
                    "text:size".to_string()
                } else {
                    "text:color".to_string()
                }
            }
            ("font", Some(theme)) => {
                if theme.get(Namespace::Font, &value).is_some() {
                    "font:family".to_string()
                } else {
                    "font:weight".to_string()
                }
            }
            // `border-` splits the same way (0043): a width write must not
            // delete the colour beside it, or the W field would strip the
            // swatch on every nudge.
            ("border", theme) => {
                let colourish = value.starts_with("[#")
                    || value.starts_with("[rgb")
                    || matches!(value.as_str(), "transparent" | "current")
                    || theme.is_some_and(|t| t.get(Namespace::Color, &value).is_some());
                if colourish {
                    "border:color".to_string()
                } else {
                    "border:width".to_string()
                }
            }
            // `from-accent` and `from-10%` are two properties wearing one
            // stem (a stop's colour and its position), split by syntax alone:
            // a position is the only value that ends in `%`. Without the
            // split, writing a position deleted the colour beside it.
            ("from" | "via" | "to", _) => {
                let inner = value
                    .strip_prefix('[')
                    .and_then(|v| v.strip_suffix(']'))
                    .unwrap_or(&value);
                if inner
                    .strip_suffix('%')
                    .is_some_and(|n| n.parse::<f32>().is_ok())
                {
                    format!("{}:position", stem.name)
                } else {
                    format!("{}:color", stem.name)
                }
            }
            // One background-image per node, whatever its shape: a radial
            // replaces a linear the way Tailwind's own `bg-image` merge
            // group does. The bare `bg-radial`/`bg-conic` join through
            // `BARE_GROUPS` below.
            ("bg-linear-to" | "bg-linear" | "bg-conic", _) => "bg:image".to_string(),
            _ => stem.name.to_string(),
        },
        Match::Bare { name, .. } => BARE_GROUPS
            .iter()
            .find(|(_, members)| members.contains(&name))
            .map(|(group, _)| (*group).to_string())
            // A bare utility in no group conflicts only with itself — which is
            // harmless, and better than inventing a grouping for it.
            .unwrap_or_else(|| name.to_string()),
    };
    Some(Group { name, variants })
}

/// Merge `over` on top of `base`, tailwind-merge style.
///
/// Returns the surviving classes in order: whatever of `base` was not replaced,
/// keeping its position, then everything in `over`. Position is preserved
/// because `ClassList` canonicalises on serialise anyway, and a stable order
/// here makes the result diffable.
///
/// Inert classes are carried through untouched on both sides. We do not know
/// what an inert class sets, so it can neither override nor be overridden
/// (D-055).
#[must_use]
pub fn merge(base: &[Class], over: &[Class]) -> Vec<Class> {
    merge_inner(base, over, None)
}

/// [`merge`], splitting the overloaded stems against `theme`.
#[must_use]
pub fn merge_with(base: &[Class], over: &[Class], theme: &Theme) -> Vec<Class> {
    merge_inner(base, over, Some(theme))
}

fn merge_inner(base: &[Class], over: &[Class], theme: Option<&Theme>) -> Vec<Class> {
    let over_groups: Vec<Option<Group>> = over
        .iter()
        .map(|class| group_of_with(class, theme))
        .collect();

    let mut out: Vec<Class> = Vec::with_capacity(base.len() + over.len());
    for class in base {
        let replaced = group_of_with(class, theme).is_some_and(|mine| {
            over_groups
                .iter()
                .flatten()
                .any(|theirs| theirs.overrides(&mine))
        });
        if !replaced {
            out.push(class.clone());
        }
    }
    out.extend(over.iter().cloned());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class::parse;
    use crate::theme::Theme;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// A theme carrying the tokens these tests name. Without one, `p-4` is not
    /// in the subset at all and every merge below would be comparing two empty
    /// lists and passing for the wrong reason.
    fn theme() -> Theme {
        Theme::parse(
            r"
@theme {
  --color-accent: #006FEE;
  --color-panel: #1C1C1F;
  --spacing-1: 2px;
  --spacing-2: 4px;
  --spacing-4: 8px;
  --spacing-6: 16px;
  --radius-card: 8px;
}
",
        )
    }

    fn classes(input: &str) -> Vec<Class> {
        let theme = theme();
        let (list, report) = parse(input, &theme);
        assert!(
            report.rejects().is_empty(),
            "the fixture itself must be in the subset: {input} -> {:?}",
            report.rejects()
        );
        list.accepted().to_vec()
    }

    fn text(classes: &[Class]) -> Vec<String> {
        classes.iter().map(Class::text).collect()
    }

    /// An arbitrary text length is a size, not a colour: `text-[13px]`
    /// must replace the token size and leave the ink standing, or the
    /// Scale tool's write strips the colour on every drag (0046).
    #[test]
    fn an_arbitrary_text_length_replaces_the_size_and_keeps_the_colour() {
        let merged = merge_with(&classes("text-accent"), &classes("text-[13px]"), &theme());
        assert_eq!(text(&merged), ["text-accent", "text-[13px]"]);
        // And two sizes are one group: the later write replaces.
        let merged = merge_with(&classes("text-[13px]"), &classes("text-[20px]"), &theme());
        assert_eq!(text(&merged), ["text-[20px]"]);

        assert!(arbitrary_length("[48px]"));
        assert!(arbitrary_length("[1.5rem]"));
        assert!(!arbitrary_length("[#FFAA00]"));
        assert!(!arbitrary_length("accent"));
    }

    /// The sentence from `0004-document-format.md`, as a test.
    #[test]
    fn an_instance_setting_p6_over_a_base_p4_wins() {
        let merged = merge(&classes("p-4 flex"), &classes("p-6"));
        assert_eq!(text(&merged), ["flex", "p-6"]);
    }

    #[test]
    fn a_shorthand_replaces_the_longhands_it_covers() {
        // p-6 writes every side, so it replaces px-2 entirely.
        let merged = merge(&classes("px-2 pt-1"), &classes("p-6"));
        assert_eq!(text(&merged), ["p-6"]);
    }

    #[test]
    fn a_longhand_does_not_replace_the_shorthand() {
        // "4 all round, except 2 on the sides" — dropping p-4 here would change
        // the design, which is the whole reason the relation is directional.
        let merged = merge(&classes("p-4"), &classes("px-2"));
        assert_eq!(text(&merged), ["p-4", "px-2"]);
    }

    #[test]
    fn variants_do_not_merge_across_each_other() {
        // Merging these would silently delete the hover style.
        let merged = merge(&classes("hover:p-4"), &classes("p-6"));
        assert_eq!(text(&merged), ["hover:p-4", "p-6"]);

        let merged = merge(&classes("hover:p-4"), &classes("hover:p-6"));
        assert_eq!(text(&merged), ["hover:p-6"]);
    }

    #[test]
    fn bare_utilities_conflict_by_property_not_by_spelling() {
        // Nothing in the text of either says "position".
        let merged = merge(&classes("absolute"), &classes("relative"));
        assert_eq!(text(&merged), ["relative"]);
        // ... and these two do not conflict at all, though Section puts both in
        // Position.
        let merged = merge(&classes("absolute"), &classes("top-4"));
        assert_eq!(text(&merged), ["absolute", "top-4"]);
    }

    #[test]
    fn a_colour_and_a_size_on_the_same_stem_still_conflict() {
        // Both are `bg`, and the last one is what the element gets.
        let merged = merge(&classes("bg-accent"), &classes("bg-panel"));
        assert_eq!(text(&merged), ["bg-panel"]);
    }

    #[test]
    fn unrelated_classes_all_survive() {
        // Sorted, because `parse` canonicalises by section and the claim here is
        // survival rather than order.
        let merged = merge(&classes("flex gap-4"), &classes("rounded-card"));
        let mut got = text(&merged);
        got.sort();
        assert_eq!(got, ["flex", "gap-4", "rounded-card"]);
    }

    #[test]
    fn merging_nothing_over_a_base_changes_nothing() {
        let base = classes("flex gap-4 p-4");
        assert_eq!(merge(&base, &[]), base);
    }

    #[test]
    fn rounded_corners_narrow_correctly() {
        let merged = merge(&classes("rounded-card"), &classes("rounded-t-none"));
        assert_eq!(text(&merged), ["rounded-card", "rounded-t-none"]);
        let merged = merge(&classes("rounded-t-none"), &classes("rounded-card"));
        assert_eq!(text(&merged), ["rounded-card"]);
    }

    #[test]
    fn a_group_never_overrides_across_different_variants() {
        let a = Group {
            name: "p".to_string(),
            variants: vec!["hover".to_string()],
        };
        let b = Group {
            name: "p".to_string(),
            variants: Vec::new(),
        };
        assert!(!a.overrides(&b));
        assert!(!b.overrides(&a));
    }
}

#[cfg(test)]
mod typography_groups {
    use super::*;
    use crate::class::parse;

    fn theme() -> crate::Theme {
        crate::Theme::parse(
            r#"@theme {
                --color-ink: #111;
                --text-xl: 20px;
                --text-sm: 14px;
                --font-sans: "Inter";
                --font-mono: "Mono";
                --font-weight-medium: 500;
            }"#,
        )
    }

    fn classes(s: &str) -> Vec<Class> {
        parse(s, &theme()).0.accepted().to_vec()
    }

    fn text(merged: &[Class]) -> Vec<String> {
        merged.iter().map(Class::text).collect()
    }

    /// A size, a colour and an alignment share the `text-` stem and three
    /// different properties, so none of them may clobber another.
    ///
    /// **The Typography panel trips this immediately**: writing `text-center`
    /// deleted the node's size and colour, because the group was the stem.
    #[test]
    fn text_size_colour_and_alignment_coexist() {
        let merged = merge_with(
            &classes("text-xl text-ink"),
            &classes("text-center"),
            &theme(),
        );
        let mut got = text(&merged);
        got.sort();
        assert_eq!(got, ["text-center", "text-ink", "text-xl"]);

        // And like replaces like.
        let merged = merge_with(&classes("text-center"), &classes("text-right"), &theme());
        assert_eq!(text(&merged), ["text-right"]);
        let merged = merge_with(&classes("text-xl text-ink"), &classes("text-sm"), &theme());
        let mut got = text(&merged);
        got.sort();
        assert_eq!(got, ["text-ink", "text-sm"]);
    }

    /// A family and a weight share the `font-` stem and two properties.
    #[test]
    fn font_family_and_weight_coexist() {
        let merged = merge_with(&classes("font-mono"), &classes("font-medium"), &theme());
        let mut got = text(&merged);
        got.sort();
        assert_eq!(got, ["font-medium", "font-mono"]);

        let merged = merge_with(&classes("font-mono"), &classes("font-sans"), &theme());
        assert_eq!(text(&merged), ["font-sans"]);
        let merged = merge_with(&classes("font-medium"), &classes("font-700"), &theme());
        assert_eq!(text(&merged), ["font-700"]);
    }
}
