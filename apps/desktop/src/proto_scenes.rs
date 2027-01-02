//! Dual-theme capture scenes for Phase G & H: Prototype inspector,
//! presentation mode, and D-04 Connect your agent onboarding screen.

use doc::proto::{Action, Interaction, OverlayPos, Transition, Trigger};

use crate::State;
use crate::scenes::scene_live;

/// Build a second frame and wire a real navigate + overlay interaction so
/// both the prototype panel and presentation mode show live document state.
fn seed_proto_flow(s: &mut State) -> Option<(crdt::NodeId, crdt::NodeId, crdt::NodeId)> {
    let page = s.active_page()?;
    let first = s.doc.editor.children(page).into_iter().next()?;
    let second_applied = s
        .doc
        .run(client::Command::Insert {
            parent: page,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_owned(), "Payment".to_owned()),
                (client::tree::TAG.to_owned(), "div".to_owned()),
                (
                    client::layout::CLASS.to_owned(),
                    "flex flex-col gap-4 p-6 w-[390px] h-[640px] bg-panel dark:bg-panel-dark"
                        .to_owned(),
                ),
            ],
        })
        .ok()?;
    s.agent.record(&second_applied.ops);
    let second = second_applied.ops.iter().find_map(|op| match op {
        crdt::Op::InsertNode { node, .. } => Some(*node),
        _ => None,
    })?;

    let modal_applied = s
        .doc
        .run(client::Command::Insert {
            parent: page,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_owned(), "Order confirmed".to_owned()),
                (client::tree::TAG.to_owned(), "div".to_owned()),
                (
                    client::layout::CLASS.to_owned(),
                    "flex flex-col gap-2 p-6 w-[320px] h-[180px] bg-panel dark:bg-panel-dark"
                        .to_owned(),
                ),
            ],
        })
        .ok()?;
    s.agent.record(&modal_applied.ops);
    let modal = modal_applied.ops.iter().find_map(|op| match op {
        crdt::Op::InsertNode { node, .. } => Some(*node),
        _ => None,
    })?;

    let mut nav = Interaction::new(Trigger::Click, Action::Navigate(second));
    nav.transition = Transition::Dissolve;
    nav.duration_ms = 200;
    if let Ok(cmd) = client::proto::add_interaction(&s.doc.editor, first, nav)
        && let Ok(applied) = s.doc.run(cmd)
    {
        s.agent.record(&applied.ops);
    }

    let mut ov = Interaction::new(Trigger::Click, Action::Overlay(modal));
    ov.pos = OverlayPos::Center;
    ov.scrim = true;
    ov.close_outside = true;
    ov.transition = Transition::Dissolve;
    ov.duration_ms = 180;
    if let Ok(cmd) = client::proto::add_interaction(&s.doc.editor, second, ov)
        && let Ok(applied) = s.doc.run(cmd)
    {
        s.agent.record(&applied.ops);
    }

    s.edits += 1;
    Some((first, second, modal))
}

/// D-38: Prototype inspector tab open with an authored interaction, v2 note,
/// and canvas noodle connecting the source frame to its destination.
pub(crate) fn scene_proto_panel(s: &mut State) {
    scene_live(s);
    if let Some((first, _, _)) = seed_proto_flow(s) {
        s.doc.editor.selection_mut().select(first);
    }
    s.inspector_code = false;
    s.inspector_proto = true;
    s.edits += 1;
}

/// D-39: Presentation mode open over a frame with an active centered overlay.
pub(crate) fn scene_presentation(s: &mut State) {
    scene_live(s);
    if let Some((first, _, _)) = seed_proto_flow(s) {
        s.doc.editor.selection_mut().select(first);
        s.start_presentation();
        if let Some(session) = s.proto_session.as_mut() {
            let _ = session.fire(&Trigger::Click);
            let _ = session.fire(&Trigger::Click);
        }
    }
    s.edits += 1;
}

/// D-04: Connect your agent onboarding modal rendered via `onboarding::connect_agent_live`.
pub(crate) fn scene_onboarding_agent(s: &mut State) {
    scene_live(s);
    s.onboarding = crate::onboarding::OnboardingStep::ConnectAgent;
    s.edits += 1;
}

/// Live Option-hover distance redlines between the selected button and a sibling.
pub(crate) fn scene_measure(s: &mut State) {
    scene_live(s);
    let selected = s.doc.editor.selection().key();
    let page = s.active_page();
    let sibling = selected
        .and_then(|sel| {
            let parent = s.parent_of(sel)?;
            s.doc
                .editor
                .children(parent)
                .into_iter()
                .find(|&child| child != sel)
        })
        .or_else(|| {
            let page = page?;
            let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
            rects
                .into_iter()
                .map(|r| r.node)
                .find(|&n| Some(n) != selected && n != page)
        });
    s.alt_held = true;
    s.hovered_node = sibling;
    s.edits += 1;
}

/// D-02: Create account onboarding view rendered live.
pub(crate) fn scene_onboarding_create(s: &mut State) {
    scene_live(s);
    s.onboarding = crate::onboarding::OnboardingStep::CreateAccount;
    s.onboarding_email.text = "ada@freshdesign.ai".to_owned();
    s.edits += 1;
}

/// D-03: First-run welcome onboarding modal rendered live.
pub(crate) fn scene_onboarding_welcome(s: &mut State) {
    scene_live(s);
    s.onboarding =
        crate::onboarding::OnboardingStep::Welcome(crate::onboarding::WelcomeStep::DesignIsCode);
    s.edits += 1;
}

/// D-04b: Agent connected onboarding modal after live MCP handshake calls.
pub(crate) fn scene_onboarding_connected(s: &mut State) {
    scene_live(s);
    s.onboarding = crate::onboarding::OnboardingStep::ConnectAgent;
    s.record_agent_handshake("list_frames", "file: Checkout flow", 4);
    s.record_agent_handshake("get_node", "frame: Checkout", 2);
    s.record_agent_handshake("set_styles", "node: Pay button", 6);
}
