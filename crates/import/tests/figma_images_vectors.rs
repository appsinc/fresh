//! The images and vectors fixture: image fills (`bg-cover`, `bg-repeat`,
//! missing ref), rendered SVG vector, placeholder vector, `LINE`,
//! `BOOLEAN_OPERATION`, and named fill styles (`S:1`, `S:2`).

mod support;

use import::figma::{Image, Outcome, import_file};
use import::report::Disposition;
use support::{FixtureApi, IMAGES_VECTORS, assert_all_classes_parse, by_name, classes, prop};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const HERO_BYTES: &[u8] = b"fake-hero-png-bytes";
const TILE_BYTES: &[u8] = b"fake-tile-png-bytes";
const LOGO_SVG: &str =
    r#"<svg width="24" height="24" viewBox="0 0 24 24"><path d="M2 2h20v20H2z"/></svg>"#;

fn imported() -> Outcome {
    let mut api = FixtureApi {
        file_json: IMAGES_VECTORS.to_owned(),
        images: vec![
            Image {
                reference: "imgref-hero".to_owned(),
                bytes: HERO_BYTES.to_vec(),
                content_type: "image/png".to_owned(),
            },
            Image {
                reference: "imgref-tile".to_owned(),
                bytes: TILE_BYTES.to_vec(),
                content_type: "image/png".to_owned(),
            },
        ],
        svgs: vec![("4:5".to_owned(), LOGO_SVG.to_owned())],
        variables: None,
    };
    import_file(&mut api, "assets-key").expect("the fixture imports")
}

#[test]
fn the_report_accounts_for_every_node_image_and_vector_exactly() {
    let outcome = imported();
    let report = &outcome.prepared.report;
    // Mapped: Shots (FRAME), Photo (absolute + RECTANGLE), Pattern (absolute +
    // RECTANGLE), Missing (absolute + RECTANGLE), Logo (absolute + VECTOR as
    // rendered svg), Badge shape (absolute), Divider (absolute), Caption
    // (absolute + TEXT), Plate (absolute + RECTANGLE).
    assert_eq!(report.mapped(), 15, "{:#?}", report.entries);
    // Dropped: missing image ref `imgref-gone`, Badge shape placeholder,
    // Divider placeholder.
    assert_eq!(report.dropped(), 3, "{:#?}", report.entries);
    assert_eq!(report.normalised(), 0);
    assert_eq!(report.inert(), 0);
    assert_eq!(report.entries.len(), 18);
    assert!(report.token_conflicts.is_empty());
    assert_all_classes_parse(&outcome.prepared);
}

#[test]
fn image_fills_map_cover_repeat_and_report_missing_ref() {
    let outcome = imported();
    assert_eq!(outcome.assets.len(), 2);

    let hero_name = doc::assets::name_for(HERO_BYTES, "image/png").expect("hero name");
    let tile_name = doc::assets::name_for(TILE_BYTES, "image/png").expect("tile name");

    let photo_classes = classes(by_name(&outcome.prepared, "Photo"));
    assert!(
        photo_classes.contains(&doc::assets::class_for(&hero_name)),
        "{photo_classes:?}"
    );
    assert!(
        photo_classes.contains(&"bg-cover".to_owned()),
        "{photo_classes:?}"
    );
    assert!(
        photo_classes.contains(&"rounded-[12px]".to_owned()),
        "{photo_classes:?}"
    );

    let pattern_classes = classes(by_name(&outcome.prepared, "Pattern"));
    assert!(
        pattern_classes.contains(&doc::assets::class_for(&tile_name)),
        "{pattern_classes:?}"
    );
    assert!(
        pattern_classes.contains(&"bg-repeat".to_owned()),
        "{pattern_classes:?}"
    );

    assert!(outcome.prepared.report.entries.iter().any(|entry| {
        entry.node == "4:4"
            && entry.item == "image imgref-gone"
            && matches!(entry.disposition, Disposition::Dropped { .. })
    }));
}

#[test]
fn vectors_land_as_rendered_svg_or_labelled_placeholders() {
    let outcome = imported();

    let logo = by_name(&outcome.prepared, "Logo");
    assert_eq!(prop(logo, "tag"), Some("svg"), "{:?}", logo.props);
    assert!(
        outcome.prepared.report.entries.iter().any(|entry| {
            entry.node == "4:5"
                && entry.item == "VECTOR as rendered svg"
                && matches!(entry.disposition, Disposition::Mapped)
        }),
        "{:#?}",
        outcome.prepared.report.entries
    );

    let badge = by_name(&outcome.prepared, "Badge shape (vector placeholder)");
    let badge_classes = classes(badge);
    assert!(
        badge_classes.contains(&"border".to_owned()),
        "{badge_classes:?}"
    );
    assert!(
        badge_classes.contains(&"border-dashed".to_owned()),
        "{badge_classes:?}"
    );
    assert!(outcome.prepared.report.entries.iter().any(|entry| {
        entry.node == "4:6"
            && entry.item == "BOOLEAN_OPERATION"
            && matches!(entry.disposition, Disposition::Dropped { .. })
    }));

    let divider = by_name(&outcome.prepared, "Divider (vector placeholder)");
    let divider_classes = classes(divider);
    assert!(
        divider_classes.contains(&"border".to_owned()),
        "{divider_classes:?}"
    );
    assert!(
        divider_classes.contains(&"border-dashed".to_owned()),
        "{divider_classes:?}"
    );
    assert!(outcome.prepared.report.entries.iter().any(|entry| {
        entry.node == "4:7"
            && entry.item == "LINE"
            && matches!(entry.disposition, Disposition::Dropped { .. })
    }));
}

#[test]
fn named_fill_styles_emit_theme_tokens_and_token_classes() {
    let outcome = imported();
    let prepared = &outcome.prepared;
    assert!(
        prepared
            .tokens
            .iter()
            .any(|(k, _)| k == "--color-text-primary"),
        "{:?}",
        prepared.tokens
    );
    assert!(
        prepared
            .tokens
            .iter()
            .any(|(k, _)| k == "--color-brand-surface"),
        "{:?}",
        prepared.tokens
    );
    assert!(classes(by_name(prepared, "Caption")).contains(&"text-text-primary".to_owned()));
    assert!(classes(by_name(prepared, "Plate")).contains(&"bg-brand-surface".to_owned()));
}

#[test]
fn the_prepared_import_round_trips_and_is_idempotent() {
    let first = imported();
    let second = imported();
    assert_eq!(first, second);

    let wire = serde_json::to_string(&first.prepared).expect("serialises");
    let back: import::figma::Prepared = serde_json::from_str(&wire).expect("parses");
    assert_eq!(back, first.prepared);
}
