//! Resolution, as properties over generated class lists.
//!
//! `proptest` forks and writes a persistence file, so it cannot build for
//! wasm32. The example-based half is in `modes.rs` and runs on every target.

#![cfg(not(target_arch = "wasm32"))]

use doc::class::parse;
use doc::resolve::{Active, resolve, resolved_list};
use doc::theme::Theme;
use proptest::prelude::*;

fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --color-page: #FFFFFF;
  --color-ink: #18181B;
  --color-brand: #2563EB;
  --spacing-2: 8px;
  --spacing-4: 16px;
}
",
    )
}

/// Utilities drawn from three different conflict groups, so a generated list
/// exercises both replacement and coexistence.
const UTILITIES: &[&str] = &["bg-page", "bg-ink", "bg-brand", "p-2", "p-4", "flex", "flex-col"];
const PREFIXES: &[&str] = &["", "dark:", "hover:", "md:", "md:dark:"];

fn class() -> impl Strategy<Value = String> {
    (0..PREFIXES.len(), 0..UTILITIES.len())
        .prop_map(|(p, u)| alloc_join(PREFIXES[p], UTILITIES[u]))
}

fn alloc_join(prefix: &str, utility: &str) -> String {
    format!("{prefix}{utility}")
}

proptest! {
    /// Nothing that comes out of resolution still carries a variant.
    ///
    /// A resolved class *is* a plain utility — that is what resolution means.
    /// If one survived with its variant attached, every downstream reader that
    /// skips variant-carrying classes would silently drop it.
    #[test]
    fn resolution_never_returns_a_variant(classes in prop::collection::vec(class(), 0..8), dark: bool) {
        let theme = theme();
        let text = classes.join(" ");
        let (list, _) = parse(&text, &theme);
        let active = if dark { Active::dark() } else { Active::light() };
        for class in resolve(&list, &active) {
            prop_assert!(
                class.variants.is_empty(),
                "{} survived resolution with a variant, from `{text}`",
                class.text()
            );
        }
    }

    /// Resolution is idempotent: resolving what resolution produced changes
    /// nothing. Otherwise a canvas that re-read its own output would drift.
    ///
    /// Stated over `resolved_list(..).text()` rather than over the `Vec<Class>`,
    /// because that is the path a caller actually uses and it is the one with a
    /// defined order. `resolve` returns base-then-override order, which is what
    /// the merge needs and is not canonical; `ClassList` canonicalises on
    /// serialise. Comparing the vectors directly conflates "the same classes"
    /// with "written in the same order", and the first of those is the property.
    #[test]
    fn resolution_is_a_fixed_point(classes in prop::collection::vec(class(), 0..8), dark: bool) {
        let theme = theme();
        let (list, _) = parse(&classes.join(" "), &theme);
        let active = if dark { Active::dark() } else { Active::light() };

        let once = resolved_list(&list, &active).text();
        let (again, _) = parse(&once, &theme);
        let twice = resolved_list(&again, &active).text();

        prop_assert_eq!(once, twice);
    }

    /// A list with no variants in it at all is untouched by the mode.
    ///
    /// The mode switch must be inert on a document that does not use modes —
    /// which is most documents, most of the time.
    #[test]
    fn a_document_without_variants_does_not_notice_the_mode(
        picks in prop::collection::vec(0..UTILITIES.len(), 0..8)
    ) {
        let theme = theme();
        let text = picks.iter().map(|i| UTILITIES[*i]).collect::<Vec<_>>().join(" ");
        let (list, _) = parse(&text, &theme);

        let light = resolve(&list, &Active::light());
        let dark = resolve(&list, &Active::dark());
        prop_assert_eq!(
            light.iter().map(|c| c.text()).collect::<Vec<_>>(),
            dark.iter().map(|c| c.text()).collect::<Vec<_>>()
        );
    }
}
