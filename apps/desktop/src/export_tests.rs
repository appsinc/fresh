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
