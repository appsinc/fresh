//! Parsing, validating and canonicalising a `className` string.
//!
//! The guarantee this file owes the rest of the crate
//! (`0004-tailwind-subset.md`, "What the compiler must guarantee"):
//!
//! - every accepted class resolves by **lookup**, never by consulting another
//!   node's resolved layout;
//! - serialisation is **canonical** — variant order and utility order are fixed,
//!   so parse → serialise → parse is byte-stable;
//! - a class outside the subset is **preserved inert**, not dropped (D-055).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::bare::BARE;
use crate::error::Reject;
use crate::family::{Match, Section, ValueSpec, lookup};
use crate::scope::{OUT_OF_SCOPE, V3_RENAMES};
use crate::stems::STEMS;
use crate::theme::{Namespace, Theme};

/// Variant groups, in the order they serialise. The enum order *is* the canonical
/// order: `md:dark:group-hover:first:data-[state=open]:focus-visible:bg-accent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VariantKind {
    Breakpoint,
    Mode,
    Relational,
    Structural,
    Data,
    Interaction,
}

const INTERACTION: &[&str] = &[
    "hover",
    "focus",
    "focus-visible",
    "focus-within",
    "active",
    "disabled",
];
const STRUCTURAL: &[&str] = &["first", "last", "only", "even", "odd"];
const RELATIONAL: &[&str] = &[
    "group-hover",
    "group-focus",
    "group-focus-visible",
    "group-active",
    "group-disabled",
];

/// Variants that are real Tailwind and deliberately refused, each with the
/// decision that refused it. Listed so the error can say *why*.
const REFUSED_VARIANTS: &[(&str, &str)] = &[
    (
        "peer",
        "D-053 — cross-sibling, so no variant expresses it and no control authors it",
    ),
    ("has", "D-003 — a relational selector is a cascade"),
    ("not", "D-003 — a negated selector is a cascade"),
    (
        "supports",
        "D-003 — a feature query is resolved by a user agent, which we are not",
    ),
    (
        "motion-safe",
        "D-053 — reduced motion is honoured globally by the renderer",
    ),
    (
        "motion-reduce",
        "D-053 — reduced motion is honoured globally by the renderer",
    ),
    ("print", "D-004 — we are a web product design tool"),
    ("rtl", "not in v1; no control"),
    ("ltr", "not in v1; no control"),
    ("open", "not in v1; use a data-state variant"),
    ("target", "not in v1; no control"),
    ("visited", "not in v1; no control"),
];

/// One variant prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub kind: VariantKind,
    pub text: String,
}

/// An accepted class: its variants, the utility, and where it sorts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    pub variants: Vec<Variant>,
    pub utility: String,
    section: Section,
    order: usize,
}

impl Class {
    /// The canonical spelling: variants in canonical order, then the utility.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        let mut variants = self.variants.clone();
        variants.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.text.cmp(&b.text)));
        for v in &variants {
            out.push_str(&v.text);
            out.push(':');
        }
        out.push_str(&self.utility);
        out
    }
}

/// The document half of a parsed `className`: what we accepted, and what we kept
/// but will not apply.
///
/// **This type is document state and nothing else.** What *happened* during a
/// parse — rejections, renames — lives in [`Report`], because a report is about
/// an event and a document is not. The round-trip property is stated over this
/// type alone, and the first run of that property is what forced the split: a
/// v3 → v4 rename is reported once on import and never again, so a `ClassList`
/// carrying the report could not equal its own re-parse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassList {
    accepted: Vec<Class>,
    /// Preserved inert, in the order they were written (D-055). These round-trip
    /// unchanged — which is why the property test covers them.
    inert: Vec<String>,
}

/// What a parse found. Consumed by an import report, by an MCP write failure, and
/// by the canvas error state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    rejects: Vec<Reject>,
    renamed: Vec<(String, &'static str)>,
}

impl Report {
    #[must_use]
    pub fn rejects(&self) -> &[Reject] {
        &self.rejects
    }

    /// v3 → v4 renames applied — the one normalisation D-055 permits.
    #[must_use]
    pub fn renamed(&self) -> &[(String, &'static str)] {
        &self.renamed
    }

    /// Whether this may be written by a control or an MCP tool. Authoring is
    /// strict, import is not (D-055).
    #[must_use]
    pub fn is_authorable(&self) -> bool {
        self.rejects.is_empty()
    }

    /// Rejections an import counts separately rather than as one more unsupported
    /// class, so a v2 revisit can measure real usage (D-034, D-055).
    pub fn counted_separately(&self) -> impl Iterator<Item = &Reject> {
        self.rejects.iter().filter(|r| r.counted_separately())
    }
}

/// Parse a `className` string into document state and a report.
///
/// Never fails: a class outside the subset becomes an inert entry plus a
/// [`Reject`] explaining it. The *caller* decides what that means — an authored
/// write refuses, an import reports (D-055). Returning both halves means a caller
/// cannot ignore the report by accident.
#[must_use]
pub fn parse(input: &str, theme: &Theme) -> (ClassList, Report) {
    let mut classes = ClassList::default();
    let mut report = Report::default();

    for raw in input.split_whitespace() {
        match parse_one(raw, theme) {
            Ok(Accepted::Class(class)) => classes.accepted.push(class),
            Ok(Accepted::Renamed(class, from, to)) => {
                classes.accepted.push(class);
                report.renamed.push((from, to));
            }
            Err(reject) => {
                classes.inert.push(raw.to_string());
                report.rejects.push(reject);
            }
        }
    }
    classes
        .accepted
        .sort_by(|a, b| a.section.cmp(&b.section).then(a.order.cmp(&b.order)));
    (classes, report)
}

impl ClassList {
    /// Canonical serialisation: accepted utilities in section order, then inert
    /// classes in the order they were written.
    ///
    /// Inert classes come last and keep their original order because they are
    /// bytes we are holding for the user, not utilities we understand well enough
    /// to sort.
    #[must_use]
    pub fn text(&self) -> String {
        let mut parts: Vec<String> = self.accepted.iter().map(Class::text).collect();
        parts.extend(self.inert.iter().cloned());
        parts.join(" ")
    }

    /// Rebuild a list from parts.
    ///
    /// The write path needs this: a layout edit merges new classes onto the
    /// accepted ones and must carry the inert ones through untouched (D-055).
    /// There is no validation here on purpose — both halves came out of a
    /// `ClassList` already, and re-checking them would make a round trip
    /// through this constructor lossy for anything the parser renames.
    #[must_use]
    pub fn from_parts(mut accepted: Vec<Class>, inert: Vec<String>) -> Self {
        // **Canonical order, like `parse` produces.** `0004-tailwind-subset.md`
        // says any other order "is rewritten to canonical order on serialise",
        // and `text()` writes whatever order it is handed — so a list built
        // here and not sorted serialises differently from the same list
        // re-parsed, and a file's class strings stop being stable across an
        // edit. Found by `resolution_is_a_fixed_point`; it had been true of
        // every layout edit since `from_parts` was added.
        accepted.sort_by(|a, b| a.section.cmp(&b.section).then(a.order.cmp(&b.order)));
        Self { accepted, inert }
    }

    #[must_use]
    pub fn accepted(&self) -> &[Class] {
        &self.accepted
    }

    #[must_use]
    pub fn inert(&self) -> &[String] {
        &self.inert
    }

    /// Total tokens held. Nothing is ever dropped, so this equals the number of
    /// whitespace-separated tokens that went in (D-055).
    #[must_use]
    pub fn len(&self) -> usize {
        self.accepted.len() + self.inert.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

enum Accepted {
    Class(Class),
    Renamed(Class, String, &'static str),
}

fn parse_one(raw: &str, theme: &Theme) -> Result<Accepted, Reject> {
    if raw.starts_with('!') || raw.ends_with('!') {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "`!important` has no cascade to override and no control to show it",
        });
    }

    let (variants, body) = split_variants(raw)?;

    if let Some((_, to)) = V3_RENAMES.iter().find(|(from, _)| *from == body) {
        let class = resolve(raw, to, variants, theme)?;
        return Ok(Accepted::Renamed(class, body.to_string(), to));
    }

    resolve(raw, body, variants, theme).map(Accepted::Class)
}

/// Split `md:hover:bg-accent` into its variants and `bg-accent`. Bracket-aware, so
/// `data-[state=open]:` is one variant and a `:` inside brackets is not a split.
fn split_variants(raw: &str) -> Result<(Vec<Variant>, &str), Reject> {
    let mut variants = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let bytes = raw.as_bytes();

    for (i, byte) in bytes.iter().enumerate() {
        match byte {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => {
                variants.push(classify_variant(raw, &raw[start..i])?);
                start = i + 1;
            }
            _ => {}
        }
    }
    Ok((variants, &raw[start..]))
}

fn classify_variant(raw: &str, text: &str) -> Result<Variant, Reject> {
    // An arbitrary variant is a selector, which is a cascade. Caught first
    // because `[&>*]` would otherwise look like an unknown name.
    if text.starts_with('[') {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "an arbitrary variant is a selector, so a cascade (D-003)",
        });
    }
    if text.starts_with('@') {
        return Err(Reject::OutOfScope {
            class: raw.to_string(),
            decision: "D-034",
            why: "a container query resolves against a computed container size, which is a cascade engine",
        });
    }

    let base = text.split_once('/').map_or(text, |(head, _)| head);

    if let Some((_, why)) = REFUSED_VARIANTS
        .iter()
        .find(|(name, _)| base == *name || base.starts_with(&alloc::format!("{name}-")))
    {
        return Err(Reject::OutOfScope {
            class: raw.to_string(),
            decision: "D-053",
            why,
        });
    }

    let kind = if base == "dark" {
        VariantKind::Mode
    } else if RELATIONAL.contains(&base) || base == "group" {
        VariantKind::Relational
    } else if STRUCTURAL.contains(&base) {
        VariantKind::Structural
    } else if INTERACTION.contains(&base) {
        VariantKind::Interaction
    } else if base.starts_with("data-[") || base.starts_with("aria-[") {
        VariantKind::Data
    } else if matches!(base, "sm" | "md" | "lg") {
        // Breakpoint names come from `--breakpoint-*`; the three defaults are
        // accepted here and checked against the theme by the caller that has one.
        VariantKind::Breakpoint
    } else {
        return Err(Reject::UnknownVariant {
            class: raw.to_string(),
            variant: text.to_string(),
        });
    };

    Ok(Variant {
        kind,
        text: text.to_string(),
    })
}

fn resolve(raw: &str, body: &str, variants: Vec<Variant>, theme: &Theme) -> Result<Class, Reject> {
    if body.starts_with('[') {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "an arbitrary property is an arbitrary CSS declaration (D-003)",
        });
    }

    if let Some((name, decision, why)) = OUT_OF_SCOPE
        .iter()
        .find(|(name, _, _)| body == *name || body.starts_with(&alloc::format!("{name}-")))
    {
        let _ = name;
        return Err(Reject::OutOfScope {
            class: raw.to_string(),
            decision,
            why,
        });
    }

    let found = lookup(body).ok_or_else(|| Reject::UnknownUtility {
        class: raw.to_string(),
    })?;

    if let Match::Stem { stem, value, .. } = &found {
        check_value(raw, stem.name, stem.value, value, theme)?;
    }

    // **Where this sorts, in two parts.**
    //
    // `depth` is the cascade: a shorthand is written before the sides that
    // override it, so the narrower utility wins — Tailwind emits `padding`
    // before `padding-top` for the same reason. `rank` only breaks ties inside
    // one depth, so every other family keeps the order `STEMS` lists.
    //
    // **The name, not the pointer.** This read `core::ptr::eq(s, *stem)`, and
    // whether two references to a `const` array element compare equal is a
    // codegen detail: it resolved on Linux and did not on macOS, where
    // `unwrap_or(0)` then gave *every* stem class order `0` and canonical
    // serialisation quietly became "whatever order it was written in". A
    // missing stem is now a bug that shows, not a zero that hides.
    let (depth, rank) = match &found {
        Match::Bare { name, .. } => (
            0,
            BARE.iter()
                .position(|(n, _)| n == name)
                .expect("a matched bare utility is in BARE"),
        ),
        Match::Stem { stem, .. } => (
            crate::conflict::override_depth(stem.name),
            STEMS
                .iter()
                .position(|s| s.name == stem.name)
                .expect("a matched stem is in STEMS"),
        ),
    };
    let order = depth * STEMS.len() + rank;

    Ok(Class {
        variants,
        utility: body.to_string(),
        section: found.section(),
        order,
    })
}

const UNITS: &[&str] = &["px", "rem", "em", "%", "deg", "ms", "s", "fr", "vw", "vh"];
const BANNED_UNITS: &[&str] = &["pt", "cm", "in", "ch", "ex", "vmin", "vmax", "pc", "mm"];

fn check_value(
    raw: &str,
    family: &'static str,
    spec: ValueSpec,
    value: &str,
    theme: &Theme,
) -> Result<(), Reject> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        // A shadow-shaped stem takes a whole shadow list as its arbitrary
        // value (0043's Effects editor writes exactly this): layers split
        // on commas, lengths and a colour split on the underscores
        // Tailwind's arbitrary syntax uses for spaces.
        if matches!(
            spec,
            ValueSpec::Length {
                ns: Namespace::Shadow | Namespace::InsetShadow | Namespace::DropShadow,
                ..
            }
        ) {
            return check_arbitrary_shadow(raw, inner);
        }
        // The image fill (0045): `bg-[url(assets/<name>)]`, the one url()
        // the subset carries, a reference into the file's own assets/
        // directory. Only the bg family takes it, and only one of it.
        if raw.strip_prefix("bg-").is_some_and(|v| v.starts_with('['))
            && let Some(path) = inner
                .strip_prefix("url(assets/")
                .and_then(|v| v.strip_suffix(')'))
        {
            {
                if !path.is_empty()
                    && !path.contains("url(")
                    && path
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
                {
                    return Ok(());
                }
                return Err(Reject::BadArbitrary {
                    class: raw.to_string(),
                    rule: "an asset reference is url(assets/<name>) with one plain file name",
                });
            }
        }
        // The one grid template the subset admits (D-054): the auto-fit
        // form, on columns only, in its exact no-space spelling. Carved the
        // way the shadow list is: a compound value, still a deterministic
        // lookup. Every other template syntax is refused loudly rather than
        // falling through to the generic "not a length" message, because
        // "grid-cols-[200px_1fr]" failing with a rule about numbers would
        // send the writer hunting in the wrong place.
        if matches!(family, "grid-cols" | "grid-rows") {
            if family == "grid-cols" && crate::grid::auto_fit_min(inner).is_some() {
                return Ok(());
            }
            return Err(Reject::BadArbitrary {
                class: raw.to_string(),
                rule: "the one grid template is grid-cols-[repeat(auto-fit,minmax(<N>px,1fr))]; \
                       every other template shape is out of the subset (D-054)",
            });
        }
        return check_arbitrary(raw, inner);
    }

    match spec {
        ValueSpec::Length { ns, keywords } => {
            if keywords.contains(&value) || is_fraction(value) {
                return Ok(());
            }
            token_or_reject(raw, ns, value, theme)
        }
        ValueSpec::MaxWidthStem { keywords } => {
            if keywords.contains(&value)
                || is_fraction(value)
                || theme.get(Namespace::Container, value).is_some()
                || theme.get(Namespace::Spacing, value).is_some()
            {
                return Ok(());
            }
            Err(Reject::UnknownToken {
                class: raw.to_string(),
                name: value.to_string(),
                near: theme.near(Namespace::Container, value),
            })
        }
        ValueSpec::BorderStem { keywords } => {
            if keywords.contains(&value) || theme.get(Namespace::Color, value).is_some() {
                return Ok(());
            }
            // The width half: a bare integer is Tailwind's pixel scale, and
            // an arbitrary value is settled by its shape (a colour form was
            // already consumed by the lookup above when the theme knows it;
            // here brackets mean a length or an explicit colour literal).
            if value.parse::<u32>().is_ok() {
                return Ok(());
            }
            if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                return check_arbitrary(raw, inner);
            }
            Err(Reject::UnknownToken {
                class: raw.to_string(),
                name: value.to_string(),
                near: theme.near(Namespace::Color, value),
            })
        }
        ValueSpec::Color { ns, keywords } => {
            if keywords.contains(&value) {
                return Ok(());
            }
            token_or_reject(raw, ns, value, theme)
        }
        ValueSpec::GradientStop { ns, keywords } => {
            if keywords.contains(&value) {
                return Ok(());
            }
            // `from-10%`: a stop position. Bounded at 100 because a stop past
            // the box has no handle on the canvas; Tailwind itself accepts any
            // positive integer here, and the overflow forms are refused rather
            // than silently clamped.
            if let Some(percent) = value.strip_suffix('%') {
                return match percent.parse::<u16>() {
                    Ok(n) if n <= 100 => Ok(()),
                    _ => Err(Reject::OutOfRange {
                        class: raw.to_string(),
                        family,
                        min: 0,
                        max: 100,
                    }),
                };
            }
            token_or_reject(raw, ns, value, theme)
        }
        ValueSpec::Int { max, keywords } => {
            if keywords.contains(&value) {
                return Ok(());
            }
            match value.parse::<u16>() {
                Ok(n) if n <= max => Ok(()),
                _ => Err(Reject::OutOfRange {
                    class: raw.to_string(),
                    family,
                    min: 0,
                    max,
                }),
            }
        }
        ValueSpec::Enum(options) => {
            options
                .contains(&value)
                .then_some(())
                .ok_or_else(|| Reject::BadValue {
                    class: raw.to_string(),
                    family,
                    expected: "one of its enumerated keywords",
                })
        }
        ValueSpec::TextStem => {
            // A `--text-*` size, a `--color-*` colour, or nothing.
            if theme.get(Namespace::Text, value).is_some()
                || theme.get(Namespace::Color, value).is_some()
                || value == "current"
            {
                Ok(())
            } else {
                Err(Reject::UnknownToken {
                    class: raw.to_string(),
                    name: value.to_string(),
                    near: theme.near(Namespace::Text, value),
                })
            }
        }
        ValueSpec::FontStem => {
            // A `--font-*` family, a `--font-weight-*` weight, or a bare
            // hundred (100–900), per the subset spec's §3 table.
            let hundred = value
                .parse::<u16>()
                .is_ok_and(|n| (100..=900).contains(&n) && n % 100 == 0);
            if hundred
                || theme.get(Namespace::Font, value).is_some()
                || theme.get(Namespace::FontWeight, value).is_some()
            {
                Ok(())
            } else {
                Err(Reject::UnknownToken {
                    class: raw.to_string(),
                    name: value.to_string(),
                    near: theme.near(Namespace::FontWeight, value),
                })
            }
        }
        ValueSpec::Angle | ValueSpec::Duration => {
            value
                .parse::<u32>()
                .map(|_| ())
                .map_err(|_| Reject::BadValue {
                    class: raw.to_string(),
                    family,
                    expected: "a number, or an arbitrary value with a unit",
                })
        }
    }
}

fn token_or_reject(raw: &str, ns: Namespace, value: &str, theme: &Theme) -> Result<(), Reject> {
    if theme.get(ns, value).is_some() {
        return Ok(());
    }
    Err(Reject::UnknownToken {
        class: raw.to_string(),
        name: value.to_string(),
        near: theme.near(ns, value),
    })
}

/// An arbitrary shadow list: per layer, two to four lengths then an
/// optional colour, every token a literal. Deterministic like every other
/// accepted arbitrary value (D-022), just a compound one.
fn check_arbitrary_shadow(raw: &str, inner: &str) -> Result<(), Reject> {
    let bad = || Reject::BadArbitrary {
        class: raw.to_string(),
        rule: "a shadow is two to four lengths then an optional literal colour, per layer",
    };
    // rgb() carries no commas in the slash-alpha form the serialiser
    // writes, so layer splitting on commas is unambiguous for our own
    // output; legacy comma rgb() inside an arbitrary value is refused.
    for layer in inner.split(',') {
        let mut lengths = 0usize;
        let mut colour = false;
        for part in layer.split('_').filter(|p| !p.is_empty()) {
            if colour {
                // Inside the colour function: its slash-alpha tokens arrived
                // as underscores and the resolver validates them in full.
                continue;
            }
            let numeric = part
                .strip_suffix("px")
                .unwrap_or(part)
                .trim_start_matches('-')
                .parse::<f32>()
                .is_ok();
            if numeric {
                lengths += 1;
                if lengths > 4 {
                    return Err(bad());
                }
                continue;
            }
            if part.starts_with('#') || part.starts_with("rgb(") {
                colour = true;
                continue;
            }
            return Err(bad());
        }
        if lengths < 2 {
            return Err(bad());
        }
    }
    Ok(())
}

/// D-022's rule: a static arbitrary value is a deterministic lookup and is
/// accepted; anything needing another node's resolved layout is not.
fn check_arbitrary(raw: &str, inner: &str) -> Result<(), Reject> {
    const BAD: &[(&str, &str)] = &[
        (
            "calc(",
            "`calc()` over mixed units needs the parent's resolved size (D-022)",
        ),
        (
            "clamp(",
            "`clamp()` across unit types needs a resolved size (D-022)",
        ),
        (
            "min(",
            "`min()` across unit types needs a resolved size (D-022)",
        ),
        (
            "max(",
            "`max()` across unit types needs a resolved size (D-022)",
        ),
        (
            "var(",
            "a variable outside @theme is a value we cannot resolve or show in a field",
        ),
        (
            "env(",
            "`env()` is resolved by the user agent, which we are not",
        ),
        (
            "attr(",
            "`attr()` is resolved by the user agent, which we are not",
        ),
        ("url(", "an external url is not an asset in this document"),
    ];
    for (needle, rule) in BAD {
        if inner.contains(needle) {
            return Err(Reject::BadArbitrary {
                class: raw.to_string(),
                rule,
            });
        }
    }
    if matches!(inner, "inherit" | "initial" | "unset" | "revert") {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "a CSS-wide keyword is the cascade (D-003)",
        });
    }
    if inner.contains('&') {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "an arbitrary variant is a selector, so a cascade (D-003)",
        });
    }
    if let Some(unit) = BANNED_UNITS.iter().find(|u| inner.ends_with(**u)) {
        return Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: match *unit {
                "pt" | "cm" | "in" | "mm" | "pc" => "print units are out of scope (D-004)",
                _ => "this unit buys nothing a breakpoint does not",
            },
        });
    }
    // A colour, a bare number, or a number with an accepted unit.
    let numeric_ok = inner.starts_with('#')
        || inner.parse::<f32>().is_ok()
        || UNITS.iter().any(|u| {
            inner
                .strip_suffix(u)
                .is_some_and(|n| !n.is_empty() && n.trim_start_matches('-').parse::<f32>().is_ok())
        });
    if numeric_ok {
        Ok(())
    } else {
        Err(Reject::BadArbitrary {
            class: raw.to_string(),
            rule: "an arbitrary value must resolve to a literal length, colour or number",
        })
    }
}

fn is_fraction(value: &str) -> bool {
    value
        .split_once('/')
        .is_some_and(|(a, b)| a.parse::<u16>().is_ok() && b.parse::<u16>().is_ok_and(|d| d != 0))
}
