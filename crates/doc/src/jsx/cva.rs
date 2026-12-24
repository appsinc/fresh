//! Variants, through `cva`.
//!
//! `0004-document-format.md` picks CVA because it is the de-facto standard for
//! Tailwind variants, so a component we generate drops into a real codebase
//! untouched. The accepted form is a single call with object literals
//! throughout; anything computed inside it is rejected at parse
//! (`0004-jsx-subset.md`).
//!
//! Two halves live here, and they are different problems:
//!
//! - [`Cva`] is the **table**, from `const button = cva(base, { … })`. It is
//!   built by the parser, which has the AST.
//! - [`Binding`] is the **call site**, `className={button({ variant })}`. The
//!   node keeps that call as source text so it can be printed back unchanged,
//!   and this scans it. The grammar is tiny and closed — the parser already
//!   refused everything else — so a focused scanner is safer here than keeping
//!   a second, derived copy of it on the node where it could drift from the
//!   text that actually gets written out.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// One `cva()` table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cva {
    /// The classes every instance gets, before any variant.
    pub base: String,
    /// `variants: { variant: { primary: "…", ghost: "…" } }`, keyed by the
    /// variant name then the value.
    pub variants: BTreeMap<String, BTreeMap<String, String>>,
    /// `defaultVariants: { variant: "primary" }`.
    pub defaults: BTreeMap<String, String>,
    /// `compoundVariants: [{ variant: "primary", size: "sm", class: "…" }]`.
    /// Conditions are literal, which is what makes them matchable without
    /// evaluating anything.
    pub compound: Vec<Compound>,
}

/// One `compoundVariants` entry: every condition must hold for the class to apply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compound {
    pub when: BTreeMap<String, String>,
    pub class: String,
}

impl Cva {
    /// The class string for a given set of selected variants.
    ///
    /// Selection order is base, then each variant in name order, then the
    /// compounds that match. Name order rather than declaration order because
    /// `BTreeMap` gives a stable one for free, and the result is merged by
    /// [`crate::conflict`] afterwards — which settles conflicts by rule rather
    /// than by who came last.
    #[must_use]
    pub fn resolve(&self, selected: &BTreeMap<String, String>) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if !self.base.is_empty() {
            parts.push(&self.base);
        }

        let effective = self.effective(selected);

        for (name, values) in &self.variants {
            if let Some(chosen) = effective.get(name)
                && let Some(classes) = values.get(chosen)
                && !classes.is_empty()
            {
                parts.push(classes);
            }
        }

        for compound in &self.compound {
            let matches = compound
                .when
                .iter()
                .all(|(k, v)| effective.get(k).is_some_and(|got| got == v));
            if matches && !compound.class.is_empty() {
                parts.push(&compound.class);
            }
        }

        parts.join(" ")
    }

    /// What is actually selected: the instance's choices over `defaultVariants`.
    #[must_use]
    pub fn effective(&self, selected: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut out = self.defaults.clone();
        for (k, v) in selected {
            out.insert(k.clone(), v.clone());
        }
        out
    }

    /// Whether `value` is one of the values declared for `name`.
    ///
    /// The variant table is a second place a variant's values are written down
    /// — `export const props` is the other — so a value can be legal in one and
    /// not the other. Expansion checks the declaration; this exists so a
    /// mismatch between the two can be reported rather than silently producing
    /// no classes.
    #[must_use]
    pub fn knows(&self, name: &str, value: &str) -> bool {
        self.variants
            .get(name)
            .is_some_and(|values| values.contains_key(value))
    }
}

/// A `cva` call site: which table, and which prop feeds each variant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Binding {
    /// The table's name — `button` in `button({ variant })`.
    pub table: String,
    /// Variant name → the prop name supplying it. `{ variant }` is shorthand
    /// for `{ variant: variant }`, so both spell the same mapping.
    pub args: BTreeMap<String, String>,
}

/// Scan a `cva` binding call.
///
/// Returns `None` for anything that is not `identifier({ … })`. The parser has
/// already refused every other shape, so `None` here means the text was not a
/// binding call rather than that it was a malformed one.
#[must_use]
pub fn parse_binding(text: &str) -> Option<Binding> {
    let text = text.trim();
    let open = text.find('(')?;
    let table = text[..open].trim();
    if table.is_empty() || !is_identifier(table) {
        return None;
    }
    let rest = text[open + 1..].trim_end();
    let rest = rest.strip_suffix(')')?.trim();

    // `button()` — a table used with no arguments is legal; every variant then
    // comes from `defaultVariants`.
    if rest.is_empty() {
        return Some(Binding {
            table: table.to_string(),
            args: BTreeMap::new(),
        });
    }

    let inner = rest.strip_prefix('{')?.strip_suffix('}')?;
    let mut args = BTreeMap::new();
    for entry in inner.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (name, from) = match entry.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (entry, entry),
        };
        if !is_identifier(name) || !is_identifier(from) {
            return None;
        }
        args.insert(name.to_string(), from.to_string());
    }
    Some(Binding {
        table: table.to_string(),
        args,
    })
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn table() -> Cva {
        let mut variants = BTreeMap::new();
        let mut variant = BTreeMap::new();
        variant.insert(
            "primary".to_string(),
            "bg-accent text-on-accent".to_string(),
        );
        variant.insert("ghost".to_string(), "bg-transparent".to_string());
        variants.insert("variant".to_string(), variant);
        let mut size = BTreeMap::new();
        size.insert("sm".to_string(), "h-8".to_string());
        size.insert("lg".to_string(), "h-12".to_string());
        variants.insert("size".to_string(), size);

        let mut defaults = BTreeMap::new();
        defaults.insert("variant".to_string(), "primary".to_string());
        defaults.insert("size".to_string(), "sm".to_string());

        let mut when = BTreeMap::new();
        when.insert("variant".to_string(), "ghost".to_string());
        when.insert("size".to_string(), "lg".to_string());

        Cva {
            base: "inline-flex items-center".to_string(),
            variants,
            defaults,
            compound: vec![Compound {
                when,
                class: "px-6".to_string(),
            }],
        }
    }

    #[test]
    fn with_nothing_selected_the_defaults_apply() {
        // Base first, then variants in *name* order — `size` before `variant`.
        // Order is not the semantics here: `conflict::merge` settles overlaps
        // by rule afterwards, so this only has to be stable.
        let got = table().resolve(&BTreeMap::new());
        assert_eq!(got, "inline-flex items-center h-8 bg-accent text-on-accent");
    }

    #[test]
    fn a_selection_beats_the_default() {
        let mut selected = BTreeMap::new();
        selected.insert("variant".to_string(), "ghost".to_string());
        let got = table().resolve(&selected);
        assert_eq!(got, "inline-flex items-center h-8 bg-transparent");
    }

    #[test]
    fn a_compound_applies_only_when_every_condition_holds() {
        let mut selected = BTreeMap::new();
        selected.insert("variant".to_string(), "ghost".to_string());
        // size is still the default `sm`, so the compound must not fire.
        assert!(!table().resolve(&selected).contains("px-6"));

        selected.insert("size".to_string(), "lg".to_string());
        assert!(table().resolve(&selected).contains("px-6"));
    }

    #[test]
    fn an_unknown_variant_value_contributes_nothing_rather_than_guessing() {
        let mut selected = BTreeMap::new();
        selected.insert("variant".to_string(), "nonsense".to_string());
        let got = table().resolve(&selected);
        assert!(
            !got.contains("bg-accent"),
            "the default must not sneak back"
        );
        assert!(!got.contains("bg-transparent"));
        assert!(got.starts_with("inline-flex"));
        assert!(!table().knows("variant", "nonsense"));
    }

    #[test]
    fn shorthand_and_explicit_args_mean_the_same_thing() {
        let short = parse_binding("button({ variant })").unwrap();
        let long = parse_binding("button({ variant: variant })").unwrap();
        assert_eq!(short, long);
        assert_eq!(short.table, "button");
        assert_eq!(
            short.args.get("variant").map(String::as_str),
            Some("variant")
        );
    }

    #[test]
    fn an_arg_may_come_from_a_differently_named_prop() {
        let binding = parse_binding("button({ variant: kind, size })").unwrap();
        assert_eq!(
            binding.args.get("variant").map(String::as_str),
            Some("kind")
        );
        assert_eq!(binding.args.get("size").map(String::as_str), Some("size"));
    }

    #[test]
    fn a_table_with_no_arguments_is_legal() {
        let binding = parse_binding("button()").unwrap();
        assert_eq!(binding.table, "button");
        assert!(binding.args.is_empty());
    }

    #[test]
    fn anything_that_is_not_a_binding_call_scans_to_none() {
        for text in [
            "",
            "button",
            "button(",
            "({ variant })",
            "button({ variant",
            "1button({ variant })",
            "button({ 1variant })",
            "button({ variant: 2 })",
        ] {
            assert!(parse_binding(text).is_none(), "{text:?} is not a binding");
        }
    }

    #[test]
    fn whitespace_does_not_change_the_meaning() {
        let tight = parse_binding("button({variant,size})").unwrap();
        let loose = parse_binding("  button( { variant , size } )  ").unwrap();
        assert_eq!(tight, loose);
    }
}
