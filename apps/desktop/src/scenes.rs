//! What each capture is.
//!
//! Split from `live.rs` at the 800-line cap. Every function here is a
//! `fn(&mut State)` the `scenes!` macro names, and each exists so a claim in a
//! pull request is a screenshot someone can reproduce rather than a sentence.
//!
//! **They drive `navigate` with the keys a person would press.** A scene that
//! wrote state directly would capture a picture of a document and prove nothing
//! about the path that produces it — which is the difference between evidence
//! and decoration.

use rune::Key;

use crate::State;
use crate::inspector::{Field, Focus, focus_rows};

/// Scene setup: the live editor as it opens.
pub(crate) fn scene_live(s: &mut State) {
    s.live = true;
}

/// Scene setup: a node mid-drag, with the line that says where it will land.
///
/// **Driven through the same three calls the canvas handlers make**, not by
/// writing a drag into the state: a scene that set `Drag::Move` itself would
/// photograph the line without proving the gesture produces it. The press
/// point and the pointer are the real ones, in slot points.
fn scene_dragging(s: &mut State) {
    scene_live(s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.canvas_slot = (936.0, 850.0);

    // The button the seed selects, and the top edge of the panel above it.
    let Some(node) = s.doc.editor.selection().key() else {
        return;
    };
    let Some(page) = s.active_page() else {
        return;
    };
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let Some(from) = rects.iter().find(|r| r.node == node).copied() else {
        return;
    };
    let inset = crate::document_scene::INSET;
    let press = (from.x + inset + from.w / 2.0, from.y + inset + from.h / 2.0);
    // The sibling above it, aimed at its top edge so the drop is "before".
    let Some(above) = s
        .doc
        .editor
        .document()
        .placement(node)
        .map(|(parent, _)| parent)
        .map(|parent| s.doc.editor.children(parent))
        .and_then(|siblings| {
            let at = siblings.iter().position(|child| *child == node)?;
            siblings.get(at.checked_sub(1)?).copied()
        })
        .and_then(|sibling| rects.iter().find(|r| r.node == sibling).copied())
    else {
        return;
    };
    let target = (above.x + inset + above.w / 2.0, above.y + inset + 6.0);

    s.pointer = Some(press);
    s.begin_drag(press.0, press.1);
    s.drag_by(target.0 - press.0, target.1 - press.1);
}

/// Scene setup: a document with two pages, showing the second.
///
/// **D-25's list, with a document behind it.** It was one dimmed row for as
/// long as the editor existed, because the model had no page in it (D-100).
fn scene_pages(s: &mut State) {
    scene_live(s);
    if let Some(first) = s.active_page() {
        let _ = s
            .doc
            .run(client::page::rename(first, "Desktop"))
            .map(|applied| s.agent.record(&applied.ops));
    }
    s.new_page();
    s.insert_frame(390.0, 844.0);
    if let Some(page) = s.active_page() {
        let _ = s
            .doc
            .run(client::page::rename(page, "Mobile"))
            .map(|applied| s.agent.record(&applied.ops));
    }
}

/// Scene setup: the shortcuts sheet, over the editor.
///
/// **The editor's half of it is the half that was unreachable.** `⌘/` was
/// resolved inside the dashboard's own table, which the key handler consults
/// only on the dashboard, so the one binding somebody reaches for when they
/// are lost did nothing where the keys actually are.
fn scene_shortcuts(s: &mut State) {
    scene_live(s);
    s.shortcuts_open = true;
}

/// Scene setup: a layer being renamed in place, in the rail and the header.
///
/// Driven through `rename_visible`, which is what a double-click on a row
/// calls: a scene that set `renaming` itself would photograph the field
/// without proving a double-click opens it.
fn scene_renaming(s: &mut State) {
    scene_live(s);
    s.rename_visible(2);
}

/// Scene setup: a resize that has caught a sibling's edge, with its guide.
///
/// Driven through `begin_drag` and `drag_by`, like the drag scene: the snap
/// has to be the one the gesture produces, not one written into the state.
fn scene_snapping(s: &mut State) {
    scene_live(s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.canvas_slot = (936.0, 850.0);

    // A node sharing a left edge with a wider sibling, which is the pair a
    // width snap needs: its right edge has somewhere to land. Picked by shape
    // rather than by name, because the seed is a real document and a name
    // would break the moment it changed.
    let Some(page) = s.active_page() else {
        return;
    };
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let Some((node, gap)) = rects.iter().find_map(|rect| {
        let (parent, _) = s.doc.editor.document().placement(rect.node)?;
        let widest = s
            .doc
            .editor
            .children(parent)
            .into_iter()
            .filter(|child| *child != rect.node)
            .filter_map(|child| rects.iter().find(|r| r.node == child))
            .filter(|other| (other.x - rect.x).abs() < 1.0)
            .map(|other| other.w)
            .fold(0.0_f32, f32::max);
        (widest > rect.w + 8.0).then_some((rect.node, widest - rect.w))
    }) else {
        return;
    };

    s.doc.editor.selection_mut().select(node);
    let Some(rect) = s.selection_rect() else {
        return;
    };
    // Stop four points short of the sibling's edge, so the snap closes the gap.
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3 / 2.0);
    s.drag_by(gap - 4.0, 0.0);
}

/// Scene setup: the live editor after an edit that reflows the page.
///
/// Drives [`crate::navigate`] with the same keys a person would press rather
/// than writing the result into the state directly — a scene that set the class
/// itself would capture a picture of the document and prove nothing about the
/// command path it exists to show.
///
/// It selects the **page** and widens its gap, because that is an edit whose
/// effect is a reflow: every child below moves. Padding on the button the seed
/// opens with is a real edit and a boring screenshot — the button has no
/// children to push around.
/// Tab until the focus is on the row `want` picks out.
///
/// Counting keypresses was wrong twice before this existed: the focus order
/// depends on how many variant axes the selected component declares, so a
/// scene that pressed Tab five times silently moved to a different control the
/// moment a component gained an axis. Naming the row is the only version that
/// stays true.
fn tab_to(s: &mut State, want: &Focus) -> bool {
    let rows = focus_rows(&s.doc.editor);
    let Some(at) = rows.iter().position(|f| f == want) else {
        return false;
    };
    for _ in 0..=rows.len() {
        if s.field == at {
            return true;
        }
        crate::navigate(s, &Key::Tab);
    }
    false
}

/// Scene setup: the selected instance, with an override on it.
///
/// The override is applied **first** so the captures that follow show it
/// surviving rather than merely existing. Driven through `navigate` with the
/// keys a person would press — a scene that wrote the props itself would be a
/// picture of a document and no evidence about the path that produces it.
pub(crate) fn scene_overridden(s: &mut State) {
    scene_live(s);
    // **Height, not padding.** Padding on a button with no children is a real,
    // undoable override and an identical picture — the same trap the Auto
    // Layout scenes fell into. A capture that cannot show the thing it is
    // captioned with is worse than no capture.
    if tab_to(s, &Focus::Layout(Field::Height)) {
        for _ in 0..5 {
            crate::navigate(s, &Key::Text("]".into()));
        }
    }
}

/// The same instance, overridden and then flipped to its other variant.
pub(crate) fn scene_variant(s: &mut State) {
    scene_overridden(s);
    if tab_to(s, &Focus::Variant("variant".to_string())) {
        crate::navigate(s, &Key::Text("]".into()));
    }
}

/// The same instance, overridden and then swapped to another component.
pub(crate) fn scene_swapped(s: &mut State) {
    scene_overridden(s);
    crate::navigate(s, &Key::Text("s".into()));
}

/// Scene setup: the same document, in the document's dark mode.
///
/// The editor's chrome is left alone on purpose. The pair of captures this
/// produces is the whole argument: one file, two modes, and the chrome
/// identical across both because artwork does not follow the app theme.
pub(crate) fn scene_mode(s: &mut State) {
    scene_live(s);
    crate::navigate(s, &Key::Text("m".into()));
}

/// Scene setup: a variable edited, repainting every node that uses it.
pub(crate) fn scene_variable(s: &mut State) {
    scene_live(s);
    // **The swatch, not a key.** `v` cycled the brand variable until it became
    // paste, like everywhere else; the capability moved to the control in the
    // inspector that was always meant to carry it.
    let theme = crate::document::theme(&s.doc.editor);
    if let Some((_, token, _)) = crate::document::brand_token(&theme, s.active()) {
        s.cycle_token(&token);
    }
}

pub(crate) fn scene_edited(s: &mut State) {
    scene_live(s);
    // Up to the top of the tree. It clamps, so overshooting is safe and the
    // count does not have to track the seed's depth.
    for _ in 0..16 {
        crate::navigate(s, &Key::Up);
    }
    crate::navigate(s, &Key::Tab); // Direction -> Gap
    for _ in 0..5 {
        crate::navigate(s, &Key::Text("]".into()));
    }
}

/// D-01 as the app actually opens it: the gate, nobody signed in.
///
/// A scene rather than the default state, because the default runs `setup`,
/// which reaches the network — a capture must not depend on what production
/// answers while it is being taken.
pub(crate) fn scene_signin(s: &mut State) {
    s.signin = true;
    s.auth = crate::signin::SignIn::Idle;
    s.auth_rx = None;
    // A capture must not depend on what production answers while it is taken.
    s.auth_auto = false;
}

/// Waiting on the browser. The state a person stares at while they type a
/// password somewhere else, so it has to say something.
pub(crate) fn scene_signin_waiting(s: &mut State) {
    scene_signin(s);
    s.auth = crate::signin::SignIn::Waiting;
}

/// Sign-in refused. Worth a scene of its own: an error state nobody has
/// looked at is an error state nobody has designed.
pub(crate) fn scene_signin_failed(s: &mut State) {
    scene_signin(s);
    s.auth = crate::signin::SignIn::describe(&crate::auth::AuthError::Server(
        "invalid_grant".to_owned(),
    ));
}

/// The splash, posed at one moment of its beat.
///
/// **Six captures of one second**, because that second is the screen. A single
/// "splash" screenshot would show one frame of an animation and say nothing
/// about the four beats either side of it — and the beats are what was designed.
///
/// The pose is set rather than played. `Splash::at` leaves the clock stopped, so
/// these render identically on any machine; a scene that let the animation run
/// would capture whatever that machine managed between launching and snapping,
/// which is the trap six sign-in scenes already fell into (`main.rs`,
/// `auth_auto`).
fn scene_splash_at(s: &mut State, splash: crate::splash::Splash) {
    s.signin = true;
    s.splash_on = true;
    s.splash = splash;
    // The status line reads the sign-in state, so a capture that reached the
    // network would caption itself differently on each run.
    s.auth = crate::signin::SignIn::Waiting;
    s.auth_rx = None;
    s.auth_auto = false;
}

/// The outline, roughly halfway round, with no paint in it yet. The pen-tool
/// moment, and the reason the mark is geometry rather than a PNG.
pub(crate) fn scene_splash_trace(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::at(0.34));
}

/// The outline closed and the gradients flooding in behind it.
pub(crate) fn scene_splash_fill(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::at(0.66));
}

/// Selected: the crop marks landing around the finished mark.
pub(crate) fn scene_splash_select(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::at(0.92));
}

/// The whole lockup, at rest. The frame a reviewer will compare to the icon.
pub(crate) fn scene_splash(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::at(1.45));
}

/// Mid hand-off: the marks sweeping out, the lockup shrinking toward the size
/// D-01 is about to draw it at.
pub(crate) fn scene_splash_leaving(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::leaving_at(1.45, 0.12));
}

/// Launch with nothing to restore, so the status line says so.
///
/// A separate scene because this is the string a first-time user reads, and
/// the one the old screen got wrong — it told them to finish in a browser that
/// had never been opened.
pub(crate) fn scene_splash_ready(s: &mut State) {
    scene_splash_at(s, crate::splash::Splash::at(1.45));
    s.auth = crate::signin::SignIn::Idle;
}

/// A workspace to draw the dashboard from.
///
/// **Not the gallery's fixture.** D-06 in the gallery is a picture of the
/// screen; these scenes are the screen itself, drawn from the same shape
/// `GET /files` returns — which is what makes a capture of it evidence that
/// the live path renders rather than evidence that a constant does.
fn workspace() -> crate::api::Workspace {
    crate::api::Workspace {
        me: crate::api::Me {
            name: Some("Puru Dahal".to_owned()),
            workspace: Some("Puru's workspace".to_owned()),
            plan: Some("Free".to_owned()),
            email: Some("puru@dahal.me".to_owned()),
            workspace_id: Some("org_1".to_owned()),
        },
        // Two, not one: with a single project a file's menu can only ever
        // offer *Move out*, and a capture of it would be evidence that the
        // *Move to* branch draws when it has never been drawn.
        projects: vec![
            crate::api::Project {
                id: "fold_1".to_owned(),
                name: "Drafts".to_owned(),
            },
            crate::api::Project {
                id: "fold_2".to_owned(),
                name: "Checkout flow".to_owned(),
            },
        ],
        files: ["Inventive quartz", "Unique zenith", "Optimistic castle"]
            .iter()
            .enumerate()
            .map(|(i, name)| crate::api::FileRow {
                id: format!("file_{i}"),
                name: (*name).to_owned(),
                project: Some("fold_1".to_owned()),
                // Fixed, never `now()`: a capture whose text changes with the
                // clock is a capture that can never be diffed.
                updated_at: 1_798_000_000 - (i as u64 * 7_200),
            })
            .collect(),
    }
}

/// D-06, from a workspace. **Where sign-in lands** (D-087).
pub(crate) fn scene_home(s: &mut State) {
    s.signin = false;
    // Through `snapshot`, not straight at `workspace`: that field is derived
    // from the fold now (D-093), and anything that refolds would wipe a scene
    // that had written it directly.
    s.snapshot(workspace());
    s.file = s.workspace.files.first().cloned();
    s.place = crate::Place::Dashboard;
    // Fixed, so `Edited` reads the same in every capture forever.
    s.now = 1_798_010_000;
    // `Shared with` draws the workspace's members on every row.
    s.members = vec![
        crate::team::Member {
            id: "usr_fixture_1".to_owned(),
            name: "Puru Dahal".to_owned(),
            email: "puru@dahal.me".to_owned(),
            role: "owner".to_owned(),
            role_label: "Owner".to_owned(),
        },
        crate::team::Member {
            id: "usr_fixture_2".to_owned(),
            name: "Maya Krishnan".to_owned(),
            email: "maya@dahal.me".to_owned(),
            role: "admin".to_owned(),
            role_label: "Can edit".to_owned(),
        },
    ];
}

/// The same screen for an account whose project has nothing in it.
pub(crate) fn scene_home_empty(s: &mut State) {
    scene_home(s);
    s.workspace.files.clear();
    s.file = None;
}

/// **D-06a** — the workspace switcher, open, with somewhere else to go.
pub(crate) fn scene_switcher(s: &mut State) {
    scene_home(s);
    s.memberships = vec![
        crate::auth::Membership {
            id: "org_1".to_owned(),
            name: "Puru's workspace".to_owned(),
            role: "owner".to_owned(),
        },
        crate::auth::Membership {
            id: "org_2".to_owned(),
            name: "Payments team".to_owned(),
            role: "member".to_owned(),
        },
    ];
    s.menu = Some(crate::manage::Menu::Workspace);
}

/// **D-06b** — one file chosen, with what can be done to it.
pub(crate) fn scene_selection(s: &mut State) {
    scene_home(s);
    s.workspace.projects.push(crate::api::Project {
        id: "fold_2".to_owned(),
        name: "Product".to_owned(),
    });
    s.selection = s.workspace.files.first().map(|f| f.id.clone());
}

/// **D-07** — the same files as a table.
pub(crate) fn scene_list(s: &mut State) {
    scene_home(s);
    s.list = true;
}

/// **D-12** — the trash, with the retention banner and a way back.
pub(crate) fn scene_archive(s: &mut State) {
    scene_home(s);
    s.shelf = crate::manage::Shelf::Archive;
    s.archive = vec![crate::api::FileRow {
        id: "file_9".to_owned(),
        name: "Old pricing page".to_owned(),
        project: None,
        updated_at: 1_797_000_000,
    }];
}

/// **D-10** — a search, and what it matched.
pub(crate) fn scene_search(s: &mut State) {
    scene_home(s);
    let found = s.workspace.files.first().cloned().into_iter().collect();
    s.found = Some(("quartz".to_owned(), found));
}

/// **D-61** — the account, reached from the rail.
pub(crate) fn scene_settings(s: &mut State) {
    scene_home(s);
    s.place = crate::Place::Settings;
}

/// **D-14** — members and seats, reached from the rail's invite card.
pub(crate) fn scene_invite(s: &mut State) {
    scene_home(s);
    s.place = crate::Place::Invite;
}

/// The table ordered by name instead of by time.
pub(crate) fn scene_sorted(s: &mut State) {
    scene_list(s);
    s.sort_by(crate::manage::Sort::Name);
}

/// The rail's account menu, open.
pub(crate) fn scene_account(s: &mut State) {
    scene_home(s);
    s.menu = Some(crate::manage::Menu::Account);
}

/// A file's context menu, where a right-click on the first card opens it.
///
/// The point is the card's own, so the capture shows the menu where a person
/// would actually have put it rather than floating in the corner.
pub(crate) fn scene_menu_file(s: &mut State) {
    scene_home(s);
    let id = s.workspace.files[0].id.clone();
    s.open_context(crate::manage::Menu::File(
        id,
        crate::manage::At::Point([420.0, 300.0, 0.0, 0.0]),
    ));
}

/// A project's menu, from the rail.
pub(crate) fn scene_menu_project(s: &mut State) {
    scene_home(s);
    let id = s.workspace.projects[0].id.clone();
    s.open_context(crate::manage::Menu::Project(
        id,
        crate::manage::At::Point([120.0, 300.0, 0.0, 0.0]),
    ));
}

/// The menu the empty space behind the files opens.
pub(crate) fn scene_menu_background(s: &mut State) {
    scene_home(s);
    s.open_context(crate::manage::Menu::Background(crate::manage::At::Point([
        700.0, 480.0, 0.0, 0.0,
    ])));
}

/// The trash's one-item menu.
pub(crate) fn scene_menu_archived(s: &mut State) {
    scene_archive(s);
    let id = s.archive[0].id.clone();
    s.open_context(crate::manage::Menu::Archived(
        id,
        crate::manage::At::Point([520.0, 300.0, 0.0, 0.0]),
    ));
}

/// Naming a project, in the modal every name is typed into.
pub(crate) fn scene_naming(s: &mut State) {
    scene_home(s);
    s.ask(crate::manage::Prompt::NewProject);
    s.prompt_field.text = "Marketing".to_owned();
}

/// The editor on a named file — where sign-in actually lands.
///
/// The name is the server's (D-086), so the tab says which document this is
/// rather than the fixture's `Checkout flow` on every capture.
pub(crate) fn scene_file(s: &mut State) {
    scene_live(s);
    // Through `snapshot`, not straight at `workspace`: that field is derived
    // from the fold now (D-093), and anything that refolds would wipe a scene
    // that had written it directly.
    s.snapshot(workspace());
    s.file = s.workspace.files.first().cloned();
}

// ---------------------------------------------------------------------------
// The scene table.
//
// Moved out of `main.rs` when that file crossed the 800-line cap. It belongs
// here anyway: this module is where a scene's setup lives, and the table is
// the index of them.
// ---------------------------------------------------------------------------

use crate::{Scene, show_canvas};

/// Expands `(index, key)` into a dark and a light scene per screen.
///
/// **Every scene starts with the splash off, before its own setup runs.** A
/// scene is a still of one screen; the launch animation is something the
/// *application* plays, and `State::serving` turns it on. Scenes are applied
/// after that constructor, so without this line every one of the 128 gallery
/// captures and all six sign-in captures would render the splash's first frame
/// instead — which at `elapsed = 0` is an empty background. It is cleared
/// before `$setup` rather than after, so the six splash scenes can turn it back
/// on for themselves.
///
/// **Every scene clears the sign-in gate, and the custom ones did not.** The
/// comment below records the gallery half of this; the `$ck` half had the same
/// bug and nobody noticed for longer, because a gallery capture is compared to
/// an artboard and a `live-*` capture is only ever looked at. `live-dark` and
/// `live-light` were byte-identical pictures of the **sign-in screen** from the
/// moment D-01 became the default, and the fidelity pass went on passing
/// because it only checks which screen a scene *selects*. Clearing `auth_auto`
/// belongs here for the same reason it is in the sign-in scenes: a capture must
/// not depend on what production answers while it is being taken.
///
/// **A gallery scene clears the sign-in gate for the same reason, and that one
/// was broken for three commits.** `signin` became `true` by default when D-01
/// was wired up, and `view` returns D-01 before it reaches the gallery — so
/// every one of the 128 screen captures silently became a byte-identical
/// picture of the login screen. `scenes_match_screens` went on passing, because
/// it checks which screen the scene *selects* and never what the frame
/// contains.
///
/// `scenes` wants `fn(&mut State)`, so every entry must be a *non-capturing*
/// closure — the index has to be substituted literally, which is why this is a
/// macro and not a loop. `concat!` builds the key at compile time.
macro_rules! scenes {
    ($(($i:expr, $k:literal)),* $(,)? ; $($ck:literal => $setup:path),* $(,)?) => {
        &[$(
            (
                concat!($k, "-dark"),
                (|s: &mut State| {
                    s.splash_on = false;
                    s.signin = false;
                    // A capture must never read the keychain. See the light
                    // arm below and `shell_tests::the_extra_scenes_select_their_mode`.
                    s.auth_auto = false;
                    s.screen = $i;
                    s.theme = crate::theme::Theme::Dark;
                }) as fn(&mut State),
            ),
            (
                concat!($k, "-light"),
                (|s: &mut State| {
                    s.splash_on = false;
                    s.signin = false;
                    // **`--scene` runs the bare, unsigned `target/debug/desktop`,
                    // and launching it called `resume`, which reads the refresh
                    // token out of the keychain.** An unsigned binary is re-signed
                    // ad hoc on every build, so macOS can never match a stored ACL
                    // and "Always Allow" does not stick: taking the goldens asked
                    // for the login password 128 times. Only the splash and
                    // sign-in scenes ever cleared this; the other 128 did not.
                    s.auth_auto = false;
                    s.screen = $i;
                    s.theme = crate::theme::Theme::Light;
                }) as fn(&mut State),
            ),
        )* $(
            (
                concat!($ck, "-dark"),
                (|s: &mut State| {
                    s.splash_on = false;
                    s.signin = false;
                    s.auth_auto = false;
                    $setup(s);
                    s.theme = crate::theme::Theme::Dark;
                }) as fn(&mut State),
            ),
            (
                concat!($ck, "-light"),
                (|s: &mut State| {
                    s.splash_on = false;
                    s.signin = false;
                    s.auth_auto = false;
                    $setup(s);
                    s.theme = crate::theme::Theme::Light;
                }) as fn(&mut State),
            ),
        )*]
    };
}

/// Two scenes per screen, so `--snap --scene <key>-<theme>` captures any of the
/// 64 designed screens headlessly. This is what makes the pull-request
/// screenshot rule a command rather than a chore.
///
/// Keep the order identical to [`screens::SCREENS`] — `scenes_match_screens`
/// fails the build's test run if it drifts.
pub(crate) const SCENES: &[Scene] = scenes![
    (0, "d01"),
    (1, "d02"),
    (2, "d03"),
    (3, "d04"),
    (4, "d04b"),
    (5, "d05"),
    (6, "d06"),
    (7, "d07"),
    (8, "d08"),
    (9, "d09"),
    (10, "d10"),
    (11, "d11"),
    (12, "d12"),
    (13, "d13"),
    (14, "d14"),
    (15, "d15"),
    (16, "d16"),
    (17, "d16f"),
    (18, "d17"),
    (19, "d18"),
    (20, "d19"),
    (21, "d20"),
    (22, "d21"),
    (23, "d22"),
    (24, "d23"),
    (25, "d24"),
    (26, "d25"),
    (27, "d26"),
    (28, "d27"),
    (29, "d28"),
    (30, "d29"),
    (31, "d30"),
    (32, "d31"),
    (33, "d32"),
    (34, "d33"),
    (35, "d34"),
    (36, "d35"),
    (37, "d36"),
    (38, "d37"),
    (39, "d47"),
    (40, "d48"),
    (41, "d49"),
    (42, "d50"),
    (43, "d51"),
    (44, "d52"),
    (45, "d53"),
    (46, "d54"),
    (47, "d55"),
    (48, "d56"),
    (49, "d57"),
    (50, "d58"),
    (51, "d59"),
    (52, "d60"),
    (53, "d61"),
    (54, "d62"),
    (55, "d63"),
    (56, "d64"),
    (57, "d65"),
    (58, "d66"),
    (59, "f1"),
    (60, "f2"),
    (61, "f3"),
    (62, "f4"),
    (63, "f5"),
    // Scenes past the gallery's 64 screens. **Appended, never inserted** —
    // `0013-screen-fidelity` diffs `--scene <key>` captures against artboards, so
    // a shifted index turns a harness bug into what looks like a design
    // regression. Indices 0..=63 are unchanged.
    ;
    "canvas" => show_canvas,
    "splash-trace" => scene_splash_trace,
    "splash-fill" => scene_splash_fill,
    "splash-select" => scene_splash_select,
    "splash" => scene_splash,
    "splash-leaving" => scene_splash_leaving,
    "splash-ready" => scene_splash_ready,
    "signin" => scene_signin,
    "signin-waiting" => scene_signin_waiting,
    "signin-failed" => scene_signin_failed,
    "live" => scene_live,
    "live-edited" => scene_edited,
    "live-dragging" => scene_dragging,
    "live-snapping" => scene_snapping,
    "live-renaming" => scene_renaming,
    "live-shortcuts" => scene_shortcuts,
    "live-pages" => scene_pages,
    "live-mode" => scene_mode,
    "live-variable" => scene_variable,
    "live-overridden" => scene_overridden,
    "live-variant" => scene_variant,
    "live-swapped" => scene_swapped,
    "live-file" => scene_file,
    "home" => scene_home,
    "home-empty" => scene_home_empty,
    "home-switcher" => scene_switcher,
    "home-selection" => scene_selection,
    "home-list" => scene_list,
    "home-archive" => scene_archive,
    "home-search" => scene_search,
    "home-naming" => scene_naming,
    "home-settings" => scene_settings,
    "home-invite" => scene_invite,
    "home-account" => scene_account,
    "home-sorted" => scene_sorted,
    "home-menu-file" => scene_menu_file,
    "home-menu-project" => scene_menu_project,
    "home-menu-bg" => scene_menu_background,
    "home-menu-archived" => scene_menu_archived,
];

/// Scenes that are not gallery screens — `canvas` and `live`, in both themes.
/// Kept as a count rather than a second table so `scenes_match_screens` can
/// state exactly what it is allowing for.
///
/// `cfg(test)` because only that assertion reads it. It is a constant, not a
/// branch: nothing about the built program changes.
#[cfg(test)]
pub(crate) const EXTRA_SCENES: usize = 78;
