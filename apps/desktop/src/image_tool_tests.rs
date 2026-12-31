//! The Image tool (0045): placed bytes become a cached asset and a node
//! whose class the subset accepts.

use super::*;

/// A state with a frame to insert into and an asset store that writes into
/// a scratch directory rather than the person's real cache.
fn fixture(label: &str) -> crate::State {
    let mut s = crate::live::fixture::empty_file();
    s.assets = crate::assets::Assets::at(Some(crate::assets::scratch_dir(label)));
    s.insert_frame(600.0, 400.0);
    s
}

fn png(width: u32, height: u32) -> Vec<u8> {
    canvas::image::Image {
        width,
        height,
        pixels: vec![128; (width * height * 4) as usize],
    }
    .to_png()
}

fn class_of(s: &crate::State, node: crdt::NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

/// The whole placement: bytes cached, one upload owed, a node inserted at
/// the natural size with the `place_image` serialisation, the tool
/// disarmed, and the class clean through the subset's parser.
#[test]
fn placing_bytes_inserts_the_image_fill_at_natural_size() {
    let mut s = fixture("place-node");
    s.choose_tool(crate::tools::Tool::Image);
    s.insert_image_bytes(png(40, 30), "image/png");

    let node = s.doc.editor.selection().key().expect("the new image");
    let class = class_of(&s, node);
    assert!(class.contains("bg-[url(assets/"), "{class}");
    assert!(class.contains("bg-cover"), "{class}");
    assert!(class.contains("w-[40px]"), "{class}");
    assert!(class.contains("h-[30px]"), "{class}");
    assert_eq!(
        s.doc
            .editor
            .document()
            .get(node, client::tree::NAME)
            .unwrap_or_default(),
        "Image",
    );
    assert_eq!(s.tool, crate::tools::Tool::Select, "the tool disarms");
    assert_eq!(s.assets.owed(), 1, "the upload waits for a drain");

    let theme = crate::document::theme(&s.doc.editor);
    let (_, report) = doc::class::parse(&class, &theme);
    assert!(
        report.rejects().is_empty(),
        "the subset rejected {:?}",
        report.rejects(),
    );

    // The bytes decoded on the spot, so the canvas can draw this frame.
    assert_eq!(s.assets.decoded().len(), 1);
}

/// The fit-on-canvas rule, stated: wider than 800px places at half size.
#[test]
fn a_wide_image_places_at_half_size() {
    let mut s = fixture("place-wide");
    s.insert_image_bytes(png(900, 10), "image/png");
    let node = s.doc.editor.selection().key().expect("the new image");
    let class = class_of(&s, node);
    assert!(class.contains("w-[450px]"), "{class}");
    assert!(class.contains("h-[5px]"), "{class}");
}

/// An SVG rasterises at double density; the node's box is the intrinsic
/// size, not the texture's.
#[test]
fn an_svg_places_at_its_intrinsic_size() {
    let mut s = fixture("place-svg");
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="#2563EB"/></svg>"##;
    s.insert_image_bytes(svg.to_vec(), "image/svg+xml");
    let node = s.doc.editor.selection().key().expect("the new image");
    let class = class_of(&s, node);
    assert!(class.contains("w-[8px]"), "{class}");
    assert!(class.contains("h-[4px]"), "{class}");
}

/// A type off the pipeline's list inserts nothing and leaves no upload owed.
#[test]
fn a_refused_type_places_no_node() {
    let mut s = fixture("place-refused");
    let before = s.doc.editor.document().nodes().len();
    s.insert_image_bytes(png(2, 2), "video/mp4");
    assert_eq!(s.doc.editor.document().nodes().len(), before);
    assert_eq!(s.assets.owed(), 0);
    assert_eq!(s.tool, crate::tools::Tool::Select, "still disarmed");
}

/// A picked path that is not an image refuses before touching the disk.
#[test]
fn a_picked_path_off_the_list_refuses() {
    let mut s = fixture("place-ext");
    let before = s.doc.editor.document().nodes().len();
    s.place_image_file(std::path::Path::new("/tmp/notes.txt"));
    assert_eq!(s.doc.editor.document().nodes().len(), before);
}

/// A real file round-trips: written to disk, picked, placed.
#[test]
fn a_picked_file_places() {
    let mut s = fixture("place-file");
    let dir = crate::assets::scratch_dir("place-file-src");
    let path = dir.join("pick.png");
    std::fs::write(&path, png(12, 7)).expect("the file");
    s.place_image_file(&path);
    let node = s.doc.editor.selection().key().expect("the new image");
    let class = class_of(&s, node);
    assert!(class.contains("w-[12px]"), "{class}");
}

/// The dialog's filter and the pipeline's closed type list are one list:
/// a type the dialog offers that the pipeline refuses would be a dialog
/// that lies.
#[test]
fn the_dialog_filter_matches_the_pipeline() {
    for ext in IMAGE_EXTENSIONS {
        let name = format!("{}.{ext}", "0".repeat(32));
        let accepted = doc::assets::is_name(&name)
            // `jpeg` is the picked spelling; the minted name is `jpg`.
            || (*ext == "jpeg" && doc::assets::is_name(&format!("{}.jpg", "0".repeat(32))));
        assert!(accepted, "{ext} is offered and the pipeline refuses it");
    }
}

/// Undecodable-but-accepted bytes (webp in this build) still place, at the
/// stated box, and draw the loading fill until a decoder lands.
#[test]
fn undecodable_bytes_place_at_the_stated_box() {
    let mut s = fixture("place-webp");
    s.insert_image_bytes(vec![0; 16], "image/webp");
    let node = s.doc.editor.selection().key().expect("the new image");
    let class = class_of(&s, node);
    assert!(class.contains("w-[400px]"), "{class}");
    assert!(class.contains("h-[300px]"), "{class}");
    assert_eq!(s.assets.decoded().len(), 0, "nothing decoded");
}

// ---- D-31's image fill controls (0045) ----------------------------------

fn image_fixture(label: &str) -> crate::State {
    let mut s = fixture(label);
    s.insert_image_bytes(png(40, 30), "image/png");
    s
}

fn fill_of(s: &crate::State) -> client::image::ImageFill {
    let node = s.doc.editor.selection().key().expect("the image");
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    client::image::fill_with(&s.doc.editor, node, doc::Active::light(), &library, &theme)
        .expect("an image fill")
}

/// The Fit well's four words land as the classes the mapping names:
/// Fill is cover, Fit is contain, Crop is none, Tile is repeat over the
/// natural size.
#[test]
fn each_fit_word_writes_its_class() {
    use client::image::Fit;
    for (choice, want_fit, want_tile) in [
        ("fill", Fit::Cover, false),
        ("fit", Fit::Contain, false),
        ("crop", Fit::None, false),
        ("tile", Fit::None, true),
    ] {
        let mut s = image_fixture(&format!("fit-{choice}"));
        s.choose_image_fit(choice);
        let fill = fill_of(&s);
        assert_eq!(fill.fit, want_fit, "{choice}");
        assert_eq!(fill.tile, want_tile, "{choice}");
        let node = s.doc.editor.selection().key().expect("the image");
        let class = class_of(&s, node);
        assert!(
            !class.contains("bg-cover"),
            "{choice}: the seed's spelling is replaced, not shadowed: {class}",
        );
        let theme = crate::document::theme(&s.doc.editor);
        let (_, report) = doc::class::parse(&class, &theme);
        assert!(report.rejects().is_empty(), "{choice}: {report:?}");
    }
}

/// Leaving Tile for Fill drops the repeat, and leaving Crop drops the
/// position it chose: a switch is a switch, not an accumulation.
#[test]
fn switching_fits_replaces_rather_than_accumulates() {
    let mut s = image_fixture("fit-switch");
    s.choose_image_fit("tile");
    assert!(fill_of(&s).tile);
    s.choose_image_fit("fill");
    let fill = fill_of(&s);
    assert!(!fill.tile, "the repeat went with the mode");
    assert_eq!(fill.fit, client::image::Fit::Cover);

    s.choose_image_fit("crop");
    s.set_image_position("top-left");
    assert_eq!(fill_of(&s).position, [0.0, 0.0]);
    s.choose_image_fit("fit");
    assert_eq!(
        fill_of(&s).position,
        [0.5, 0.5],
        "leaving Crop discards the region",
    );
}

/// The grid writes the v4 spellings, one position at a time, and refuses
/// a keyword off the grid.
#[test]
fn the_position_grid_writes_v4_spellings() {
    let mut s = image_fixture("fit-pos");
    s.choose_image_fit("crop");
    s.set_image_position("top-left");
    let node = s.doc.editor.selection().key().expect("the image");
    assert!(class_of(&s, node).contains("object-top-left"));

    s.set_image_position("bottom-right");
    let class = class_of(&s, node);
    assert!(class.contains("object-bottom-right"), "{class}");
    assert!(
        !class.contains("object-top-left"),
        "one position at a time: {class}",
    );

    s.set_image_position("left-top");
    assert!(
        !class_of(&s, node).contains("left-top"),
        "the v3 spelling is refused",
    );
}

/// The minus takes the whole family in every variant: the url, the fit in
/// both spellings, the position, and the repeat switch.
#[test]
fn remove_takes_the_family_everywhere() {
    let mut s = image_fixture("fit-remove");
    s.choose_image_fit("crop");
    s.set_image_position("top");
    let node = s.doc.editor.selection().key().expect("the image");
    // A variant-scoped member of the family, by hand: the remove must take
    // it too, or the dark canvas keeps a tile the row says is gone.
    let current = class_of(&s, node);
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.into(),
            value: format!("{current} dark:bg-repeat"),
        })
        .expect("the variant class");

    s.remove_image();
    let class = class_of(&s, node);
    assert!(!class.contains("bg-[url("), "{class}");
    assert!(!class.contains("object-"), "{class}");
    assert!(!class.contains("bg-repeat"), "{class}");
    assert!(class.contains("w-[40px]"), "the box survives: {class}");
    assert!(!s.image_open, "the editor closed with its fill");

    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    assert_eq!(
        client::image::fill_with(&s.doc.editor, node, doc::Active::light(), &library, &theme),
        None,
    );
}

/// The Alt text field writes `prop:alt`, the key `place_image` writes, so
/// a hand-typed description and an agent's are one property.
#[test]
fn the_alt_field_writes_the_alt_prop() {
    let mut s = image_fixture("alt-write");
    let node = s.doc.editor.selection().key().expect("the image");
    // Frame one reloads the field for the new selection; frame two would
    // carry a keystroke.
    assert!(!s.sync_alt_edit());
    assert_eq!(s.alt_field.text, "", "nothing stored yet");

    s.alt_field.text = "A red square on white".to_owned();
    assert!(s.sync_alt_edit());
    assert_eq!(
        s.doc.editor.document().get(node, crate::images::ALT_KEY),
        Some("A red square on white"),
    );
    // Settled: the next frame writes nothing.
    assert!(!s.sync_alt_edit());

    // The key is inside the subset's prop namespace, byte for byte.
    assert!(crate::images::ALT_KEY.starts_with(doc::jsx::node::key::PROP));
}

/// Changing selection reloads the field from the node it lands on, and a
/// stale field never writes across the change.
#[test]
fn the_alt_field_follows_the_selection() {
    let mut s = image_fixture("alt-follow");
    let image = s.doc.editor.selection().key().expect("the image");
    assert!(!s.sync_alt_edit());
    s.alt_field.text = "The product shot".to_owned();
    assert!(s.sync_alt_edit());

    // Another node: the reload frame must not write the old text into it.
    s.insert_frame(100.0, 100.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    assert_ne!(frame, image);
    assert!(!s.sync_alt_edit());
    assert_eq!(s.alt_field.text, "", "reloaded for the frame");
    assert_eq!(
        s.doc.editor.document().get(frame, crate::images::ALT_KEY),
        None
    );

    // Back to the image: the stored description comes back with it.
    s.doc.editor.selection_mut().select(image);
    assert!(!s.sync_alt_edit());
    assert_eq!(s.alt_field.text, "The product shot");
}

/// The field mounts for an image node, exactly once, and not for a frame:
/// one live input per model, the rename rule.
#[test]
fn the_alt_field_mounts_once_and_only_on_images() {
    fn count(e: &rune::El, key: &str) -> usize {
        usize::from(e.key.as_deref() == Some(key))
            + e.children.iter().map(|c| count(c, key)).sum::<usize>()
    }
    let mut s = image_fixture("alt-mounts");
    s.live = true;
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "img-alt"), 1, "one field on an image");

    s.insert_frame(80.0, 80.0);
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "img-alt"), 0, "no field on a frame");
}

/// The status bar reports what the store still owes: one placed image
/// offline is "1 upload pending", two are "2 uploads pending", and a store
/// that owes nothing says nothing about uploads.
#[test]
fn the_status_bar_counts_pending_uploads() {
    fn texts(e: &rune::El, out: &mut Vec<String>) {
        if let Some(spec) = &e.text {
            out.push(spec.content.to_string());
        }
        for child in &e.children {
            texts(child, out);
        }
    }
    fn strip_texts(s: &crate::State) -> Vec<String> {
        let view = crate::live::live_view(s, ui::tokens::Palette::DARK, true);
        let mut out = Vec::new();
        texts(&view, &mut out);
        out
    }

    let mut s = fixture("status-owed");
    s.live = true;
    assert!(
        !strip_texts(&s).iter().any(|t| t.contains("pending")),
        "nothing owed, nothing claimed",
    );

    s.insert_image_bytes(png(4, 4), "image/png");
    assert!(
        strip_texts(&s).iter().any(|t| t == "1 upload pending"),
        "one placed image is one owed upload",
    );

    s.insert_image_bytes(png(5, 5), "image/png");
    assert!(
        strip_texts(&s).iter().any(|t| t == "2 uploads pending"),
        "the count is the queue's, plural and live",
    );
}

/// The live view mounts the image entry exactly once, the editor only
/// while open, and the grid only while the fit is Crop.
#[test]
fn the_image_row_mounts_once_and_the_grid_only_in_crop() {
    fn count(e: &rune::El, key: &str) -> usize {
        usize::from(e.key.as_deref() == Some(key))
            + e.children.iter().map(|c| count(c, key)).sum::<usize>()
    }
    let mut s = image_fixture("fit-mounts");
    s.live = true;

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "img-row"), 1, "one entry");
    assert_eq!(count(&view, "img-fit"), 0, "closed: no well");

    s.image_open = true;
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "img-fit"), 1, "open: the well");
    assert_eq!(count(&view, "img-pos"), 0, "no grid outside Crop");

    s.choose_image_fit("crop");
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "img-pos"), 1, "Crop: the grid");
    assert_eq!(count(&view, "img-pos-4"), 1, "nine cells, one centre");
}
