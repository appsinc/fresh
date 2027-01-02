//! Scripted parity tests for Phase G & H desktop features:
//! interactive presentation hotspots, live Option-hover measure overlay,
//! Figma keyboard parity (arrow nudge, Option-drag duplicate, Cmd+1 zoom-to-fit),
//! and live first-run onboarding (`D-02`, `D-03`, `D-04`, `D-04b`).

use doc::proto::{Action, Interaction, OverlayPos, Transition, Trigger};
use rune::{Key, KeyEvent, Mods};
use ui::tokens::Palette;

use crate::State;
use crate::canvas_host::HasView;
use crate::onboarding::{AgentHarness, AgentMode, OnboardingStep, WelcomeStep};

fn insert_node(s: &mut State, parent: crdt::NodeId, name: &str, class: &str) -> crdt::NodeId {
    let applied = s
        .doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_owned(), name.to_owned()),
                (client::tree::TAG.to_owned(), "div".to_owned()),
                (client::layout::CLASS.to_owned(), class.to_owned()),
            ],
        })
        .expect("insert node");
    s.agent.record(&applied.ops);
    s.edits += 1;
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("inserted node id")
}

fn live_editor() -> State {
    let mut s = State {
        signin: false,
        live: true,
        ..State::default()
    };
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s
}

#[test]
fn presentation_hotspot_click_navigates_restores_overlays_and_exits() {
    let mut s = live_editor();
    let page = s.active_page().expect("active page");
    let frame_a = s.doc.editor.children(page)[0];
    let frame_b = insert_node(&mut s, page, "Payment", "flex flex-col w-[390px] h-[640px]");
    let modal = insert_node(&mut s, page, "Confirm", "flex flex-col w-[300px] h-[180px]");
    let btn_nav = insert_node(&mut s, frame_a, "Go to payment", "w-[140px] h-[44px]");
    let btn_ov = insert_node(&mut s, frame_b, "Open confirm", "w-[140px] h-[44px]");
    let btn_url = insert_node(&mut s, frame_b, "Docs link", "w-[120px] h-[44px]");

    let mut nav = Interaction::new(Trigger::Click, Action::Navigate(frame_b));
    nav.transition = Transition::Dissolve;
    let cmd = client::proto::add_interaction(&s.doc.editor, btn_nav, nav).expect("nav cmd");
    let applied = s.doc.run(cmd).expect("run nav");
    s.agent.record(&applied.ops);

    let mut ov = Interaction::new(Trigger::Click, Action::Overlay(modal));
    ov.pos = OverlayPos::Center;
    ov.scrim = true;
    ov.close_outside = true;
    let cmd = client::proto::add_interaction(&s.doc.editor, btn_ov, ov).expect("ov cmd");
    let applied = s.doc.run(cmd).expect("run ov");
    s.agent.record(&applied.ops);

    let ext = Interaction::new(
        Trigger::Click,
        Action::Url("https://freshdesign.ai/docs".to_owned()),
    );
    let cmd = client::proto::add_interaction(&s.doc.editor, btn_url, ext).expect("url cmd");
    let applied = s.doc.run(cmd).expect("run url");
    s.agent.record(&applied.ops);

    s.doc.editor.selection_mut().select(frame_a);
    s.start_presentation();
    let session = s.proto_session.as_ref().expect("presentation active");
    assert_eq!(session.current(), Some(frame_a));

    // Verify hotspot discovery and overlay rendering in both themes.
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let spots = crate::presentation::collect_hotspots(&s, session, frame_a, &rects, (900.0, 600.0));
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].node, btn_nav);
    assert_eq!(spots[0].label, "Go to payment");
    for dark in [true, false] {
        let _tree = crate::presentation::overlay_live(&s, session, Palette::new(dark));
    }

    // Click hotspot on frame A -> navigates to frame B and records back stack.
    let outcome = s.fire_presentation_node(btn_nav);
    assert!(matches!(
        outcome,
        Some(client::proto::FireOutcome::Navigated { to, .. }) if to == frame_b
    ));
    let session = s.proto_session.as_ref().expect("still presenting");
    assert_eq!(session.current(), Some(frame_b));
    assert_eq!(session.back_stack(), &[frame_a]);

    // Click safe URL hotspot -> records URL and raises toast.
    let url_out = s.fire_presentation_node(btn_url);
    assert_eq!(
        url_out,
        Some(client::proto::FireOutcome::OpenUrl(
            "https://freshdesign.ai/docs".to_owned()
        ))
    );
    assert_eq!(
        s.proto_last_url.as_deref(),
        Some("https://freshdesign.ai/docs")
    );

    // Click overlay hotspot -> opens centered overlay.
    let ov_out = s.fire_presentation_node(btn_ov);
    assert!(matches!(
        ov_out,
        Some(client::proto::FireOutcome::OpenedOverlay(entry)) if entry.node == modal
    ));
    assert_eq!(
        s.proto_session.as_ref().expect("active").overlays().len(),
        1
    );

    // Back restores overlay first, then frame A; reopen overlay to test two Escapes.
    s.back_presentation();
    assert!(
        s.proto_session
            .as_ref()
            .expect("active")
            .overlays()
            .is_empty()
    );
    s.back_presentation();
    assert_eq!(
        s.proto_session.as_ref().expect("active").current(),
        Some(frame_a)
    );

    // Navigate back to frame B and open overlay again, then test Escape twice.
    let _ = s.fire_presentation_node(btn_nav);
    let _ = s.fire_presentation_node(btn_ov);
    assert_eq!(
        s.proto_session.as_ref().expect("active").overlays().len(),
        1
    );

    let esc = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(
        s.proto_session
            .as_ref()
            .expect("still presenting")
            .overlays()
            .is_empty(),
        "first Escape dismisses top overlay"
    );
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(
        s.proto_session.is_none(),
        "second Escape exits presentation mode"
    );
}

#[test]
fn alt_measure_emits_redline_geometry_and_updates_scene_generation() {
    let mut s = live_editor();
    let page = s.active_page().expect("active page");
    let selected = s.doc.editor.selection().key().expect("seed selection");
    let parent = s.parent_of(selected).expect("parent of selection");
    let sibling = s
        .doc
        .editor
        .children(parent)
        .into_iter()
        .find(|&n| n != selected)
        .unwrap_or_else(|| insert_node(&mut s, parent, "Sibling", "w-[120px] h-[40px]"));

    let count_redlines = |st: &State| {
        st.build_scene(true)
            .nodes()
            .iter()
            .filter(|n| n.fill == crate::chrome_scene::MEASURE_INK)
            .count()
    };

    let gen_idle = s.scene_generation();
    assert_eq!(count_redlines(&s), 0, "no redlines while Alt is released");

    assert!(s.set_alt_held(true));
    s.hovered_node = Some(sibling);
    let gen_active = s.scene_generation();
    assert_ne!(
        gen_idle, gen_active,
        "alt_held and hovered_node must invalidate scene_generation"
    );
    assert!(
        count_redlines(&s) >= 2,
        "Alt-measure must draw redline segments and pixel pill markers"
    );

    // Hovering the selected node itself draws no redlines.
    s.hovered_node = Some(selected);
    let gen_self = s.scene_generation();
    assert_ne!(gen_active, gen_self);
    assert_eq!(count_redlines(&s), 0);

    // Clearing Alt removes redlines and moves generation again.
    s.hovered_node = Some(sibling);
    assert!(s.set_alt_held(false));
    assert_eq!(count_redlines(&s), 0);
    let _ = page;
}

#[test]
fn arrow_nudge_1px_and_shift_10px_and_undo_restore() {
    let mut s = live_editor();
    let page = s.active_page().expect("active page");
    let frame = s.doc.editor.children(page)[0];
    let node = insert_node(
        &mut s,
        frame,
        "Badge",
        "absolute left-[20px] top-[30px] w-[80px] h-[32px]",
    );
    s.doc.editor.selection_mut().select(node);

    let pos = |st: &State| {
        let info = crate::position::info(&st.doc.editor, node);
        (
            info.x.parse::<i32>().expect("x"),
            info.y.parse::<i32>().expect("y"),
        )
    };
    assert_eq!(pos(&s), (20, 30));

    // Plain Right nudges +1px.
    let right = KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &right), Some(true));
    assert_eq!(pos(&s), (21, 30));

    // Plain Down nudges +1px.
    let down = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &down), Some(true));
    assert_eq!(pos(&s), (21, 31));

    // Undo restores prior position.
    s.undo();
    assert_eq!(pos(&s), (20, 30));

    // Shift+Right nudges +10px, Shift+Up nudges -10px.
    let shift_right = KeyEvent {
        key: Key::Right,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    let shift_up = KeyEvent {
        key: Key::Up,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    assert_eq!(crate::input::chords(&mut s, &shift_right), Some(true));
    assert_eq!(pos(&s), (30, 30));
    assert_eq!(crate::input::chords(&mut s, &shift_up), Some(true));
    assert_eq!(pos(&s), (30, 20));
    s.undo();
    assert_eq!(pos(&s), (20, 30));

    // Guard: arrow nudge does not fire while a modal or canvas pan mode is active.
    s.export_open = true;
    assert_eq!(crate::input::chords(&mut s, &right), None);
    assert_eq!(pos(&s), (20, 30));
    s.export_open = false;

    s.canvas = true;
    assert_eq!(crate::input::chords(&mut s, &right), None);
    assert_eq!(pos(&s), (20, 30));
}

#[test]
fn alt_drag_duplicate_clones_and_moves_clone_leaving_original_put() {
    let mut s = live_editor();
    let page = s.active_page().expect("active page");
    let frame = s.doc.editor.children(page)[0];
    let orig = insert_node(
        &mut s,
        frame,
        "Pin",
        "absolute left-[40px] top-[50px] w-[80px] h-[40px] bg-brand",
    );
    s.doc.editor.selection_mut().select(orig);

    let before_children = s.doc.editor.children(frame).len();
    let orig_rect = s.selection_rect().expect("orig rect");
    s.set_alt_held(true);
    s.begin_drag(
        orig_rect.0 + orig_rect.2 * 0.5,
        orig_rect.1 + orig_rect.3 * 0.5,
    );
    s.drag_by(60.0, 25.0);
    s.end_drag();
    s.set_alt_held(false);

    let after_children = s.doc.editor.children(frame);
    assert_eq!(
        after_children.len(),
        before_children + 1,
        "Option-drag must create a duplicate sibling"
    );
    let clone = s.doc.editor.selection().key().expect("clone selected");
    assert_ne!(clone, orig, "selection must move to the cloned node");

    let orig_pos = crate::position::info(&s.doc.editor, orig);
    let clone_pos = crate::position::info(&s.doc.editor, clone);
    assert_eq!((orig_pos.x.as_str(), orig_pos.y.as_str()), ("40", "50"));
    assert_eq!((clone_pos.x.as_str(), clone_pos.y.as_str()), ("100", "75"));
}

#[test]
fn cmd_1_triggers_zoom_to_fit_in_editor() {
    let mut s = live_editor();
    let cmd_1 = KeyEvent {
        key: Key::Command('1'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        crate::keys::editing(&cmd_1),
        Some(crate::keys::Edit::ZoomFit)
    );

    s.view.zoom = 4.0;
    s.view.pan = [500.0, 500.0];
    assert_eq!(crate::input::chords(&mut s, &cmd_1), Some(true));
    assert!(
        s.view.zoom <= 1.0,
        "Cmd+1 must fit the page instead of staying at 400%: {}",
        s.view.zoom
    );
}

#[test]
fn onboarding_flow_and_live_mcp_handshake_auto_flip_to_connected() {
    let mut s = live_editor();

    // D-01 -> D-02 Create account with validation and back to login.
    s.open_create_account();
    assert_eq!(s.onboarding, OnboardingStep::CreateAccount);
    s.onboarding_email.text = "not-an-email".to_owned();
    s.submit_create_account();
    assert!(s.onboarding_email_error.is_some());

    // D-03 First-run welcome steps 0 -> 1 -> 2 -> D-04 ConnectAgent.
    s.start_welcome();
    assert_eq!(
        s.onboarding,
        OnboardingStep::Welcome(WelcomeStep::DesignIsCode)
    );
    s.advance_welcome();
    assert_eq!(
        s.onboarding,
        OnboardingStep::Welcome(WelcomeStep::AgentIsTeammate)
    );
    s.advance_welcome();
    assert_eq!(
        s.onboarding,
        OnboardingStep::Welcome(WelcomeStep::EverythingIsVersioned)
    );
    s.advance_welcome();
    assert_eq!(s.onboarding, OnboardingStep::ConnectAgent);

    // D-04 mode and harness toggles + live views in both themes.
    s.onboarding_mode = AgentMode::Remote;
    s.onboarding_harness = AgentHarness::Cursor;
    for dark in [true, false] {
        let p = Palette::new(dark);
        assert!(crate::onboarding::overlay_live(&s, p).is_some());
    }
    s.onboarding_mode = AgentMode::Local;
    s.onboarding_harness = AgentHarness::ClaudeCode;

    // Incoming real MCP JSON-RPC tool call on local mount auto-flips D-04 -> D-04b.
    let reply = s
        .agent
        .handle(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_frame","arguments":{"parent":0,"properties":{"data-name":"From agent"},"dryRun":false}}}"#,
        )
        .expect("mcp reply");
    assert!(!reply.contains("\"error\""), "mcp call succeeded: {reply}");

    let ops = s.agent.drain();
    assert!(!ops.is_empty(), "mcp write queued ops");
    s.doc.incorporate(&ops);
    s.record_agent_handshake("create_frame", &format!("{} ops applied", ops.len()), 4);

    assert_eq!(
        s.onboarding,
        OnboardingStep::AgentConnected,
        "incoming MCP call must auto-flip D-04 to D-04b"
    );
    assert_eq!(s.agent_calls.len(), 1);
    assert_eq!(s.agent_calls[0].tool, "create_frame");
    for dark in [true, false] {
        let p = Palette::new(dark);
        assert!(crate::onboarding::overlay_live(&s, p).is_some());
    }

    // Done exits onboarding cleanly.
    s.finish_onboarding();
    assert_eq!(s.onboarding, OnboardingStep::None);
    assert!(crate::onboarding::overlay_live(&s, Palette::new(true)).is_none());
}
