//! Auto Layout: the class string read as a layout, and written back.
//!
//! `0034-auto-layout.md` is normative. These run on every target the crate
//! claims, because a layout that resolved differently in a Worker than on the
//! desktop would be the three-target rule failing silently.

#![cfg(test)]

use doc::class::parse;
use doc::layout::{Align, Axis, Dim, Justify, Layout, Sizing, Wrap, apply, spacing_utility};
use doc::theme::Theme;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A document theme. Tailwind's own spacing scale rather than the editor's —
/// artwork does not follow the app theme, so a *document* carries its own.
fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --spacing-0: 0px;
  --spacing-1: 4px;
  --spacing-2: 8px;
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-5: 20px;
  --spacing-6: 24px;
  --spacing-8: 32px;
  --spacing-64: 256px;
}
",
    )
}

fn read(input: &str) -> Layout {
    let theme = theme();
    let (list, report) = parse(input, &theme);
    assert!(
        report.rejects().is_empty(),
        "the fixture must be in the subset: {input} -> {:?}",
        report.rejects()
    );
    Layout::read(&list, Axis::Row, &theme)
}

#[test]
fn a_bare_flex_frame_takes_css_defaults_not_figmas() {
    let layout = read("flex");
    assert!(layout.flex);
    assert_eq!(layout.axis, Axis::Row);
    assert_eq!(layout.wrap, Wrap::None);
    assert_eq!(layout.gap, (0.0, 0.0));
    assert_eq!(layout.padding, [0.0; 4]);
    // CSS's default is stretch. Inventing a friendlier one here would make the
    // canvas disagree with the browser.
    assert_eq!(layout.align, Align::Stretch);
    assert_eq!(layout.justify, Justify::Start);
    assert_eq!(layout.width, Sizing::Hug);
}

#[test]
fn a_frame_without_flex_is_not_a_flex_container() {
    assert!(!read("p-4").flex);
}

#[test]
fn direction_gap_padding_and_alignment_all_read() {
    let layout = read("flex flex-col gap-4 p-6 items-center justify-between");
    assert_eq!(layout.axis, Axis::Column);
    assert_eq!(layout.gap, (16.0, 16.0));
    assert_eq!(layout.padding, [24.0; 4]);
    assert_eq!(layout.align, Align::Center);
    assert_eq!(layout.justify, Justify::Between);
}

#[test]
fn per_side_padding_overrides_the_shorthand_in_written_order() {
    // `p-4 pt-6` is 24 on top and 16 elsewhere — the directional wins because
    // it comes after, which is exactly what the browser does.
    let layout = read("flex p-4 pt-6");
    assert_eq!(layout.padding, [24.0, 16.0, 16.0, 16.0]);
}

#[test]
fn an_axis_pair_sets_two_sides_each() {
    let layout = read("flex px-6 py-2");
    assert_eq!(layout.padding, [8.0, 24.0, 8.0, 24.0]);
    let gaps = read("flex gap-x-4 gap-y-2");
    assert_eq!(gaps.gap, (16.0, 8.0));
}

#[test]
fn an_arbitrary_length_resolves_without_a_token() {
    assert_eq!(read("flex gap-[13px]").gap, (13.0, 13.0));
    assert_eq!(read("flex p-[1.5rem]").padding, [24.0; 4]);
}

#[test]
fn sizing_reads_figmas_three_modes() {
    assert_eq!(read("flex w-fit").width, Sizing::Hug);
    assert_eq!(read("flex w-full").width, Sizing::Fill);
    assert_eq!(read("flex w-64").width, Sizing::Fixed(256.0));
    assert_eq!(read("flex h-[40px]").height, Sizing::Fixed(40.0));
}

#[test]
fn a_variant_describes_a_state_and_not_the_base_layout() {
    // `md:flex-col` is a different breakpoint's answer. Folding it into the
    // base would show the designer a layout that no viewport produces.
    let layout = read("flex flex-row md:flex-col");
    assert_eq!(layout.axis, Axis::Row);
}

#[test]
fn an_inert_class_carries_no_layout() {
    // Outside the subset, preserved but not applied (D-055). We do not know
    // what it sets, so guessing would be worse than ignoring.
    let theme = theme();
    let (list, _) = parse("flex supports-[display:grid]:gap-4", &theme);
    assert_eq!(Layout::read(&list, Axis::Row, &theme).gap, (0.0, 0.0));
}

#[test]
fn fill_spells_itself_by_the_parents_axis() {
    // Along the parent's main axis it grows; across it, it stretches.
    assert_eq!(Layout::fill_utility(Dim::Width, Axis::Row), "flex-1");
    assert_eq!(Layout::fill_utility(Dim::Height, Axis::Row), "h-full");
    assert_eq!(Layout::fill_utility(Dim::Width, Axis::Column), "w-full");
    assert_eq!(Layout::fill_utility(Dim::Height, Axis::Column), "flex-1");
}

#[test]
fn a_write_prefers_a_theme_token_over_an_arbitrary_value() {
    let theme = theme();
    // A file full of `p-[16px]` is a file ignoring its own design system.
    assert_eq!(spacing_utility("p", 16.0, &theme), "p-4");
    assert_eq!(spacing_utility("gap", 8.0, &theme), "gap-2");
    // And falls back rather than rounding to the nearest token, which would
    // silently move the design.
    assert_eq!(spacing_utility("p", 13.0, &theme), "p-[13px]");
}

#[test]
fn setting_a_gap_replaces_the_old_one_rather_than_appending() {
    let theme = theme();
    let (list, _) = parse("flex gap-4 p-6", &theme);
    let next = apply(&list, &["gap-6"], &theme);
    let text = next.text();
    assert!(text.contains("gap-6"), "{text}");
    assert!(!text.contains("gap-4"), "the old gap must be gone: {text}");
    // And a utility in a different conflict group is untouched.
    assert!(text.contains("p-6"), "{text}");
}

#[test]
fn setting_a_direction_replaces_the_old_direction() {
    let theme = theme();
    let (list, _) = parse("flex flex-col gap-4", &theme);
    let next = apply(&list, &[Axis::Row.utility()], &theme);
    let text = next.text();
    assert!(text.contains("flex-row"), "{text}");
    assert!(!text.contains("flex-col"), "{text}");
}

#[test]
fn a_write_carries_inert_classes_through_untouched() {
    let theme = theme();
    let (list, _) = parse("flex gap-4 supports-[display:grid]:gap-4", &theme);
    let next = apply(&list, &["gap-6"], &theme);
    assert_eq!(next.inert(), list.inert(), "D-055: inert is preserved");
}

#[test]
fn reading_a_written_layout_gives_back_what_was_written() {
    // The round trip that matters to the inspector: set a value, read it back,
    // get the same number. Without this the panel could show one thing and the
    // file carry another, which is the defect class the document model exists
    // to remove.
    let theme = theme();
    let (list, _) = parse("flex", &theme);
    for value in [0.0_f32, 8.0, 16.0, 13.0, 24.0] {
        let utility = spacing_utility("gap", value, &theme);
        let next = apply(&list, &[utility.as_str()], &theme);
        assert_eq!(
            Layout::read(&next, Axis::Row, &theme).gap,
            (value, value),
            "gap {value} wrote {utility}"
        );
    }
}

#[test]
fn position_and_child_overrides_read_out_of_the_classes() {
    let l = read("absolute left-4 top-2 -bottom-1 right-auto");
    assert!(l.absolute);
    assert_eq!(l.inset, [Some(8.0), None, Some(-4.0), Some(16.0)]);

    let l = read("relative left-4");
    assert!(!l.absolute, "relative keeps the node in flow");
    assert_eq!(l.inset[3], Some(16.0), "but the inset is still remembered");

    let l = read("inset-x-2 inset-y-4");
    assert_eq!(l.inset, [Some(16.0), Some(8.0), Some(16.0), Some(8.0)]);

    let l = read("min-w-2 max-w-4 min-h-1 max-h-2");
    assert_eq!((l.min_width, l.max_width), (Some(8.0), Some(16.0)));
    assert_eq!((l.min_height, l.max_height), (Some(4.0), Some(8.0)));

    let l = read("self-end grow-0 order-2");
    assert_eq!(l.align_self, Some(doc::layout::Align::End));
    assert_eq!(l.grow, Some(false));
    assert_eq!(l.order, Some(2));

    let l = read("self-auto grow order-first");
    assert_eq!(l.align_self, None);
    assert_eq!(l.grow, Some(true));
    assert_eq!(l.order, Some(-9999));
}

#[test]
fn a_grid_container_reads_its_tracks_out_of_the_classes() {
    use doc::layout::{GridTracks, Place};
    let l = read("grid grid-cols-3 grid-rows-2 gap-4");
    assert!(l.grid);
    assert!(!l.flex);
    assert_eq!(l.grid_cols, Some(GridTracks::Count(3)));
    assert_eq!(l.grid_rows, Some(GridTracks::Count(2)));
    assert_eq!(l.gap, (16.0, 16.0), "gap is the same field flex uses");

    let l = read("grid grid-cols-none");
    assert_eq!(l.grid_cols, None, "none is the absence of explicit tracks");

    let l = read("grid place-items-center place-content-end");
    assert_eq!(l.place_items, Some(Place::Center));
    assert_eq!(l.place_content, Some(Place::End));
}

#[test]
fn the_one_auto_fit_template_reads_as_its_minimum() {
    use doc::layout::GridTracks;
    let l = read("grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))]");
    assert_eq!(l.grid_cols, Some(GridTracks::AutoFit(240.0)));
}

#[test]
fn a_grid_child_reads_span_lines_and_place_self() {
    use doc::layout::{Place, Span};
    let l = read("col-span-2 row-span-full place-self-stretch");
    assert_eq!(l.col_span, Some(Span::Count(2)));
    assert_eq!(l.row_span, Some(Span::Full));
    assert_eq!(l.place_self, Some(Place::Stretch));

    let l = read("col-start-2 col-end-4 row-start-1 row-end-3");
    assert_eq!((l.col_start, l.col_end), (Some(2), Some(4)));
    assert_eq!((l.row_start, l.row_end), (Some(1), Some(3)));

    let l = read("col-start-auto row-end-auto");
    assert_eq!(l.col_start, None, "auto is the absence of a line");
    assert_eq!(l.row_end, None);
}
