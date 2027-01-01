//! The components fixture: sets onto the variant matrix, instances as
//! leaves, overrides and library components detached with reasons, and
//! variables as theme tokens.

mod support;

use import::figma::{Resources, map_file};
use support::{COMPONENTS, VARIABLES, assert_all_classes_parse, assert_classes, by_name, prop};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn prepared() -> import::figma::Prepared {
    map_file(COMPONENTS, &Resources::default(), Some(VARIABLES)).expect("the fixture maps")
}

#[test]
fn the_report_accounts_for_the_matrix_the_drops_and_the_modes() {
    let prepared = prepared();
    let report = &prepared.report;
    assert_eq!(report.mapped(), 27, "{:#?}", report.entries);
    // The multi-axis Chip set, the dark mode, the string variable, the
    // overridden instance and the library instance.
    assert_eq!(report.dropped(), 5, "{:#?}", report.entries);
    assert_eq!(report.normalised(), 0);
    assert_eq!(report.entries.len(), 32);
    assert_all_classes_parse(&prepared);
}

#[test]
fn a_single_axis_set_becomes_the_variant_matrix() {
    let prepared = prepared();
    let button = prepared
        .components
        .iter()
        .find(|c| c.name == "Button")
        .expect("Button registered");
    // The definition is a real frame file: our own parser accepts it, the
    // axis is a declared variant prop, and the table carries both values.
    let tree = doc::jsx::parse_frame(&button.source, "Button").expect("parses");
    let prop = tree.props.get("variant").expect("the axis is declared");
    assert_eq!(
        prop.ty,
        doc::jsx::PropType::Variant {
            values: vec!["Primary".into(), "Ghost".into()]
        },
    );
    assert_eq!(prop.default.as_deref(), Some("\"Primary\""));
    let table = tree.cva.get("styles").expect("the cva table");
    let axis = table.variants.get("variant").expect("the axis");
    assert_eq!(
        axis.get("Primary").map(String::as_str),
        Some("bg-[#006FEE]")
    );
    assert_eq!(
        axis.get("Ghost").map(String::as_str),
        Some("border border-[#006FEE]"),
    );
    assert!(table.base.contains("rounded-[8px]"), "{}", table.base);
    assert!(table.base.contains("flex"), "{}", table.base);
}

#[test]
fn every_definition_registers_under_its_own_name() {
    let prepared = prepared();
    let mut names: Vec<&str> = prepared
        .components
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Button", "Card", "Chip"]);
    for component in &prepared.components {
        assert!(
            doc::jsx::parse_frame(&component.source, &component.name).is_ok(),
            "{} does not parse:\n{}",
            component.name,
            component.source,
        );
    }
}

#[test]
fn a_clean_instance_is_a_leaf_with_its_variant_choice() {
    let prepared = prepared();
    let page = &prepared.pages[0];
    // Home holds the instances; find the ghost button leaf.
    let home = by_name(&prepared, "Home");
    let ghost = home
        .children
        .iter()
        .find(|child| prop(child, "tag") == Some("Button"))
        .expect("a Button leaf");
    assert_eq!(prop(ghost, "prop:variant"), Some("\"Ghost\""));
    assert!(ghost.children.is_empty(), "an instance is a leaf");
    assert_classes(
        ghost,
        &[
            "absolute",
            "left-[24px]",
            "top-[24px]",
            "w-[120px]",
            "h-[40px]",
        ],
    );
    // The card instance is a leaf too, with no variant props.
    let card = home
        .children
        .iter()
        .find(|child| prop(child, "tag") == Some("Card"))
        .expect("a Card leaf");
    assert!(card.children.is_empty());
    assert!(prop(card, "prop:variant").is_none());
    let _ = page;
}

#[test]
fn an_overridden_instance_arrives_detached_with_its_words() {
    let prepared = prepared();
    let home = by_name(&prepared, "Home");
    // The overridden button is a plain frame again: a div with the label.
    let detached = home
        .children
        .iter()
        .find(|child| {
            prop(child, "tag") == Some("div")
                && child
                    .children
                    .first()
                    .is_some_and(|label| prop(label, "text") == Some("Get started"))
        })
        .expect("the detached button");
    assert!(support::classes(detached).contains(&"bg-[#006FEE]".to_owned()));
    // The library instance detached too, keeping its own paint.
    let avatar = by_name(&prepared, "Avatar");
    assert_eq!(prop(avatar, "tag"), Some("div"));
    assert!(support::classes(avatar).contains(&"rounded-[20px]".to_owned()));
}

#[test]
fn variables_land_as_tokens_and_bound_fields_reference_them() {
    let prepared = prepared();
    assert!(
        prepared
            .tokens
            .contains(&("--color-brand-blue".to_owned(), "#0D99FF".to_owned())),
        "{:?}",
        prepared.tokens,
    );
    assert!(
        prepared
            .tokens
            .contains(&("--spacing-space-large".to_owned(), "24px".to_owned())),
        "{:?}",
        prepared.tokens,
    );
    let tokens_frame = by_name(&prepared, "Tokens");
    assert!(
        support::classes(tokens_frame).contains(&"gap-space-large".to_owned()),
        "{:?}",
        support::classes(tokens_frame),
    );
    let swatch = by_name(&prepared, "Swatch");
    assert!(
        support::classes(swatch).contains(&"bg-brand-blue".to_owned()),
        "{:?}",
        support::classes(swatch),
    );
}

#[test]
fn a_second_import_is_byte_identical() {
    assert_eq!(prepared(), prepared());
}

#[test]
fn auto_layout_conversion_turns_home_into_a_column() {
    let prepared = import::figma::map_file_with(
        COMPONENTS,
        &Resources::default(),
        Some(VARIABLES),
        import::figma::Options {
            convert_auto_layout: true,
        },
    )
    .expect("the fixture maps");
    let home = by_name(&prepared, "Home");
    let home_classes = support::classes(home);
    assert!(
        home_classes.contains(&"flex".to_owned()),
        "{home_classes:?}"
    );
    assert!(
        home_classes.contains(&"flex-col".to_owned()),
        "{home_classes:?}"
    );
    assert!(
        home_classes.contains(&"gap-[20px]".to_owned()),
        "{home_classes:?}"
    );
    for child in &home.children {
        assert!(
            !support::classes(child).contains(&"absolute".to_owned()),
            "{:?}",
            support::classes(child)
        );
    }
    assert!(prepared.report.normalised() >= 1);
    assert_all_classes_parse(&prepared);
}
