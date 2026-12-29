//! Resolving a class list against the mode in force, and the theme as a node.
//!
//! `0036-variables-and-modes.md` is normative. These run on every target the
//! crate claims: a document that resolved differently in a Worker than on the
//! desktop would mean the share page and the editor disagree about what the
//! design looks like.

#![cfg(test)]

use doc::class::parse;
use doc::resolve::{Active, resolve, resolved_list};
use doc::theme::{Namespace, Theme};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --color-page: #FFFFFF;
  --color-ink: #18181B;
  --spacing-2: 8px;
  --spacing-4: 16px;
  --breakpoint-md: 48rem;
}
",
    )
}

/// The utilities that apply, as text.
fn applied(input: &str, active: &Active) -> Vec<String> {
    let theme = theme();
    let (list, report) = parse(input, &theme);
    assert!(
        report.rejects().is_empty(),
        "the fixture must be in the subset: {input} -> {:?}",
        report.rejects()
    );
    resolve(&list, active).iter().map(|c| c.text()).collect()
}

#[test]
fn a_mode_variant_does_not_apply_in_the_other_mode() {
    let light = applied("bg-page dark:bg-ink", &Active::light());
    assert!(light.contains(&"bg-page".to_string()), "{light:?}");
    assert!(!light.iter().any(|c| c.contains("dark:")), "{light:?}");
}

#[test]
fn a_mode_variant_wins_over_the_base_when_in_force() {
    let dark = applied("bg-page dark:bg-ink", &Active::dark());
    // The variant replaced the base rather than sitting beside it: they share a
    // conflict group, which is the same rule an instance override uses.
    assert!(dark.iter().any(|c| c.contains("bg-ink")), "{dark:?}");
    assert!(!dark.contains(&"bg-page".to_string()), "{dark:?}");
}

#[test]
fn it_wins_wherever_it_was_written() {
    // CSS gives `dark:bg-ink` the win because it is more specific, not because
    // of where it sits. Document order must not decide this.
    let before = applied("dark:bg-ink bg-page", &Active::dark());
    let after = applied("bg-page dark:bg-ink", &Active::dark());
    assert!(before.iter().any(|c| c.contains("bg-ink")), "{before:?}");
    assert_eq!(
        before, after,
        "order in the source must not change the result"
    );
}

#[test]
fn a_base_class_in_another_group_survives_a_mode() {
    let dark = applied("bg-page p-4 dark:bg-ink", &Active::dark());
    assert!(dark.contains(&"p-4".to_string()), "{dark:?}");
}

#[test]
fn a_variant_we_cannot_evaluate_does_not_apply() {
    // No breakpoint is modelled yet, so `md:` loses — the right answer at the
    // base width and the wrong one at `lg`. D-35 closes that; guessing now
    // would paint a canvas no viewport produces.
    let dark = applied("bg-page md:bg-ink", &Active::dark());
    assert!(dark.contains(&"bg-page".to_string()), "{dark:?}");
    assert!(!dark.iter().any(|c| c.contains("bg-ink")), "{dark:?}");
}

#[test]
fn an_interaction_variant_does_not_leak_into_the_resting_state() {
    let light = applied("bg-page hover:bg-ink", &Active::light());
    assert!(light.contains(&"bg-page".to_string()), "{light:?}");
    assert!(!light.iter().any(|c| c.contains("bg-ink")), "{light:?}");
}

#[test]
fn a_compound_variant_needs_every_part_in_force() {
    // `md:dark:` is only true when both are. One of them is not modelled, so it
    // never is — and that must not degrade to "the dark half counts".
    let dark = applied("bg-page md:dark:bg-ink", &Active::dark());
    assert!(!dark.iter().any(|c| c.contains("bg-ink")), "{dark:?}");
}

#[test]
fn resolving_carries_inert_classes_through() {
    let theme = theme();
    let (list, _) = parse("bg-page supports-[display:grid]:bg-ink", &theme);
    let resolved = resolved_list(&list, &Active::dark());
    // D-055: we do not know what an inert class sets, so it can neither apply
    // nor be overridden — but it is document state and must survive.
    assert_eq!(resolved.inert(), list.inert());
}

#[test]
fn a_mode_can_change_layout_and_not_only_colour() {
    // Figma's modes reskin; ours are CSS variants, so they can restructure. The
    // resolver must not quietly be a colour feature.
    let dark = applied("flex flex-row dark:flex-col", &Active::dark());
    assert!(dark.iter().any(|c| c.contains("flex-col")), "{dark:?}");
    assert!(!dark.contains(&"flex-row".to_string()), "{dark:?}");
}

#[test]
fn the_theme_round_trips_through_a_node() {
    let css = theme();
    let props: Vec<(String, String)> = css
        .tokens()
        .iter()
        .map(|(ns, token, value)| (Theme::property(*ns, token), (*value).to_string()))
        .collect();
    let node = Theme::from_node(props.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    assert_eq!(
        node, css,
        "a node and a stylesheet must mean the same theme"
    );
}

#[test]
fn a_theme_round_trips_through_its_own_css() {
    let once = theme();
    let twice = Theme::parse(&once.to_css());
    assert_eq!(once, twice);
    // And serialising is a fixed point, or every save is a diff of noise.
    assert_eq!(once.to_css(), twice.to_css());
}

#[test]
fn setting_a_variable_changes_what_resolves() {
    let mut theme = theme();
    assert_eq!(theme.get(Namespace::Color, "page"), Some("#FFFFFF"));
    theme.set(Namespace::Color, "page", "#FAFAFA");
    assert_eq!(theme.get(Namespace::Color, "page"), Some("#FAFAFA"));
    // And it is in the file the next save writes.
    assert!(theme.to_css().contains("--color-page: #FAFAFA"));
}

#[test]
fn a_property_name_is_the_one_the_file_carries() {
    // The node key and the CSS declaration are the same string, so neither has
    // to be translated into the other.
    assert_eq!(Theme::property(Namespace::Color, "page"), "--color-page");
    assert_eq!(Theme::property(Namespace::Spacing, "4"), "--spacing-4");
}

#[test]
fn an_edited_class_list_serialises_in_canonical_order() {
    // `from_parts` did not sort, so a list built by an edit serialised in
    // whatever order the merge produced — different from the same list
    // re-parsed. `0004-tailwind-subset.md` says any other order "is rewritten
    // to canonical order on serialise", and a file whose class strings reorder
    // on every edit is a diff of noise.
    let theme = theme();
    let (list, _) = parse("bg-page dark:p-2", &theme);
    let once = resolved_list(&list, &Active::dark()).text();
    let (again, _) = parse(&once, &theme);
    assert_eq!(once, again.text(), "serialising must be a fixed point");
}

/// Breakpoints are min-width: at `lg`, every smaller one applies too (D-35).
#[test]
fn a_breakpoint_puts_everything_below_it_in_force() {
    let at = |breakpoint| Active {
        breakpoint,
        ..Active::light()
    };
    use doc::resolve::Breakpoint;

    let base = applied("bg-page md:bg-ink", &at(Breakpoint::Base));
    assert!(base.contains(&"bg-page".to_string()), "{base:?}");
    assert!(!base.iter().any(|c| c.contains("md:")), "{base:?}");

    let md = applied("bg-page md:bg-ink", &at(Breakpoint::Md));
    assert!(md.contains(&"bg-ink".to_string()), "{md:?}");
    assert!(!md.contains(&"bg-page".to_string()), "{md:?}");

    // `sm:` is in force at `md` too — min-width, not an exact match.
    let sm_at_md = applied("bg-page sm:bg-ink", &at(Breakpoint::Md));
    assert!(sm_at_md.contains(&"bg-ink".to_string()), "{sm_at_md:?}");
}

/// At `lg`, `md:` beats `sm:` wherever the author wrote them, because the
/// stylesheet Tailwind generates orders breakpoints ascending.
#[test]
fn the_wider_breakpoint_wins_regardless_of_author_order() {
    let lg = Active {
        breakpoint: doc::resolve::Breakpoint::Lg,
        ..Active::light()
    };
    let classes = applied("md:bg-ink sm:bg-page", &lg);
    assert!(classes.contains(&"bg-ink".to_string()), "{classes:?}");
    assert!(!classes.contains(&"bg-page".to_string()), "{classes:?}");
}

/// A width maps to the breakpoint its media query satisfies.
#[test]
fn a_width_falls_into_its_breakpoint() {
    use doc::resolve::Breakpoint;
    assert_eq!(Breakpoint::at_width(390.0), Breakpoint::Base);
    assert_eq!(Breakpoint::at_width(640.0), Breakpoint::Sm);
    assert_eq!(Breakpoint::at_width(768.0), Breakpoint::Md);
    assert_eq!(Breakpoint::at_width(1024.0), Breakpoint::Lg);
    assert_eq!(Breakpoint::at_width(1440.0), Breakpoint::Lg);
}

/// An interaction preview puts exactly its own family in force (D-36).
#[test]
fn a_state_preview_applies_its_own_variants_only() {
    use doc::resolve::Preview;
    let at = |state| Active {
        state,
        ..Active::light()
    };

    let rest = applied("bg-page hover:bg-ink", &at(Preview::Default));
    assert!(rest.contains(&"bg-page".to_string()), "{rest:?}");
    assert!(!rest.iter().any(|c| c.contains("hover:")), "{rest:?}");

    let hover = applied("bg-page hover:bg-ink", &at(Preview::Hover));
    assert!(hover.contains(&"bg-ink".to_string()), "{hover:?}");
    assert!(!hover.contains(&"bg-page".to_string()), "{hover:?}");

    // Hover does not leak into the other states.
    let disabled = applied("bg-page hover:bg-ink", &at(Preview::Disabled));
    assert!(disabled.contains(&"bg-page".to_string()), "{disabled:?}");

    // The focus family is one preview: a switcher cannot say how focus
    // arrived, so `focus` and `focus-visible` light together.
    let focus = applied("bg-page focus-visible:bg-ink", &at(Preview::Focus));
    assert!(focus.contains(&"bg-ink".to_string()), "{focus:?}");
}

/// A state composes with a breakpoint: `md:hover:` needs both in force.
#[test]
fn a_state_composes_with_a_breakpoint() {
    use doc::resolve::{Breakpoint, Preview};
    let both = Active {
        breakpoint: Breakpoint::Md,
        state: Preview::Hover,
        ..Active::light()
    };
    let only_hover = Active {
        state: Preview::Hover,
        ..Active::light()
    };

    let on = applied("bg-page md:hover:bg-ink", &both);
    assert!(on.contains(&"bg-ink".to_string()), "{on:?}");

    let off = applied("bg-page md:hover:bg-ink", &only_hover);
    assert!(off.contains(&"bg-page".to_string()), "{off:?}");
    assert!(!off.contains(&"bg-ink".to_string()), "{off:?}");
}
