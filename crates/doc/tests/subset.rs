//! One test per rule in `docs/specs/0004-tailwind-subset.md`.
//!
//! The spec's acceptance bar is that a reader can place any class string without
//! reading compiler source. These tests are the other direction: they pin the
//! compiler to the spec, so a row changed in one and not the other fails here.

use doc::{ClassList, Reject, Report, Theme, parse_classes};

// The same suite, on every target the crate claims. Shadowing `test` with
// `wasm_bindgen_test` is the documented idiom and means there is one suite rather
// than two that drift.
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

/// A theme with one token per namespace the tests touch. Deliberately small: the
/// subset is families and value forms, so a test theme is as valid as ours.
const THEME: &str = r"
@theme {
  --color-accent: #006FEE;
  --color-text: #ECEDEE;
  --color-text-dim: #A1A1AA;
  --color-bg: #141416;
  --spacing-4: 8px;
  --spacing-6: 16px;
  --radius-card: 8px;
  --text-ui: 11px;
  --text-title: 16px;
  --leading-ui: 14px;
  --font-weight-semibold: 600;
  --breakpoint-md: 768px;
  --container-rail: 240px;
  --shadow-card: 0 1px 2px #0003;
  --blur-panel: 12px;
  --ease-out: cubic-bezier(0, 0, 0.2, 1);
}
";

fn theme() -> Theme {
    Theme::parse(THEME)
}

fn parse(input: &str) -> (ClassList, Report) {
    parse_classes(input, &theme())
}

/// Every class a rejection test uses must land in `inert`, never be dropped
/// (D-055). Asserted here once so each test below can be one line.
fn rejected(input: &str) -> Reject {
    let (classes, report) = parse(input);
    assert_eq!(
        classes.inert(),
        [input],
        "a refused class must be preserved"
    );
    assert!(
        !report.is_authorable(),
        "a refused class must block authoring"
    );
    report.rejects().first().cloned().expect("a reject")
}

#[test]
fn accepts_a_plain_utility_set() {
    let (classes, report) = parse("flex flex-col gap-4 p-6 bg-bg text-ui");
    assert!(report.is_authorable());
    assert_eq!(classes.accepted().len(), 6);
    assert!(classes.inert().is_empty());
}

/// `mix-blend-*` takes the 16 CSS blend keywords plus Tailwind's
/// `plus-lighter`; `bg-blend-*` keeps the 16 alone, because
/// `background-blend-mode` has no `plus-lighter` value.
#[test]
fn mix_blend_accepts_plus_lighter_and_bg_blend_does_not() {
    assert!(parse("mix-blend-plus-lighter").1.is_authorable());
    assert!(
        parse("mix-blend-multiply mix-blend-screen")
            .1
            .is_authorable()
    );
    assert!(!parse("bg-blend-plus-lighter").1.is_authorable());
    assert!(!parse("mix-blend-plus-darker").1.is_authorable());
}

/// The svg recolour stems (0045): `fill-*` and `stroke-*` take a colour
/// token, an arbitrary colour, or the two keywords, and each is its own
/// conflict group, so the last write per stem wins and the two never fight
/// each other or `border-*`.
#[test]
fn fill_and_stroke_take_colours_and_last_wins() {
    assert!(parse("fill-accent stroke-text").1.is_authorable());
    assert!(parse("fill-[#17C964] stroke-[#0D99FF]").1.is_authorable());
    assert!(parse("fill-none stroke-current").1.is_authorable());
    assert!(!parse("fill-nonsense").1.is_authorable());

    let merged = doc::layout::apply(
        &parse("fill-accent stroke-text border-accent").0,
        &["fill-bg"],
        &theme(),
    );
    let text = merged.text();
    assert!(text.contains("fill-bg"), "{text}");
    assert!(!text.contains("fill-accent"), "one fill per node: {text}");
    assert!(
        text.contains("stroke-text") && text.contains("border-accent"),
        "stroke and border are separate groups: {text}",
    );
}

// --- gradients --------------------------------------------------------------

/// The three gradient shapes, in Tailwind v4's spellings: `bg-linear-to-*`
/// for a side or corner, `bg-linear-<angle>` for an explicit angle,
/// `bg-radial`, and `bg-conic` with or without a from-angle.
#[test]
fn gradient_kinds_parse_in_their_v4_spellings() {
    for class in [
        "bg-linear-to-r",
        "bg-linear-to-tl",
        "bg-linear-45",
        "-bg-linear-45",
        "bg-linear-[33deg]",
        "bg-radial",
        "bg-conic",
        "bg-conic-180",
        "-bg-conic-90",
        "bg-conic-[45deg]",
    ] {
        assert!(parse(class).1.is_authorable(), "{class}");
    }
}

#[test]
fn gradient_angles_refuse_what_is_not_an_angle() {
    // A keyword is not an angle; the to-side forms carry the keywords.
    assert!(matches!(
        rejected("bg-linear-up"),
        Reject::BadValue { .. } | Reject::UnknownToken { .. }
    ));
    assert!(!parse("bg-conic-soft").1.is_authorable());
    // `bg-linear-to-x` is not one of the eight sides and corners.
    assert!(!parse("bg-linear-to-x").1.is_authorable());
}

/// A positioned radial (`bg-radial-[at_50%_75%]`) is real Tailwind and
/// deliberately out: the subset's arbitrary values are literal lengths,
/// colours and numbers, and a gradient position is none of those. A parity
/// gap, recorded here rather than silently.
#[test]
fn a_positioned_radial_is_refused() {
    assert!(!parse("bg-radial-[at_50%_75%]").1.is_authorable());
}

/// Stop colours and stop positions, Tailwind v4's `from-<color>` and
/// `from-<percentage>` forms, on all three stops.
#[test]
fn gradient_stops_take_colours_and_percent_positions() {
    for class in [
        "from-accent",
        "via-text",
        "to-bg",
        "from-transparent",
        "from-0%",
        "from-10%",
        "via-30%",
        "via-50%",
        "to-90%",
        "to-100%",
        "from-[#0D99FF]",
    ] {
        assert!(parse(class).1.is_authorable(), "{class}");
    }
}

/// A stop position past the box is refused, not clamped: Tailwind accepts any
/// positive integer here, and the overflow forms are a recorded parity gap.
#[test]
fn stop_positions_past_100_percent_are_refused() {
    assert!(matches!(
        rejected("from-150%"),
        Reject::OutOfRange { max: 100, .. }
    ));
    assert!(!parse("via-101%").1.is_authorable());
    // And a malformed percentage is not a position at all.
    assert!(!parse("to-ten%").1.is_authorable());
}

/// One stem, two properties: a stop's position must never override its
/// colour on a merge, the way `text-ui text-accent` keeps both.
#[test]
fn a_stop_position_does_not_displace_its_colour() {
    let (classes, report) = parse("from-accent from-10% to-bg to-90%");
    assert!(report.is_authorable());
    assert_eq!(classes.accepted().len(), 4, "all four survive");
}

/// One background-image per node: the gradient kinds displace one another
/// on a merge, whatever their shape.
#[test]
fn gradient_kinds_share_one_merge_group() {
    let theme = theme();
    let base = parse("bg-linear-to-r").0;
    let over = parse("bg-radial").0;
    let merged = doc::conflict::merge_with(base.accepted(), over.accepted(), &theme);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].utility, "bg-radial");

    let over = parse("bg-conic-45").0;
    let merged = doc::conflict::merge_with(base.accepted(), over.accepted(), &theme);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].utility, "bg-conic-45");
}

// --- value forms ----------------------------------------------------------

#[test]
fn theme_reference_resolves() {
    assert!(parse("bg-accent").1.is_authorable());
}

/// "A reference to a name that is not in the theme is an error, not a fallback."
#[test]
fn unknown_token_errors_with_near_misses() {
    match rejected("bg-accnt") {
        Reject::UnknownToken { near, .. } => assert_eq!(near, ["accent"]),
        other => panic!("expected UnknownToken, got {other:?}"),
    }
}

#[test]
fn scale_step_out_of_range_errors() {
    assert!(matches!(
        rejected("grid-cols-13"),
        Reject::OutOfRange { max: 12, .. }
    ));
}

/// D-022: typing `17` into a numeric field must work.
#[test]
fn static_arbitrary_values_are_accepted() {
    for class in [
        "w-[213px]",
        "p-[17px]",
        "text-[13px]",
        "bg-[#0D99FF]",
        "rounded-[7px]",
        "gap-[18px]",
        "rotate-[7deg]",
        "duration-[220ms]",
        "basis-[40%]",
    ] {
        assert!(parse(class).1.is_authorable(), "{class} should be accepted");
    }
}

#[test]
fn fractions_are_accepted_on_sizing() {
    assert!(parse("w-1/2 basis-2/3").1.is_authorable());
}

// --- the arbitrary-value rule --------------------------------------------

#[test]
fn calc_over_mixed_units_is_refused() {
    assert!(matches!(
        rejected("w-[calc(100%-16px)]"),
        Reject::BadArbitrary { .. }
    ));
}

#[test]
fn clamp_min_max_are_refused() {
    for class in [
        "w-[clamp(200px,50%,400px)]",
        "w-[min(100%,400px)]",
        "w-[max(50%,200px)]",
    ] {
        assert!(
            matches!(rejected(class), Reject::BadArbitrary { .. }),
            "{class} should be refused"
        );
    }
}

#[test]
fn var_outside_theme_is_refused() {
    assert!(matches!(
        rejected("w-[var(--sidebar)]"),
        Reject::BadArbitrary { .. }
    ));
}

#[test]
fn env_and_attr_are_refused() {
    assert!(matches!(
        rejected("p-[env(safe-area-inset-top)]"),
        Reject::BadArbitrary { .. }
    ));
}

/// The most tempting hole: an arbitrary property is an arbitrary CSS declaration.
#[test]
fn arbitrary_property_is_refused() {
    assert!(matches!(
        rejected("[mask-type:luminance]"),
        Reject::BadArbitrary { .. }
    ));
}

#[test]
fn arbitrary_variant_is_refused() {
    assert!(matches!(
        rejected("[&>*]:mt-4"),
        Reject::BadArbitrary { .. }
    ));
}

#[test]
fn important_is_refused_both_spellings() {
    assert!(matches!(rejected("!p-4"), Reject::BadArbitrary { .. }));
    assert!(matches!(rejected("p-4!"), Reject::BadArbitrary { .. }));
}

#[test]
fn css_wide_keywords_are_refused() {
    assert!(matches!(
        rejected("w-[inherit]"),
        Reject::BadArbitrary { .. }
    ));
}

#[test]
fn print_units_are_refused() {
    assert!(matches!(rejected("p-[12pt]"), Reject::BadArbitrary { .. }));
}

// --- variants -------------------------------------------------------------

#[test]
fn accepted_variants_parse() {
    for class in [
        "md:p-6",
        "dark:bg-bg",
        "hover:bg-accent",
        "focus-visible:ring-accent",
        "disabled:opacity-40",
        "group-hover:text-text",
        "first:border-none",
        "data-[state=open]:bg-bg",
    ] {
        assert!(parse(class).1.is_authorable(), "{class} should be accepted");
    }
}

/// D-053's one casualty, and the reason it is refused rather than unknown.
#[test]
fn peer_is_out_of_scope_not_unknown() {
    match rejected("peer-checked:text-accent") {
        Reject::OutOfScope { decision, .. } => assert_eq!(decision, "D-053"),
        other => panic!("expected OutOfScope, got {other:?}"),
    }
}

/// D-034: rejected rather than dropped, and counted separately so a v2 revisit
/// can measure real usage.
#[test]
fn container_queries_are_counted_separately() {
    let reject = rejected("@md:flex");
    assert!(reject.counted_separately());
    assert!(matches!(
        reject,
        Reject::OutOfScope {
            decision: "D-034",
            ..
        }
    ));
}

#[test]
fn has_and_supports_are_refused() {
    assert!(matches!(
        rejected("has-[a]:underline"),
        Reject::OutOfScope { .. }
    ));
    assert!(matches!(
        rejected("supports-grid:grid"),
        Reject::OutOfScope { .. }
    ));
}

#[test]
fn a_colon_inside_brackets_is_not_a_variant_split() {
    let (classes, report) = parse("data-[state=open]:bg-accent");
    assert!(report.is_authorable());
    assert_eq!(classes.accepted()[0].variants.len(), 1);
}

// --- out of scope, with a reason -----------------------------------------

#[test]
fn child_combinator_utilities_are_out_of_scope() {
    for class in ["space-y-4", "space-x-2", "divide-y-2"] {
        assert!(
            matches!(rejected(class), Reject::OutOfScope { .. }),
            "{class} should be out of scope with a reason"
        );
    }
}

#[test]
fn grid_flow_dense_is_refused_by_d054() {
    assert!(matches!(
        rejected("grid-flow-dense"),
        Reject::OutOfScope {
            decision: "D-054",
            ..
        }
    ));
}

#[test]
fn unknown_utilities_are_unknown_not_out_of_scope() {
    assert!(matches!(
        rejected("backdrop-hue-rotate-15"),
        Reject::UnknownUtility { .. }
    ));
}

// --- the one permitted normalisation (D-055) ------------------------------

#[test]
fn v3_names_are_renamed_and_reported() {
    let (classes, report) = parse("bg-gradient-to-r flex-shrink-0");
    assert!(report.is_authorable(), "a renamed class is accepted");
    assert_eq!(report.renamed().len(), 2);
    assert_eq!(
        report.renamed()[0],
        ("bg-gradient-to-r".into(), "bg-linear-to-r")
    );
    assert!(classes.text().contains("bg-linear-to-r"));
}

// --- canonical serialisation ---------------------------------------------

/// Utilities serialise in the section order of the spec, whatever order they
/// arrived in. Without this, a file re-saved by a different code path shows up as
/// a diff nobody made.
#[test]
fn utilities_serialise_in_section_order() {
    let scrambled = parse("text-ui bg-accent p-4 absolute rounded-card").0;
    let ordered = parse("absolute p-4 bg-accent rounded-card text-ui").0;
    assert_eq!(scrambled.text(), ordered.text());
}

#[test]
fn variants_serialise_in_canonical_order() {
    let a = parse("focus-visible:group-hover:dark:md:bg-accent").0;
    let b = parse("md:dark:group-hover:focus-visible:bg-accent").0;
    assert_eq!(a.text(), b.text());
    assert!(a.text().starts_with("md:dark:group-hover:focus-visible:"));
}

/// Inert classes keep their written order and come last — they are bytes we are
/// holding for the user, not utilities we understand well enough to sort.
#[test]
fn inert_classes_are_preserved_in_order_and_last() {
    let (classes, _) = parse("backdrop-hue-rotate-15 p-4 [mask-type:luminance]");
    assert_eq!(
        classes.text(),
        "p-4 backdrop-hue-rotate-15 [mask-type:luminance]"
    );
}

// --- malformed input errors, never panics --------------------------------

#[test]
fn malformed_input_does_not_panic() {
    for input in [
        "",
        "   ",
        ":",
        "::",
        "p-",
        "-",
        "[",
        "]",
        "[[[",
        "p-[",
        "p-]",
        "md:",
        "md::p-4",
        "data-[state=open",
        "w-[]",
        "--",
        "p-4::hover",
    ] {
        let (classes, _) = parse(input);
        // The only contract is that it returns. Every token is either accepted or
        // preserved inert; nothing is dropped and nothing panics.
        assert_eq!(classes.len(), input.split_whitespace().count(), "{input:?}");
    }
}

/// `font-` is two families wearing one stem, the way `0004-tailwind-subset.md`
/// §3 tables it: a `--font-*` family, or a `--font-weight-*` weight (plus the
/// bare hundreds).
///
/// The code only checked the weight namespace, so `font-mono` was rejected in
/// any document — and D-30's family control had nothing it could write.
#[test]
fn font_resolves_family_and_weight() {
    let theme = doc::Theme::parse(
        r#"@theme {
            --font-sans: "Inter";
            --font-mono: "JetBrains Mono";
            --font-weight-medium: 500;
        }"#,
    );
    for ok in ["font-mono", "font-sans", "font-medium", "font-500"] {
        let (classes, rejected) = doc::class::parse(ok, &theme);
        assert_eq!(
            classes.accepted().len(),
            1,
            "`{ok}` must parse: {rejected:?}",
        );
    }
    let (_, rejected) = doc::class::parse("font-cursive", &theme);
    assert_eq!(
        rejected.rejects().len(),
        1,
        "an undeclared family is still refused"
    );
}

/// `text-` alignment keywords, which the same table lists.
#[test]
fn text_alignment_keywords_parse() {
    let theme = doc::Theme::parse("@theme { --color-ink: #111; }");
    for ok in ["text-left", "text-center", "text-right", "text-justify"] {
        let (classes, rejected) = doc::class::parse(ok, &theme);
        assert_eq!(
            classes.accepted().len(),
            1,
            "`{ok}` must parse: {rejected:?}",
        );
    }
}

/// `border-` wears two families on one stem (0043): a colour token, or a
/// uniform width as Tailwind's bare-integer pixels or an arbitrary length.
#[test]
fn border_accepts_colours_and_widths_and_refuses_nonsense() {
    for ok in [
        "border",
        "border-accent",
        "border-transparent",
        "border-2",
        "border-0",
        "border-[3px]",
        "border-[#17C964]",
    ] {
        let (_, report) = parse(ok);
        assert!(report.rejects().is_empty(), "{ok}: {:?}", report.rejects());
    }
    rejected("border-nonsense");
}

/// A border width write must not delete the colour beside it (0043): the
/// two halves of the stem are different conflict groups.
#[test]
fn border_width_and_colour_merge_independently() {
    let theme = theme();
    let (base, _) = parse("border-accent border-2");
    let (over, _) = parse("border-4");
    let merged = doc::conflict::merge_with(base.accepted(), over.accepted(), &theme);
    let text: Vec<&str> = merged.iter().map(|c| c.utility.as_str()).collect();
    assert!(text.contains(&"border-accent"), "{text:?}");
    assert!(text.contains(&"border-4"), "{text:?}");
    assert!(!text.contains(&"border-2"), "{text:?}");

    let (over, _) = parse("border-text");
    let merged = doc::conflict::merge_with(base.accepted(), over.accepted(), &theme);
    let text: Vec<&str> = merged.iter().map(|c| c.utility.as_str()).collect();
    assert!(
        text.contains(&"border-text") && text.contains(&"border-2"),
        "{text:?}"
    );
    assert!(!text.contains(&"border-accent"), "{text:?}");
}

/// The Effects editor's own writes: an arbitrary shadow list, per layer two
/// to four lengths then a literal colour, is in the subset; shapes that are
/// not a shadow are refused.
#[test]
fn arbitrary_shadow_lists_are_accepted_and_shapes_are_not() {
    for ok in [
        "shadow-[8px_12px_32px_-4px_rgb(0_0_0_/_0.55)]",
        "shadow-[0px_4px_24px_-1px_rgb(0_0_0_/_0.1),0px_2px_4px_-2px_rgb(0_0_0_/_0.1)]",
        "shadow-[0_2px_#11181C]",
        "inset-shadow-[0px_2px_4px_0px_rgb(0_0_0_/_0.05)]",
    ] {
        let (_, report) = parse(ok);
        assert!(report.rejects().is_empty(), "{ok}: {:?}", report.rejects());
    }
    rejected("shadow-[red_wine]");
    rejected("shadow-[1px]");
}

/// 0045's image fill: the one url() the subset carries is a reference into
/// the file's own assets/ directory. Anything else url-shaped stays out.
#[test]
fn an_asset_url_is_the_only_url() {
    let (classes, report) = parse("bg-[url(assets/3fa9c1.png)]");
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());
    assert_eq!(classes.accepted().len(), 1);

    assert!(matches!(
        rejected("bg-[url(https://example.com/x.png)]"),
        Reject::BadArbitrary { .. }
    ));
    assert!(matches!(
        rejected("bg-[url(assets/a.png),url(assets/b.png)]"),
        Reject::BadArbitrary { .. }
    ));
}

/// 0045's image fill controls: the five object-fit keywords, the nine
/// object-position keywords in Tailwind v4's spellings (corners vertical
/// first: `object-top-left`, never v3's `object-left-top`), and the two
/// repeat keywords.
#[test]
fn image_fit_position_and_repeat_keywords_parse() {
    for ok in [
        "object-contain",
        "object-cover",
        "object-fill",
        "object-none",
        "object-scale-down",
        "object-top",
        "object-right",
        "object-bottom",
        "object-left",
        "object-center",
        "object-top-left",
        "object-top-right",
        "object-bottom-left",
        "object-bottom-right",
        "bg-repeat",
        "bg-no-repeat",
    ] {
        let (classes, report) = parse(ok);
        assert!(report.rejects().is_empty(), "{ok}: {:?}", report.rejects());
        assert_eq!(classes.accepted().len(), 1, "{ok}");
    }
    assert!(matches!(
        rejected("object-left-top"),
        Reject::BadValue { .. }
    ));
}

/// 0045's text lists: style and position are separate conflict groups, so a
/// style write replaces the standing style and leaves the position alone.
#[test]
fn list_keywords_merge_as_two_groups() {
    let (classes, report) = parse("list-disc list-inside");
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());
    let text = doc::layout::apply(&classes, &["list-decimal"], &theme()).text();
    assert!(
        text.contains("list-decimal")
            && text.contains("list-inside")
            && !text.contains("list-disc"),
        "{text}",
    );
}

/// D-054: exactly one grid template is in the subset, in its exact spelling.
#[test]
fn the_one_auto_fit_grid_template_is_accepted() {
    let (classes, report) = parse("grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))]");
    assert!(report.is_authorable(), "{:?}", report.rejects());
    assert_eq!(classes.accepted().len(), 2);
}

/// Every other template shape is refused, and refused for being a template:
/// the rule names the one accepted form rather than complaining about units.
#[test]
fn every_other_grid_template_is_refused_loudly() {
    for class in [
        "grid-cols-[200px_1fr]",
        "grid-cols-[repeat(2,minmax(0,1fr))]",
        "grid-cols-[repeat(auto-fill,minmax(240px,1fr))]",
        "grid-cols-[repeat(auto-fit,minmax(240px,2fr))]",
        "grid-cols-[repeat(auto-fit,_minmax(240px,_1fr))]",
        "grid-rows-[repeat(auto-fit,minmax(240px,1fr))]",
        "grid-rows-[100px_auto]",
    ] {
        match rejected(class) {
            Reject::BadArbitrary { rule, .. } => assert!(
                rule.contains("repeat(auto-fit,minmax"),
                "{class} must be refused as a template, got rule: {rule}"
            ),
            other => panic!("{class}: expected BadArbitrary, got {other:?}"),
        }
    }
}
