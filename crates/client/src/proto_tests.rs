use super::*;
use crate::command::Place;
use alloc::vec;

fn insert(editor: &mut Editor, parent: NodeId, tag: &str) -> NodeId {
    let applied = editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![(TAG.to_string(), tag.to_string())],
        })
        .expect("insert applies");
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("insert emits node id")
}

fn setup() -> (Editor, NodeId, NodeId, NodeId, NodeId) {
    let mut editor = Editor::new(1);
    let page = insert(&mut editor, ROOT, crate::page::TAG_VALUE);
    let home = insert(&mut editor, page, "div");
    let btn = insert(&mut editor, home, "button");
    let detail = insert(&mut editor, page, "div");
    let modal = insert(&mut editor, page, "div");
    (editor, home, btn, detail, modal)
}

#[test]
fn command_helpers_add_remove_clear_and_toggle_fixed() {
    let (mut editor, _home, btn, detail, modal) = setup();
    let nav = Interaction::new(Trigger::Click, Action::Navigate(detail));
    let cmd = add_interaction(&editor, btn, nav.clone()).expect("valid nav");
    editor.run(cmd).expect("runs");
    assert_eq!(interactions_of(&editor, btn), vec![nav.clone()]);

    let overlay = Interaction::new(Trigger::Hover, Action::Overlay(modal));
    let cmd = add_interaction(&editor, btn, overlay.clone()).expect("valid overlay");
    editor.run(cmd).expect("runs");
    assert_eq!(interactions_of(&editor, btn), vec![nav, overlay.clone()]);

    let cmd = remove_interaction(&editor, btn, 0).expect("remove first");
    editor.run(cmd).expect("runs");
    assert_eq!(interactions_of(&editor, btn), vec![overlay]);
    assert_eq!(
        remove_interaction(&editor, btn, 4),
        Err(ProtoRefusal::IndexOutOfRange { index: 4, len: 1 })
    );

    let cmd = clear_interactions(&editor, btn).expect("clear");
    editor.run(cmd).expect("runs");
    assert!(interactions_of(&editor, btn).is_empty());

    assert!(!is_fixed(&editor, btn));
    editor.run(set_fixed(&editor, btn, true)).expect("fix");
    assert!(is_fixed(&editor, btn));
    editor.run(set_fixed(&editor, btn, false)).expect("unfix");
    assert!(!is_fixed(&editor, btn));
}

#[test]
fn command_validation_refuses_unsafe_urls_and_missing_targets() {
    let (mut editor, _home, btn, detail, _modal) = setup();
    let bad_url = Interaction::new(Trigger::Click, Action::Url("javascript:alert(1)".into()));
    assert_eq!(
        add_interaction(&editor, btn, bad_url),
        Err(ProtoRefusal::InvalidInteraction(ProtoError::UnsafeUrl))
    );
    let dead = Interaction::new(Trigger::Click, Action::Navigate(999_999));
    assert_eq!(
        add_interaction(&editor, btn, dead),
        Err(ProtoRefusal::DeadTarget {
            source: btn,
            target: 999_999
        })
    );
    editor
        .run(Command::Remove {
            nodes: vec![detail],
        })
        .expect("remove");
    let gone = Interaction::new(Trigger::Click, Action::Navigate(detail));
    assert_eq!(
        add_interaction(&editor, btn, gone),
        Err(ProtoRefusal::DeadTarget {
            source: btn,
            target: detail
        })
    );
    assert_eq!(
        set_interactions(&editor, 777_777, &[]),
        Err(ProtoRefusal::NoSuchNode(777_777))
    );
}

#[test]
fn graph_extracts_flows_and_reports_dead_targets() {
    let (mut editor, home, btn, detail, _modal) = setup();
    let back_btn = insert(&mut editor, detail, "button");
    let nav = Interaction::new(Trigger::Click, Action::Navigate(detail));
    editor
        .run(add_interaction(&editor, btn, nav).unwrap())
        .unwrap();
    editor.run(set_fixed(&editor, btn, true)).unwrap();
    editor
        .run(Command::Set {
            node: back_btn,
            key: INTERACTIONS_KEY.to_string(),
            value: doc::jsx::quote("trigger:click action:navigate:9999"),
        })
        .unwrap();
    let graph = Graph::from_document(editor.document());
    assert!(graph.is_fixed(btn));
    assert_eq!(graph.dead_targets(), &[(back_btn, 9999)]);
    assert_eq!(graph.incoming(detail).len(), 1);
    assert_eq!(graph.outgoing(btn).len(), 1);
    let flows = graph.all_flows();
    assert_eq!(flows.len(), 2);
    let home_flow = flows.iter().find(|f| f.start == home).expect("home flow");
    assert_eq!(home_flow.edges.len(), 2);
    assert_eq!(home_flow.dead_targets, vec![(back_btn, 9999)]);
}

#[test]
fn session_navigates_with_back_stack_and_refuses_dead_targets() {
    let (mut editor, home, btn, detail, _modal) = setup();
    let back_btn = insert(&mut editor, detail, "button");
    let dead_btn = insert(&mut editor, detail, "button");
    let mut nav = Interaction::new(Trigger::Click, Action::Navigate(detail));
    nav.transition = Transition::Dissolve;
    nav.duration_ms = 250;
    editor
        .run(add_interaction(&editor, btn, nav).unwrap())
        .unwrap();
    editor
        .run(
            add_interaction(
                &editor,
                back_btn,
                Interaction::new(Trigger::Click, Action::Back),
            )
            .unwrap(),
        )
        .unwrap();
    editor
        .run(Command::Set {
            node: dead_btn,
            key: INTERACTIONS_KEY.to_string(),
            value: doc::jsx::quote("trigger:click action:navigate:55555"),
        })
        .unwrap();

    let mut session = Session::new(Graph::from_document(editor.document()));
    assert_eq!(session.start(88888), Err(ProtoRefusal::NoSuchNode(88888)));
    session.start(home).unwrap();
    assert_eq!(
        session.fire(&Trigger::Click).unwrap(),
        FireOutcome::Navigated {
            from: home,
            to: detail,
            transition: Transition::Dissolve,
            duration_ms: 250
        }
    );
    assert_eq!(session.back_stack(), &[home]);
    assert_eq!(
        session.fire_on(dead_btn, &Trigger::Click),
        Err(ProtoRefusal::DeadTarget {
            source: dead_btn,
            target: 55555
        })
    );
    assert_eq!(
        session.fire(&Trigger::Click).unwrap(),
        FireOutcome::WentBack {
            from: detail,
            to: Some(home)
        }
    );
    assert!(session.back_stack().is_empty());
}

#[test]
fn session_overlay_stack_scrim_outside_click_escape_and_url() {
    let (mut editor, home, btn, detail, modal) = setup();
    let locked_modal = insert(&mut editor, home, "div");
    let mut first = Interaction::new(Trigger::Click, Action::Overlay(modal));
    first.pos = OverlayPos::Bottom;
    first.transition = Transition::Slide;
    first.duration_ms = 180;
    editor
        .run(add_interaction(&editor, btn, first).unwrap())
        .unwrap();
    let mut second = Interaction::new(Trigger::Key("m".into()), Action::Overlay(locked_modal));
    second.scrim = false;
    second.close_outside = false;
    editor
        .run(add_interaction(&editor, modal, second).unwrap())
        .unwrap();
    let close_btn = insert(&mut editor, locked_modal, "button");
    editor
        .run(
            add_interaction(
                &editor,
                close_btn,
                Interaction::new(Trigger::Click, Action::Close),
            )
            .unwrap(),
        )
        .unwrap();
    let url_btn = insert(&mut editor, detail, "button");
    editor
        .run(
            add_interaction(
                &editor,
                url_btn,
                Interaction::new(Trigger::Press, Action::Url("https://freshdesign.ai".into())),
            )
            .unwrap(),
        )
        .unwrap();

    let mut session = Session::new(Graph::from_document(editor.document()));
    session.start(home).unwrap();
    let o1 = session.fire(&Trigger::Click).unwrap();
    assert!(
        matches!(o1, FireOutcome::OpenedOverlay(ref e) if e.node == modal && e.scrim && e.close_outside && e.pos == OverlayPos::Bottom)
    );
    let o2 = session.fire(&Trigger::Key("m".into())).unwrap();
    assert!(
        matches!(o2, FireOutcome::OpenedOverlay(ref e) if e.node == locked_modal && !e.scrim && !e.close_outside)
    );
    assert_eq!(session.outside_click(), None);
    assert_eq!(session.overlays().len(), 2);
    assert_eq!(
        session.fire(&Trigger::Click).unwrap(),
        FireOutcome::ClosedOverlay { node: locked_modal }
    );
    assert!(session.outside_click().is_some_and(|e| e.node == modal));
    assert_eq!(session.escape(), FireOutcome::Exit);
    session.fire(&Trigger::Click).unwrap();
    assert_eq!(session.escape(), FireOutcome::ClosedOverlay { node: modal });
    assert_eq!(
        session.fire_on(url_btn, &Trigger::Press).unwrap(),
        FireOutcome::OpenUrl("https://freshdesign.ai".into())
    );
    assert_eq!(session.current(), Some(home));
}
