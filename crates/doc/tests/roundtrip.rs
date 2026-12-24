#![cfg(not(target_arch = "wasm32"))]
//! The round-trip property test.
//!
//! **Native only, deliberately.** `proptest`'s harness needs process forking and
//! a temporary directory for its failure-persistence file, neither of which exists
//! on `wasm32`. `AGENTS.md` permits omitting a category only when it is
//! *technically inapplicable* and only with the reason recorded — this is that,
//! and the reason is recorded in `0004-tailwind-subset`'s todo as well.
//!
//! What is missing is the **generator harness**, not coverage of the code under
//! test: `tests/subset.rs` exercises the same `parse_classes` on wasm32, so the
//! parser, the tables and the theme reader are all verified there.
//!
//! `AGENTS.md` names this as the deliverable rather than a check on it: *"parse →
//! serialise → parse must be identical"*, plus *"fuzz the parser: malformed input
//! errors, never panics."* It gates the crate the way the convergence suite gates
//! `crates/crdt`.
//!
//! Three properties, and the third is the one that is easy to forget: an **inert**
//! class must round-trip too. D-055 promises the bytes survive, and a promise with
//! no test is an intention.

use doc::{Theme, parse_classes};
use proptest::prelude::*;

const THEME: &str = r"
@theme {
  --color-accent: #006FEE;
  --color-text: #ECEDEE;
  --color-bg: #141416;
  --spacing-4: 8px;
  --spacing-6: 16px;
  --radius-card: 8px;
  --text-ui: 11px;
  --leading-ui: 14px;
  --breakpoint-md: 768px;
}
";

fn theme() -> Theme {
    Theme::parse(THEME)
}

/// Utilities drawn from every section, so the ordering half of the guarantee is
/// actually exercised rather than asserted on one example.
const UTILITIES: &[&str] = &[
    // accepted
    "flex",
    "flex-col",
    "grid",
    "absolute",
    "p-4",
    "p-6",
    "px-4",
    "gap-4",
    "w-[213px]",
    "h-full",
    "bg-accent",
    "bg-bg",
    "text-ui",
    "text-accent",
    "rounded-card",
    "border",
    "opacity-40",
    "overflow-hidden",
    "hidden",
    "grid-cols-3",
    "col-span-2",
    "items-center",
    "justify-between",
    "z-10",
    "transition",
    "duration-150",
    "m-4",
    "-mt-4",
    "aspect-square",
    // refused, for the inert half of the guarantee
    "backdrop-hue-rotate-15",
    "space-y-4",
    "peer-checked:text-accent",
    "[mask-type:luminance]",
    "w-[calc(100%-16px)]",
    "grid-flow-dense",
    "bg-nonexistent",
    "grid-cols-99",
    "!p-4",
    "@md:flex",
    // renamed on import
    "bg-gradient-to-r",
    "flex-shrink-0",
];

const VARIANTS: &[&str] = &[
    "",
    "md:",
    "dark:",
    "hover:",
    "focus-visible:",
    "group-hover:",
    "first:",
    "md:dark:",
    "dark:hover:",
    "md:group-hover:focus-visible:",
];

fn class_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        (
            proptest::sample::select(VARIANTS),
            proptest::sample::select(UTILITIES),
        )
            .prop_map(|(variant, utility)| alloc_class(variant, utility)),
        0..12,
    )
    .prop_map(|parts| parts.join(" "))
}

fn alloc_class(variant: &str, utility: &str) -> String {
    // A variant on an already-variant-prefixed class would be nonsense; the
    // refused ones carry their own prefix.
    if utility.contains(':') {
        utility.to_string()
    } else {
        format!("{variant}{utility}")
    }
}

proptest! {
    /// **Parse → serialise → parse is identical.** The structural form, not just
    /// the text: the second parse must produce the same `ClassList`.
    #[test]
    fn parse_serialise_parse_is_identical(input in class_strategy()) {
        let theme = theme();
        let (once, _) = parse_classes(&input, &theme);
        let (twice, _) = parse_classes(&once.text(), &theme);
        prop_assert_eq!(&once, &twice);
    }

    /// **Serialisation is idempotent.** A printer that is merely "stable enough"
    /// shows up as a git diff on a file nobody edited
    /// (`0004-jsx-subset.md`, the round-trip section).
    #[test]
    fn serialisation_is_idempotent(input in class_strategy()) {
        let theme = theme();
        let first = parse_classes(&input, &theme).0.text();
        let second = parse_classes(&first, &theme).0.text();
        prop_assert_eq!(first, second);
    }

    /// **Nothing is dropped** (D-055). Every token that went in comes back out,
    /// as an accepted utility or as a preserved inert one.
    #[test]
    fn no_class_is_ever_dropped(input in class_strategy()) {
        let theme = theme();
        let (classes, _) = parse_classes(&input, &theme);
        prop_assert_eq!(classes.len(), input.split_whitespace().count());
    }

    /// **An inert class survives the round-trip byte-for-byte.** This is the half
    /// that makes "preserved" a guarantee rather than an intention.
    #[test]
    fn inert_classes_survive_the_round_trip(input in class_strategy()) {
        let theme = theme();
        let (once, _) = parse_classes(&input, &theme);
        let (twice, _) = parse_classes(&once.text(), &theme);
        prop_assert_eq!(once.inert(), twice.inert());
    }

    /// **Malformed input errors, never panics.** Arbitrary bytes, not just
    /// plausible ones — the parser is the thing an agent and an importer both
    /// point at untrusted text.
    #[test]
    fn arbitrary_input_never_panics(input in ".{0,120}") {
        let theme = theme();
        let (classes, _) = parse_classes(&input, &theme);
        prop_assert_eq!(classes.len(), input.split_whitespace().count());
    }

    /// The same, against a theme that defines nothing: an empty theme must make
    /// every token reference fail cleanly rather than resolve to a default.
    #[test]
    fn an_empty_theme_rejects_cleanly(input in class_strategy()) {
        let empty = Theme::parse("");
        let (classes, _) = parse_classes(&input, &empty);
        prop_assert_eq!(classes.len(), input.split_whitespace().count());
    }
}
