//! The absolute-positioning and effects fixture: insets, shadows, blurs,
//! gradients, strokes, radii, and the honest drops.

mod support;

use import::figma::{Resources, map_file};
use support::{ABSOLUTE_EFFECTS, assert_all_classes_parse, assert_classes, by_name, prop};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn prepared() -> import::figma::Prepared {
    map_file(ABSOLUTE_EFFECTS, &Resources::default(), None).expect("the fixture maps")
}

#[test]
fn the_report_accounts_for_every_node_and_every_drop() {
    let prepared = prepared();
    let report = &prepared.report;
    // 13 nodes arrive, 12 of them absolutely positioned (one entry each).
    assert_eq!(report.mapped(), 25, "{:#?}", report.entries);
    // The third drop shadow, the fill alpha, one gradient stop and its
    // alpha, the outside stroke align, the rotation, the mask, the sticky,
    // and the covered second fill.
    assert_eq!(report.dropped(), 9, "{:#?}", report.entries);
    assert_eq!(report.normalised(), 0);
    assert_eq!(report.inert(), 0);
    assert_eq!(report.entries.len(), 34);
    assert_all_classes_parse(&prepared);
}

#[test]
fn absolute_children_carry_insets_and_their_box() {
    let prepared = prepared();
    let card = by_name(&prepared, "Card");
    assert_classes(
        card,
        &[
            "absolute",
            "left-[40px]",
            "top-[40px]",
            "w-[200px]",
            "h-[120px]",
            "rounded-tl-[8px]",
            "rounded-tr-[8px]",
            "bg-[#2563EB]",
            "shadow-[0px_4px_6px_-1px_rgb(0_0_0_/_0.1),0px_2px_4px_-2px_rgb(0_0_0_/_0.1)]",
            "inset-shadow-[0px_2px_4px_0px_rgb(0_0_0_/_0.05)]",
        ],
    );
}

#[test]
fn blurs_map_to_both_families() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Glass"),
        &[
            "absolute",
            "left-[280px]",
            "top-[40px]",
            "w-[200px]",
            "h-[120px]",
            "bg-[#FFFFFF]",
            "blur-[2px]",
            "backdrop-blur-[12px]",
        ],
    );
}

#[test]
fn gradients_arrive_in_all_three_shapes() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Sunset"),
        &[
            "absolute",
            "left-[40px]",
            "top-[200px]",
            "w-[200px]",
            "h-[120px]",
            "bg-linear-[135deg]",
            "from-[#FF0000]",
            "via-[#0000FF]",
            "via-60%",
            "to-[#FFFFFF]",
        ],
    );
    assert_classes(
        by_name(&prepared, "Halo"),
        &[
            "absolute",
            "left-[280px]",
            "top-[200px]",
            "w-[100px]",
            "h-[100px]",
            "bg-radial",
            "from-[#FFFFFF]",
            "to-[#000000]",
        ],
    );
    assert_classes(
        by_name(&prepared, "Swirl"),
        &[
            "absolute",
            "left-[400px]",
            "top-[200px]",
            "w-[100px]",
            "h-[100px]",
            "bg-conic-90",
            "from-[#FFCC33]",
            "to-[#CC33FF]",
        ],
    );
}

#[test]
fn strokes_map_to_the_border_family() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Outline"),
        &[
            "absolute",
            "left-[520px]",
            "top-[200px]",
            "w-[60px]",
            "h-[60px]",
            "border-2",
            "border-[#11181C]",
            "border-dashed",
        ],
    );
    assert_classes(
        by_name(&prepared, "Sides"),
        &[
            "absolute",
            "left-[40px]",
            "top-[340px]",
            "w-[100px]",
            "h-[40px]",
            "border-t-1",
            "border-b-3",
            "border-[#000000]",
        ],
    );
}

#[test]
fn an_ellipse_is_a_fully_rounded_box() {
    let prepared = prepared();
    assert_classes(
        by_name(&prepared, "Dot"),
        &[
            "absolute",
            "left-[520px]",
            "top-[40px]",
            "w-[40px]",
            "h-[40px]",
            "bg-[#17C964]",
            "rounded-full",
        ],
    );
}

#[test]
fn visibility_and_opacity_arrive_and_the_mask_does_not() {
    let prepared = prepared();
    let ghost = support::classes(by_name(&prepared, "Ghost"));
    assert!(ghost.contains(&"hidden".to_owned()), "{ghost:?}");
    let faded = support::classes(by_name(&prepared, "Faded"));
    assert!(faded.contains(&"opacity-35".to_owned()), "{faded:?}");
    // The covered fill loses to the topmost one.
    let layered = by_name(&prepared, "Layered");
    assert!(support::classes(layered).contains(&"bg-[#0000FF]".to_owned()));
    // The mask and the sticky never arrive as nodes.
    let stage = by_name(&prepared, "Stage");
    assert_eq!(stage.children.len(), 12);
    assert!(
        prop(stage, "class")
            .unwrap_or_default()
            .contains("overflow-hidden")
    );
}

#[test]
fn a_second_import_is_byte_identical() {
    assert_eq!(prepared(), prepared());
}

#[test]
fn auto_layout_conversion_refuses_stage_and_keeps_insets() {
    let prepared = import::figma::map_file_with(
        ABSOLUTE_EFFECTS,
        &Resources::default(),
        None,
        import::figma::Options {
            convert_auto_layout: true,
        },
    )
    .expect("the fixture maps");
    let card = by_name(&prepared, "Card");
    assert!(
        support::classes(card).contains(&"absolute".to_owned()),
        "{:?}",
        support::classes(card)
    );
    assert!(prepared.report.entries.iter().any(|entry| {
        entry.node == "2:1"
            && entry.item == "auto-layout conversion"
            && matches!(
                entry.disposition,
                import::report::Disposition::Dropped { .. }
            )
    }));
    assert_all_classes_parse(&prepared);
}
