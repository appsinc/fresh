//! Export (D-34): the scene is the node alone, and the file is real pixels.

use super::*;

fn fixture() -> (State, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(200.0, 100.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    s.doc
        .run(client::Command::Set {
            node: frame,
            key: client::layout::CLASS.to_string(),
            value: "flex flex-col w-[200px] h-[100px] bg-ink".to_owned(),
        })
        .expect("a fill");
    (s, frame)
}

/// The export scene is the subtree at its own origin, nothing else.
#[test]
fn the_scene_is_the_node_at_its_own_origin() {
    let (s, frame) = fixture();
    let (scene, w, h) = s.export_scene(frame, 1.0).expect("a scene");
    assert_eq!((w, h), (200.0, 100.0));
    assert_eq!(scene.nodes().len(), 1, "no chrome, no ring, no page");
    assert_eq!(scene.nodes()[0].rect, [0.0, 0.0, 200.0, 100.0]);

    // 2x doubles geometry, which is what makes the pixels sharp rather than
    // stretched.
    let (scene, ..) = s.export_scene(frame, 2.0).expect("a scene");
    assert_eq!(scene.nodes()[0].rect, [0.0, 0.0, 400.0, 200.0]);
}

/// A hidden sibling is not in the export, and neither is the page behind.
#[test]
fn the_export_excludes_everything_outside_the_subtree() {
    let (mut s, frame) = fixture();
    // A sibling beside the exported frame.
    s.doc.editor.selection_mut().clear();
    s.insert_frame(50.0, 50.0);
    let (scene, ..) = s.export_scene(frame, 1.0).expect("a scene");
    assert_eq!(scene.nodes().len(), 1, "the sibling stayed out");
}

/// The whole path: render and write a real PNG, then read it back.
///
/// Skipped only where no GPU exists, the same guard the compositor tests
/// use; on CI this runs in the goldens job.
#[test]
fn an_export_writes_real_pixels() {
    let (s, frame) = fixture();
    let dir = std::env::temp_dir().join("fresh-export-test");
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let path = dir.join("frame.png");

    match s.write_png(frame, 2, &path) {
        Ok(bytes) => {
            assert!(bytes > 0);
            let data = std::fs::read(&path).expect("the file exists");
            assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n", "a real PNG signature");
            let image = goldens_decode(&data);
            assert_eq!(image.0, 400, "2x of a 200-wide frame");
            assert_eq!(image.1, 200);
        }
        Err(why) => {
            assert!(
                why.contains("GPU") || why.contains("adapter"),
                "only a missing GPU excuses this test: {why}",
            );
            eprintln!("skipped: {why}");
        }
    }
}

/// Width and height from a PNG header, enough for the assertion above.
fn goldens_decode(data: &[u8]) -> (u32, u32) {
    let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    (w, h)
}

/// D-56: the dialog names every frame it will write, refuses to open over
/// nothing, and Escape puts it away.
#[test]
fn the_export_dialog_knows_its_targets() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let targets = s.export_targets();
    assert!(!targets.is_empty(), "the seed has frames");
    assert!(
        targets.iter().all(|t| !t.name.is_empty()),
        "every target is named: {targets:?}",
    );
    assert!(
        targets.iter().all(|t| t.width > 0.0 && t.height > 0.0),
        "every target carries its measured size: {targets:?}",
    );

    // Unticking a frame takes it out of what Export writes, and only that.
    let dropped = targets[0].node;
    s.toggle_export_target(dropped);
    assert_eq!(s.export_included().len(), targets.len() - 1);
    assert!(s.export_included().iter().all(|t| t.node != dropped));
    s.toggle_export_target(dropped);
    assert_eq!(s.export_included().len(), targets.len());

    s.open_export();
    assert!(s.export_open);
    let esc = rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(!s.export_open, "Escape closes it");

    // A dialog over an empty page would offer to export nothing: delete
    // every frame and the guard refuses to open.
    for target in s.export_targets() {
        s.doc.editor.selection_mut().select(target.node);
        s.delete_selection();
    }
    assert!(s.export_targets().is_empty(), "the page is bare now");
    s.open_export();
    assert!(!s.export_open, "nothing to export, nothing to open");
}

/// The export carries the atlas (0045): the same frame, with an image fill
/// and a recoloured svg node, exported twice is the same bytes twice.
///
/// Determinism is the claim worth a test of its own: a nondeterministic
/// export means a clean git diff can never be trusted to mean "nothing
/// changed". Skipped only where no GPU exists, the same guard
/// `an_export_writes_real_pixels` uses; on CI this runs in the goldens job.
#[test]
fn an_export_with_assets_is_byte_deterministic() {
    let mut s = crate::live::fixture::empty_file();
    s.assets = crate::assets::Assets::at(Some(crate::assets::scratch_dir("export-det")));
    s.insert_frame(200.0, 100.0);
    let frame = s.doc.editor.selection().key().expect("the frame");

    // An image-filled child, bytes through the real store.
    let png = canvas::image::Image {
        width: 2,
        height: 2,
        pixels: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    }
    .to_png();
    let name = s
        .assets
        .place("file_1", png, "image/png")
        .expect("a known type");
    s.doc
        .run(client::Command::Insert {
            parent: frame,
            place: client::Place::Last,
            props: vec![(
                client::layout::CLASS.to_string(),
                format!("bg-[url(assets/{name})] w-[64px] h-[64px]"),
            )],
        })
        .expect("an image child");

    // A recoloured currentColor svg beside it.
    s.doc.editor.selection_mut().select(frame);
    let svg = doc::jsx::svg::read(
        r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M2 2h20v20H2z"/></svg>"#,
    )
    .expect("reads");
    s.insert_svg(&svg);
    let vector = s.doc.editor.selection().key().expect("the svg node");
    s.doc
        .run(client::Command::Set {
            node: vector,
            key: client::layout::CLASS.to_string(),
            value: "w-[24px] h-[24px] fill-[#17C964]".to_owned(),
        })
        .expect("a recolour");

    // The two passes the frame scan drives, so the store holds both.
    assert!(s.assets.decode_pass(std::slice::from_ref(&name)));
    let jobs = crate::svg_raster::jobs(&s.doc.editor, s.active());
    assert!(s.assets.raster_pass(&jobs));
    assert_eq!(s.assets.images().len(), 2, "the decode and the raster");

    let dir = std::env::temp_dir().join("fresh-export-determinism");
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let once = dir.join("once.png");
    let twice = dir.join("twice.png");
    match s.write_png(frame, 1, &once) {
        Ok(bytes) => {
            assert!(bytes > 0);
            s.write_png(frame, 1, &twice).expect("the second export");
            let a = std::fs::read(&once).expect("the first file");
            let b = std::fs::read(&twice).expect("the second file");
            assert_eq!(a, b, "the same frame twice is the same bytes twice");

            // And it is not deterministically empty: the recoloured svg's
            // own green reaches the file, which is the value the raster
            // resolved from `fill-[#17C964]`.
            let (_, _, pixels) = crate::image_decode::decode("once.png", &a).expect("decodes");
            let green = pixels
                .chunks(4)
                .filter(|px| px[0] == 0x17 && px[1] == 0xC9 && px[2] == 0x64)
                .count();
            assert!(green > 100, "the svg's fill is in the export: {green} px");
        }
        Err(why) => {
            assert!(
                why.contains("GPU") || why.contains("adapter"),
                "only a missing GPU excuses this test: {why}",
            );
            eprintln!("skipped: {why}");
        }
    }
}
