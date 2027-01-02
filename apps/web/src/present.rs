//! Web shell presentation mode (0048).
//!
//! Plays interactive prototype flows directly inside the browser shell over
//! `client::proto::{Graph, Session, FireOutcome}` and `doc::proto::{Trigger, OverlayPos}`.
//! Viewport and overlay view construction live in [`present_view`].

use client::proto::{FireOutcome, Graph, Session};
use client::{Editor, ROOT};
use crdt::NodeId;
use doc::proto::{Action, Trigger};
use rune::{Key, KeyEvent};

use crate::State;

pub(crate) use crate::present_view::overlay_live;

/// Device presets available in the presentation chrome bar.
pub(crate) const DEVICES: [(&str, f32, f32); 3] = [
    ("Desktop", 1440.0, 900.0),
    ("Tablet", 768.0, 1024.0),
    ("Mobile", 390.0, 844.0),
];

/// Active presentation-mode session owned by [`State`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    pub session: Session,
    pub start_frame: NodeId,
    pub device: usize,
    pub last_url: Option<String>,
}

/// One interactive hotspot extracted from a frame or overlay subtree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hotspot {
    pub node: NodeId,
    pub label: String,
    pub summary: String,
    pub is_url: bool,
    pub fixed: bool,
}

/// Resolve the starting frame: the selected frame (or enclosing frame of the
/// selected node), else the first frame root on the active page, else the first
/// frame root in the document.
#[must_use]
pub(crate) fn resolve_start_frame(editor: &Editor, graph: &Graph) -> Option<NodeId> {
    let roots = graph.frame_roots();
    let doc = editor.document();
    let selected = editor.selection().key();

    if let Some(node) = selected {
        let mut cursor = Some(node);
        while let Some(id) = cursor {
            if roots.contains(&id) {
                return Some(id);
            }
            cursor = doc
                .placement(id)
                .map(|(parent, _)| parent)
                .filter(|parent| *parent != ROOT);
        }
    }

    let pages = client::page::all(editor);
    if !pages.is_empty() {
        let active_page = selected
            .and_then(|node| {
                let mut cursor = Some(node);
                while let Some(id) = cursor {
                    if pages.contains(&id) {
                        return Some(id);
                    }
                    cursor = doc
                        .placement(id)
                        .map(|(parent, _)| parent)
                        .filter(|parent| *parent != ROOT);
                }
                None
            })
            .unwrap_or(pages[0]);

        if let Some(first_on_page) = editor
            .children(active_page)
            .into_iter()
            .find(|id| roots.contains(id))
        {
            return Some(first_on_page);
        }
    }

    roots.first().copied()
}

/// Collect clickable hotspots for every node inside `surface` carrying `prop:interactions`.
#[must_use]
pub(crate) fn hotspots_in(editor: &Editor, graph: &Graph, surface: NodeId) -> Vec<Hotspot> {
    let doc = editor.document();
    graph
        .subtree(surface)
        .into_iter()
        .filter_map(|node| {
            let list = graph.interactions(node);
            if list.is_empty() {
                return None;
            }
            let primary = list
                .iter()
                .find(|i| i.trigger == Trigger::Click)
                .unwrap_or(&list[0]);
            let label = node_label(editor, node);
            let summary = action_summary(editor, &primary.action);
            let is_url = matches!(primary.action, Action::Url(_));
            Some(Hotspot {
                node,
                label,
                summary,
                is_url,
                fixed: graph.is_fixed(node)
                    || doc
                        .get(node, client::proto::FIXED_KEY)
                        .is_some_and(|raw| doc::jsx::unquote(raw) == "true"),
            })
        })
        .collect()
}

pub(crate) fn node_label(editor: &Editor, node: NodeId) -> String {
    let doc = editor.document();
    doc.get(node, client::tree::NAME)
        .or_else(|| doc.get(node, client::tree::TAG))
        .map_or_else(|| format!("Node {node}"), ToOwned::to_owned)
}

fn action_summary(editor: &Editor, action: &Action) -> String {
    match action {
        Action::Navigate(id) => format!("Go to {}", node_label(editor, *id)),
        Action::Overlay(id) => format!("Open {}", node_label(editor, *id)),
        Action::Close => "Close overlay".to_owned(),
        Action::Back => "Go back".to_owned(),
        Action::Url(url) => format!("Open {url}"),
    }
}

pub(crate) fn frame_size_of(editor: &Editor, frame: NodeId, fallback: (f32, f32)) -> (f32, f32) {
    let theme = client::theme::of(editor);
    let rects = client::layout::solve(
        editor,
        frame,
        client::layout::Space::Content,
        doc::resolve::Active::default(),
        &theme,
    );
    if let Some(r) = rects.into_iter().find(|r| r.node == frame)
        && r.w >= 64.0
        && r.h >= 64.0
    {
        return (r.w, r.h);
    }
    fallback
}

impl State {
    /// Start presentation mode from the selected frame or first frame root on
    /// the active page.
    pub fn start_presentation(&mut self) -> bool {
        let graph = Graph::from_document(self.live.editor.document());
        let Some(frame) = resolve_start_frame(&self.live.editor, &graph) else {
            return false;
        };
        let mut session = Session::new(graph);
        if session.start(frame).is_err() {
            return false;
        }
        self.presentation = Some(Presentation {
            session,
            start_frame: frame,
            device: 0,
            last_url: None,
        });
        true
    }

    /// Exit presentation mode.
    pub fn exit_presentation(&mut self) -> bool {
        self.presentation.take().is_some()
    }

    /// Restart presentation mode at its initial frame.
    pub fn restart_presentation(&mut self) -> bool {
        let Some(pres) = self.presentation.as_mut() else {
            return false;
        };
        let target = pres.start_frame;
        if pres.session.start(target).is_ok() {
            pres.last_url = None;
            return true;
        }
        false
    }

    /// Pop the top overlay or step back one frame on the back stack.
    pub fn back_presentation(&mut self) -> bool {
        let Some(pres) = self.presentation.as_mut() else {
            return false;
        };
        let outcome = pres.session.back();
        if !matches!(outcome, FireOutcome::NoMatch) {
            pres.last_url = None;
            return true;
        }
        false
    }

    /// Handle Escape: close the top overlay if one is open, else exit presentation.
    pub fn escape_presentation(&mut self) -> bool {
        let Some(pres) = self.presentation.as_mut() else {
            return false;
        };
        match pres.session.escape() {
            FireOutcome::Exit => {
                self.presentation = None;
                true
            }
            FireOutcome::ClosedOverlay { .. } => {
                pres.last_url = None;
                true
            }
            _ => false,
        }
    }

    /// Dismiss the top overlay on an outside click when `close_outside` is enabled.
    pub fn outside_click_overlay(&mut self) -> bool {
        let Some(pres) = self.presentation.as_mut() else {
            return false;
        };
        if pres.session.outside_click().is_some() {
            pres.last_url = None;
            return true;
        }
        false
    }

    /// Click a hotspot node inside the active frame or overlay, firing
    /// `session.fire_on(node, &Trigger::Click)`.
    pub fn click_hotspot(&mut self, node: NodeId) -> Option<FireOutcome> {
        let pres = self.presentation.as_mut()?;
        let outcome = pres.session.fire_on(node, &Trigger::Click).ok()?;
        apply_outcome(self, outcome)
    }

    /// Fire a keyboard trigger on the active surface.
    pub fn fire_presentation_trigger(&mut self, trigger: &Trigger) -> Option<FireOutcome> {
        let pres = self.presentation.as_mut()?;
        let outcome = pres.session.fire(trigger).ok()?;
        apply_outcome(self, outcome)
    }

    /// Cycle through `Desktop`, `Tablet`, and `Mobile` viewport presets.
    pub fn cycle_presentation_device(&mut self) {
        if let Some(pres) = self.presentation.as_mut() {
            pres.device = (pres.device + 1) % DEVICES.len();
        }
    }
}

fn apply_outcome(state: &mut State, outcome: FireOutcome) -> Option<FireOutcome> {
    match &outcome {
        FireOutcome::OpenUrl(url) => {
            if let Some(pres) = state.presentation.as_mut() {
                pres.last_url = Some(url.clone());
            }
        }
        FireOutcome::Navigated { .. }
        | FireOutcome::OpenedOverlay(_)
        | FireOutcome::ClosedOverlay { .. }
        | FireOutcome::WentBack { .. } => {
            if let Some(pres) = state.presentation.as_mut() {
                pres.last_url = None;
            }
        }
        FireOutcome::Exit => {
            state.presentation = None;
        }
        FireOutcome::NoMatch => {}
    }
    Some(outcome)
}

/// Handle keyboard navigation while presentation mode is active.
///
/// Returns `None` when presentation mode is inactive so editor keys run normally.
/// While presenting, claims `Escape` (close top overlay or exit), `Left` (back),
/// `R` (restart), and any authored `Trigger::Key` interaction without leaking
/// keys into the underlying editor.
pub(crate) fn on_key(s: &mut State, k: &KeyEvent) -> Option<bool> {
    s.presentation.as_ref()?;
    match &k.key {
        Key::Escape => Some(s.escape_presentation()),
        Key::Left => {
            s.back_presentation();
            Some(true)
        }
        Key::Text(t)
            if t.eq_ignore_ascii_case("r") && !k.mods.cmd && !k.mods.ctrl && !k.mods.alt =>
        {
            s.restart_presentation();
            Some(true)
        }
        other => {
            let key_name = match other {
                Key::Enter => Some("Enter"),
                Key::Text(t) if t == " " && !k.mods.cmd && !k.mods.ctrl && !k.mods.alt => {
                    Some("Space")
                }
                Key::Text(t) if !k.mods.cmd && !k.mods.ctrl && !k.mods.alt => Some(t.as_str()),
                _ => None,
            };
            if let Some(name) = key_name
                && let Some(outcome) = s.fire_presentation_trigger(&Trigger::Key(name.to_owned()))
            {
                return Some(!matches!(outcome, FireOutcome::NoMatch));
            }
            Some(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present_view::{
        HAlign, OverlayModel, OverlayPlacement, VAlign, build_overlay, fitted_frame_size,
        placement_for,
    };
    use client::proto::{add_interaction, set_fixed};
    use client::tree::{NAME, TAG};
    use client::{Command, Editor, Place};
    use crdt::Op;
    use doc::proto::{Interaction, OverlayPos};
    use rune::Mods;
    use ui::tokens::Palette;

    fn run_insert(editor: &mut Editor, parent: NodeId, name: &str, tag: &str) -> NodeId {
        let applied = editor
            .run(Command::Insert {
                parent,
                place: Place::Last,
                props: vec![
                    (NAME.to_owned(), name.to_owned()),
                    (TAG.to_owned(), tag.to_owned()),
                ],
            })
            .expect("insert node");
        applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("inserted id")
    }

    struct Fixture {
        state: State,
        page2: NodeId,
        home: NodeId,
        checkout: NodeId,
        page2_frame: NodeId,
        modal: NodeId,
        locked_modal: NodeId,
        nav_btn: NodeId,
        back_btn: NodeId,
        overlay_btn: NodeId,
        locked_overlay_btn: NodeId,
        close_btn: NodeId,
        url_btn: NodeId,
    }

    fn fixture() -> Fixture {
        let mut editor = Editor::new(1);
        let page1 = editor
            .run(client::page::create("Main"))
            .expect("page1")
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("page1 id");
        let page2 = editor
            .run(client::page::create("Secondary"))
            .expect("page2")
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("page2 id");

        let home = run_insert(&mut editor, page1, "Home", "div");
        let checkout = run_insert(&mut editor, page1, "Checkout", "div");
        let modal = run_insert(&mut editor, page1, "Confirm Sheet", "div");
        let locked_modal = run_insert(&mut editor, page1, "Locked Dialog", "div");
        let page2_frame = run_insert(&mut editor, page2, "Settings", "div");

        let nav_btn = run_insert(&mut editor, home, "Go to Checkout", "button");
        let back_btn = run_insert(&mut editor, checkout, "Back to Home", "button");
        let overlay_btn = run_insert(&mut editor, checkout, "Open Confirm", "button");
        let locked_overlay_btn = run_insert(&mut editor, checkout, "Open Locked", "button");
        let close_btn = run_insert(&mut editor, modal, "Dismiss", "button");
        let url_btn = run_insert(&mut editor, home, "Docs Link", "a");

        let wire = |ed: &mut Editor, node: NodeId, ix: Interaction| {
            let cmd = add_interaction(ed, node, ix).expect("valid interaction");
            ed.run(cmd).expect("apply interaction");
        };

        wire(
            &mut editor,
            nav_btn,
            Interaction::new(Trigger::Click, Action::Navigate(checkout)),
        );
        wire(
            &mut editor,
            back_btn,
            Interaction::new(Trigger::Click, Action::Back),
        );

        let mut ov_ix = Interaction::new(Trigger::Click, Action::Overlay(modal));
        ov_ix.pos = OverlayPos::Bottom;
        ov_ix.scrim = true;
        ov_ix.close_outside = true;
        wire(&mut editor, overlay_btn, ov_ix);

        let mut locked_ix = Interaction::new(Trigger::Click, Action::Overlay(locked_modal));
        locked_ix.pos = OverlayPos::Center;
        locked_ix.scrim = true;
        locked_ix.close_outside = false;
        wire(&mut editor, locked_overlay_btn, locked_ix);

        wire(
            &mut editor,
            close_btn,
            Interaction::new(Trigger::Click, Action::Close),
        );
        wire(
            &mut editor,
            url_btn,
            Interaction::new(
                Trigger::Click,
                Action::Url("https://freshdesign.ai/docs".to_owned()),
            ),
        );

        let fixed_cmd = set_fixed(&editor, nav_btn, true);
        editor.run(fixed_cmd).expect("apply fixed");

        editor.selection_mut().select(nav_btn);
        let state = State {
            live: client::Live::new(editor, crate::Wire::default(), "loopback".to_owned()),
            presentation: None,
        };
        Fixture {
            state,
            page2,
            home,
            checkout,
            page2_frame,
            modal,
            locked_modal,
            nav_btn,
            back_btn,
            overlay_btn,
            locked_overlay_btn,
            close_btn,
            url_btn,
        }
    }

    fn key_event(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn start_navigate_back_restart_and_url_flow() {
        let mut f = fixture();
        assert!(f.state.start_presentation());

        let pres = f.state.presentation.as_ref().expect("presenting");
        assert_eq!(pres.session.current(), Some(f.home));
        assert!(pres.session.back_stack().is_empty());

        let hs = hotspots_in(&f.state.live.editor, pres.session.graph(), f.home);
        assert_eq!(hs.len(), 2);
        assert!(hs.iter().any(|h| h.node == f.nav_btn && h.fixed));
        assert!(hs.iter().any(|h| h.node == f.url_btn && h.is_url));

        // Clicking an external URL hotspot records the safe URL.
        let outcome = f.state.click_hotspot(f.url_btn);
        assert_eq!(
            outcome,
            Some(FireOutcome::OpenUrl(
                "https://freshdesign.ai/docs".to_owned()
            ))
        );
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .and_then(|p| p.last_url.as_deref()),
            Some("https://freshdesign.ai/docs")
        );

        // Clicking the navigation hotspot moves to Checkout and pushes Home to back stack.
        let nav = f.state.click_hotspot(f.nav_btn);
        assert!(matches!(
            nav,
            Some(FireOutcome::Navigated { from, to, .. }) if from == f.home && to == f.checkout
        ));
        let pres = f.state.presentation.as_ref().expect("presenting");
        assert_eq!(pres.session.current(), Some(f.checkout));
        assert_eq!(pres.session.back_stack(), &[f.home]);
        assert_eq!(pres.last_url, None);

        // Hotspot with Action::Back pops back to Home.
        let back = f.state.click_hotspot(f.back_btn);
        assert_eq!(
            back,
            Some(FireOutcome::WentBack {
                from: f.checkout,
                to: Some(f.home),
            })
        );
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .and_then(|p| p.session.current()),
            Some(f.home)
        );

        // Navigate again, then Left arrow steps back via session.back().
        assert!(f.state.click_hotspot(f.nav_btn).is_some());
        assert_eq!(on_key(&mut f.state, &key_event(Key::Left)), Some(true));
        let pres = f.state.presentation.as_ref().expect("presenting");
        assert_eq!(pres.session.current(), Some(f.home));
        assert!(pres.session.back_stack().is_empty());

        // Navigate again, then press R to restart at the initial frame.
        assert!(f.state.click_hotspot(f.nav_btn).is_some());
        assert_eq!(
            on_key(&mut f.state, &key_event(Key::Text("r".to_owned()))),
            Some(true)
        );
        let pres = f.state.presentation.as_ref().expect("presenting");
        assert_eq!(pres.session.current(), Some(f.home));
        assert!(pres.session.back_stack().is_empty());
    }

    #[test]
    fn start_falls_back_to_first_frame_on_active_page() {
        let mut f = fixture();
        f.state.live.editor.selection_mut().select(f.page2);
        assert!(f.state.start_presentation());
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .and_then(|p| p.session.current()),
            Some(f.page2_frame)
        );
    }

    #[test]
    fn overlays_open_close_via_outside_click_close_action_and_escape_exits() {
        let mut f = fixture();
        assert!(f.state.start_presentation());
        assert!(f.state.click_hotspot(f.nav_btn).is_some());

        // Open overlay from Checkout.
        let opened = f.state.click_hotspot(f.overlay_btn);
        assert!(matches!(opened, Some(FireOutcome::OpenedOverlay(_))));
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .map(|p| p.session.overlays().len()),
            Some(1)
        );

        // Dismiss via outside click when close_outside is true.
        assert!(f.state.outside_click_overlay());
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .map(|p| p.session.overlays().len()),
            Some(0)
        );

        // Locked overlay (close_outside = false) ignores outside click, closes on Escape.
        assert!(f.state.click_hotspot(f.locked_overlay_btn).is_some());
        assert!(!f.state.outside_click_overlay());
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .and_then(|p| p.session.top_overlay())
                .map(|o| o.node),
            Some(f.locked_modal)
        );
        assert_eq!(on_key(&mut f.state, &key_event(Key::Escape)), Some(true));
        assert!(
            f.state
                .presentation
                .as_ref()
                .expect("still presenting")
                .session
                .overlays()
                .is_empty()
        );

        // Re-open and dismiss via hotspot Action::Close inside the overlay.
        assert!(f.state.click_hotspot(f.overlay_btn).is_some());
        let closed = f.state.click_hotspot(f.close_btn);
        assert_eq!(closed, Some(FireOutcome::ClosedOverlay { node: f.modal }));
        assert_eq!(
            f.state
                .presentation
                .as_ref()
                .map(|p| p.session.overlays().len()),
            Some(0)
        );

        // Re-open, first Escape closes overlay without exiting, second Escape exits.
        assert!(f.state.click_hotspot(f.overlay_btn).is_some());
        assert_eq!(on_key(&mut f.state, &key_event(Key::Escape)), Some(true));
        let pres = f.state.presentation.as_ref().expect("still presenting");
        assert!(pres.session.overlays().is_empty());
        assert_eq!(pres.session.current(), Some(f.checkout));

        assert_eq!(on_key(&mut f.state, &key_event(Key::Escape)), Some(true));
        assert!(f.state.presentation.is_none());
    }

    #[test]
    fn dark_and_light_overlay_views_build_without_panicking() {
        let mut f = fixture();
        assert!(f.state.start_presentation());
        assert!(f.state.click_hotspot(f.nav_btn).is_some());
        assert!(f.state.click_hotspot(f.overlay_btn).is_some());

        let pres = f.state.presentation.as_ref().expect("presenting");
        for dark in [true, false] {
            let p = Palette::new(dark);
            let _live = overlay_live(&f.state, pres, p);

            let empty_model = OverlayModel {
                interactive: false,
                frame_title: "Home",
                frame_size: (390.0, 844.0),
                device_label: "Mobile 390x844",
                can_go_back: false,
                hotspots: &[],
                last_url: Some("https://freshdesign.ai"),
                overlays: &[],
            };
            let _static_view = build_overlay(&empty_model, p);
        }
    }

    #[test]
    fn placement_and_fitted_size_cover_all_positions() {
        assert_eq!(
            placement_for(OverlayPos::Center),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Top),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::Start,
                fill_width: true,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Bottom),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::End,
                fill_width: true,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Left),
            OverlayPlacement {
                h_align: HAlign::Start,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: true,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Right),
            OverlayPlacement {
                h_align: HAlign::End,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: true,
            }
        );
        assert_eq!(
            fitted_frame_size((390.0, 844.0), (1100.0, 620.0)),
            (286.0, 620.0)
        );
        assert_eq!(
            fitted_frame_size((1440.0, 900.0), (1100.0, 620.0)),
            (992.0, 620.0)
        );
        assert_eq!(fitted_frame_size((0.0, 0.0), (800.0, 600.0)), (1.0, 1.0));
    }
}
