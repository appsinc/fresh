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
