//! The auto-layout fixture: direction, gap, padding, sizing modes, wrap.

mod support;

use import::figma::{Resources, map_file};
use support::{AUTO_LAYOUT, assert_all_classes_parse, assert_classes, by_name, prop};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn prepared() -> import::figma::Prepared {
    map_file(AUTO_LAYOUT, &Resources::default(), None).expect("the fixture maps")
}

#[test]
fn the_report_accounts_for_every_node_exactly() {
    let prepared = prepared();
    let report = &prepared.report;
    assert_eq!(report.mapped(), 12, "{:#?}", report.entries);
    assert_eq!(report.dropped(), 0, "{:#?}", report.entries);
    assert_eq!(report.normalised(), 0);
    assert_eq!(report.inert(), 0);
    assert_eq!(report.entries.len(), 12);
    assert!(report.token_conflicts.is_empty());
}

#[test]
fn the_page_arrives_with_its_name_and_one_frame() {
    let prepared = prepared();
    assert_eq!(prepared.name, "Auto layout");
    assert_eq!(prepared.pages.len(), 1);
    assert_eq!(prepared.pages[0].name, "Screens");
    assert_eq!(prepared.pages[0].frames.len(), 1);
    assert!(prepared.components.is_empty());
    assert_all_classes_parse(&prepared);
}

#[test]
fn an_auto_layout_frame_becomes_flex_with_gap_padding_and_alignment() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Home"),
        &[
            "w-[375px]",
            "h-[812px]",
            "flex",
            "flex-col",
            "gap-[16px]",
            "px-[24px]",
            "py-[32px]",
            "items-start",
            "bg-[#FFFFFF]",
            "overflow-hidden",
        ],
    );
    assert_classes(
        by_name(&prepared, "Badge"),
        &[
            "w-fit",
            "h-fit",
            "flex",
            "flex-row",
            "gap-[4px]",
            "px-[12px]",
            "py-[6px]",
            "items-center",
            "rounded-[16px]",
            "bg-[#006FEE]",
        ],
    );
}

#[test]
fn sizing_modes_spell_hug_fill_and_fixed() {
    let prepared = prepared();
    // FILL across a vertical parent is the explicit width; HUG is fit.
    assert_classes(
        by_name(&prepared, "Header"),
        &[
            "w-full",
            "h-fit",
            "flex",
            "flex-row",
            "justify-between",
            "items-center",
        ],
    );
    // layoutGrow along a horizontal parent is flex-1.
    assert_classes(by_name(&prepared, "Stretch"), &["flex-1", "h-[90px]"]);
    assert_classes(
        by_name(&prepared, "Tile"),
        &["w-[100px]", "h-[90px]", "rounded-[8px]", "bg-[#D9D9D9]"],
    );
}

#[test]
fn a_wrapping_row_carries_both_gaps() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Gallery"),
        &[
            "w-full",
            "h-[200px]",
            "flex",
            "flex-row",
            "flex-wrap",
            "gap-x-[12px]",
            "gap-y-[20px]",
            "items-start",
        ],
    );
}

#[test]
fn text_arrives_with_the_section_ten_classes_and_its_words() {
    let prepared = prepared();
    let title = by_name(&prepared, "Title");
    assert_eq!(prop(title, "tag"), Some("#text"));
    assert_eq!(prop(title, "text"), Some("Inventive quartz"));
    assert_classes(
        title,
        &[
            "w-fit",
            "h-fit",
            "font-inter",
            "font-600",
            "text-[20px]",
            "leading-[28px]",
            "tracking-[-0.4px]",
            "text-[#11181C]",
        ],
    );
    let count = by_name(&prepared, "Count");
    assert_classes(
        count,
        &[
            "w-fit",
            "h-fit",
            "font-inter",
            "font-500",
            "text-[13px]",
            "text-center",
            "text-[#FFFFFF]",
        ],
    );
    // The family token carries the real family name.
    assert_eq!(
        prepared.tokens,
        [("--font-inter".to_owned(), "\"Inter\"".to_owned())],
    );
}

#[test]
fn a_second_import_is_byte_identical() {
    assert_eq!(prepared(), prepared());
}

#[test]
fn the_prepared_import_survives_its_wire_format() {
    let prepared = prepared();
    let wire = serde_json::to_string(&prepared).expect("serialises");
    let back: import::figma::Prepared = serde_json::from_str(&wire).expect("parses");
    assert_eq!(back, prepared);
}
