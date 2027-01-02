//! Add auto layout, as the desktop drives it (0047): plan, preview, settle.

use crate::State;

/// A live editor whose page holds one absolute frame of three chips, the
/// frame selected: the thing `⇧A` is for.
fn editor_with_absolute_frame() -> (State, crdt::NodeId) {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let add = |s: &mut State, parent, class: &str| {
        s.doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props: vec![
                    (client::tree::TAG.to_string(), "div".to_string()),
                    (client::layout::CLASS.to_string(), class.to_string()),
                ],
            })
            .expect("insert")
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an id")
    };
    let frame = add(&mut s, page, "w-[320px] h-[56px]");
    for left in [16, 68, 120] {
        add(
            &mut s,
            frame,
            &format!("absolute left-[{left}px] top-[12px] w-[40px] h-[32px]"),
        );
    }
    s.doc.editor.clear_history();
    s.doc.editor.selection_mut().select(frame);
    (s, frame)
}

#[test]
fn planning_previews_without_touching_the_document() {
    let (mut s, frame) = editor_with_absolute_frame();
    s.begin_auto_layout();

    let pending = s.convert.as_ref().expect("a plan is up");
    assert_eq!(pending.frame, frame);
    assert_eq!(pending.ghosts.len(), 3, "one ghost per child");
    assert!(pending.summary.contains("Row"), "{}", pending.summary);
    assert!(pending.summary.contains("gap 12"), "{}", pending.summary);
    assert!(pending.summary.contains("exact"), "{}", pending.summary);
    assert_eq!(
        s.doc.editor.history().undo_depth(),
        0,
        "previewing applied nothing",
    );
    assert_eq!(
        s.doc.editor.document().get(frame, "class"),
        Some("w-[320px] h-[56px]"),
    );
}

#[test]
fn the_preview_draws_ghost_outlines_and_rebuilds_the_scene() {
    use crate::canvas_host::HasView;
    let (mut s, _) = editor_with_absolute_frame();
    let before = s.scene_generation();
    s.begin_auto_layout();
    assert_ne!(
        s.scene_generation(),
        before,
        "entering the preview rebuilds",
    );
    let ghost_ink = [0.145, 0.388, 0.922, 0.9];
    let ghosts = s
        .build_scene(true)
        .nodes()
        .iter()
        .filter(|n| n.border == ghost_ink)
        .count();
    assert_eq!(ghosts, 3, "the three planned boxes, outlined");

    s.cancel_auto_layout();
    let ghosts = s
        .build_scene(true)
        .nodes()
        .iter()
        .filter(|n| n.border == ghost_ink)
        .count();
    assert_eq!(ghosts, 0, "cancel clears them");
}

#[test]
fn apply_converts_in_one_undo_step() {
    let (mut s, frame) = editor_with_absolute_frame();
    let children = s.doc.editor.children(frame);
    s.begin_auto_layout();
    s.apply_auto_layout();

    assert!(s.convert.is_none(), "the strip went away");
    let class = s
        .doc
        .editor
        .document()
        .get(frame, "class")
        .expect("a class");
    // Asserted through the reader, not the spelling: the document's theme
    // may give 12px a token, and `gap-3` is the same fact as `gap-[12px]`.
    let theme = crate::document::theme(&s.doc.editor);
    let (classes, _) = doc::class::parse(class, &theme);
    let layout = doc::layout::Layout::read(&classes, doc::layout::Axis::Row, &theme);
    assert!(layout.flex, "{class}");
    assert_eq!(layout.gap, (12.0, 12.0), "{class}");
    assert_eq!(layout.padding, [12.0, 160.0, 12.0, 16.0], "{class}");
    let first = s
        .doc
        .editor
        .document()
        .get(children[0], "class")
        .expect("a class");
    assert!(
        !first.contains("absolute") && !first.contains("left-"),
        "position stripped: {first}",
    );
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(frame),
        "the converted frame stays selected",
    );
    assert_eq!(s.doc.editor.history().undo_depth(), 1, "one step");

    s.undo();
    assert_eq!(
        s.doc.editor.document().get(frame, "class"),
        Some("w-[320px] h-[56px]"),
        "one undo unwinds the whole conversion",
    );
    assert_eq!(
        s.doc.editor.document().get(children[0], "class"),
        Some("absolute left-[16px] top-[12px] w-[40px] h-[32px]"),
    );
}

#[test]
fn cancel_leaves_no_trace() {
    let (mut s, frame) = editor_with_absolute_frame();
    s.begin_auto_layout();
    s.cancel_auto_layout();
    assert!(s.convert.is_none());
    assert_eq!(s.doc.editor.history().undo_depth(), 0);
    assert_eq!(
        s.doc.editor.document().get(frame, "class"),
        Some("w-[320px] h-[56px]"),
    );
}

#[test]
fn a_refusal_toasts_the_drift_number_instead_of_converting() {
    let (mut s, frame) = editor_with_absolute_frame();
    // Gaps of 12 and 22: the median 17 predicts the middle chip 5px away,
    // which is above the 2px limit.
    let children = s.doc.editor.children(frame);
    s.doc
        .run(client::Command::Set {
            node: children[2],
            key: "class".to_string(),
            value: "absolute left-[130px] top-[12px] w-[40px] h-[32px]".to_string(),
        })
        .expect("the nudge applies");
    s.doc.editor.clear_history();

    s.begin_auto_layout();
    assert!(s.convert.is_none(), "no preview for a refused plan");
    assert_eq!(s.doc.editor.history().undo_depth(), 0, "nothing applied");
    let toast = s.toasts.last().expect("a toast says why");
    assert!(matches!(toast.tone, crate::toast::Tone::Reject));
    assert!(
        toast.body.contains("5.0px"),
        "the number, not a shrug: {}",
        toast.body,
    );
}

#[test]
fn shift_a_resolves_from_the_table_and_enter_escape_settle_the_strip() {
    use rune::{Key, KeyEvent, Mods};
    let shift_a = KeyEvent {
        key: Key::Text("A".into()),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        crate::keys::editing(&shift_a),
        Some(crate::keys::Edit::AutoLayout),
    );
    // And never while a modifier says something else: `⌘A` is select all's.
    let cmd_a = KeyEvent {
        key: Key::Text("A".into()),
        mods: Mods {
            shift: true,
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(crate::keys::editing(&cmd_a), None);

    let (mut s, frame) = editor_with_absolute_frame();
    s.begin_auto_layout();
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &escape), Some(true));
    assert!(s.convert.is_none(), "escape cancels");
    assert_eq!(s.doc.editor.history().undo_depth(), 0);

    s.begin_auto_layout();
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &enter), Some(true));
    assert!(s.convert.is_none(), "enter applies and closes the strip");
    assert_eq!(s.doc.editor.history().undo_depth(), 1);
    assert!(
        s.doc
            .editor
            .document()
            .get(frame, "class")
            .is_some_and(|class| class.contains("flex")),
    );
}

#[test]
fn the_strip_mounts_with_apply_and_cancel() {
    let (mut s, _) = editor_with_absolute_frame();
    assert!(
        crate::convert::strip(&s, ui::tokens::Palette::new(true)).is_none(),
        "no strip while nothing is pending",
    );
    s.begin_auto_layout();
    let strip = crate::convert::strip(&s, ui::tokens::Palette::new(true)).expect("the strip is up");
    fn keyed(e: &rune::El, wanted: &str) -> usize {
        usize::from(e.key.as_deref() == Some(wanted))
            + e.children.iter().map(|c| keyed(c, wanted)).sum::<usize>()
    }
    for wanted in ["convert-strip", "convert-apply", "convert-cancel"] {
        assert_eq!(keyed(&strip, wanted), 1, "{wanted} missing");
    }
}
