//! What the dashboard's controls have to keep being true (D-088).
//!
//! These are the state transitions behind the screen, not the drawing: whether
//! a selection toggles, whether `Escape` leaves a search filtering nothing,
//! whether a rename opens on the current name. The drawing is checked by the
//! headless captures and by looking at it.
//!
//! Nothing here reaches the network. Every method under test either changes
//! local state or *would* spawn a request, and with `api` unset the spawn is a
//! no-op by design — which is also the signed-out behaviour.

use super::api::{FileRow, Me, Project, Workspace};
use super::manage::{Prompt, Shelf, Sort};
use super::{State, home, navigate};
use rune::Key;

fn file(id: &str, name: &str, project: Option<&str>) -> FileRow {
    FileRow {
        id: id.to_owned(),
        name: name.to_owned(),
        project: project.map(str::to_owned),
        updated_at: 1_798_000_000,
    }
}

/// A shell with a workspace already drawn into it, and a client pointed at an
/// address nothing answers on.
///
/// **A client, not `None`.** The optimistic half of a mutation only runs when
/// there is somewhere to send to (D-093), so a shell with no client would
/// measure the wrong thing — and an address nothing answers on is exactly the
/// case the overlay exists for: the change lands on screen, the request goes
/// nowhere, and nothing here waits for it.
pub(crate) fn shell() -> State {
    let workspace = Workspace {
        me: Me {
            name: Some("Puru Dahal".to_owned()),
            workspace: Some("Puru's workspace".to_owned()),
            plan: Some("Free".to_owned()),
            email: Some("puru@dahal.me".to_owned()),
            workspace_id: Some("org_1".to_owned()),
        },
        projects: vec![
            Project {
                id: "p1".to_owned(),
                name: "Drafts".to_owned(),
            },
            Project {
                id: "p2".to_owned(),
                name: "Product".to_owned(),
            },
        ],
        files: vec![
            file("f1", "Inventive quartz", Some("p1")),
            file("f2", "Unique zenith", Some("p2")),
            file("f3", "Loose page", None),
        ],
    };
    let mut s = State {
        api: Some(super::api::Api::at("http://127.0.0.1:9", "test-token")),
        ..State::default()
    };
    s.snapshot(workspace);
    s
}

// --- what is on screen ---------------------------------------------------

#[test]
fn a_project_filters_the_list_and_all_files_restores_it() {
    let mut s = shell();
    assert_eq!(home::visible(&s).len(), 3);

    s.project = Some("p1".to_owned());
    let shown = home::visible(&s);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "Inventive quartz");

    s.project = None;
    assert_eq!(home::visible(&s).len(), 3);
}

/// The trash is a different set, not a filter of the same one — so a project
/// filter left over from before must not narrow it.
#[test]
fn the_archive_shows_the_trash_and_ignores_the_project_filter() {
    let mut s = shell();
    s.project = Some("p1".to_owned());
    s.archive = vec![file("f9", "Old pricing page", Some("p2"))];
    s.shelf = Shelf::Archive;

    let shown = home::visible(&s);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "Old pricing page");
}

/// Searching and finding nothing is a different state from not searching,
/// and the empty screen says so.
#[test]
fn a_search_that_found_nothing_is_not_the_same_as_no_search() {
    let mut s = shell();
    assert_eq!(home::visible(&s).len(), 3);

    s.found = Some(("zzz".to_owned(), Vec::new()));
    assert!(home::visible(&s).is_empty(), "the search result stands");

    s.found = None;
    assert_eq!(home::visible(&s).len(), 3, "clearing it restores the list");
}

// --- selection -------------------------------------------------------------

#[test]
fn choosing_the_same_file_twice_clears_the_selection() {
    let mut s = shell();
    s.choose("f1");
    assert_eq!(s.selection.as_deref(), Some("f1"));
    s.choose("f1");
    assert_eq!(s.selection, None, "a second press is a deselect");
    s.choose("f2");
    s.choose("f1");
    assert_eq!(s.selection.as_deref(), Some("f1"), "another file replaces");
}

// --- the prompt ------------------------------------------------------------

/// A rename opens on the current name, because the common rename is an edit
/// of it rather than a replacement.
#[test]
fn renaming_starts_from_what_it_is_called_now() {
    let mut s = shell();
    s.ask(Prompt::RenameFile("f2".to_owned()));
    assert_eq!(s.prompt_field.text, "Unique zenith");

    s.ask(Prompt::RenameProject("p2".to_owned()));
    assert_eq!(s.prompt_field.text, "Product");

    s.ask(Prompt::NewProject);
    assert_eq!(s.prompt_field.text, "", "naming something new starts empty");
}

/// A rename opens with the old name **selected**, so the first keystroke
/// replaces it.
///
/// The caret used to sit at the end, which turned "type the new name" into
/// `Old nameNew name` — exactly what happened the first time anybody drove
/// the rename from outside.
#[test]
fn renaming_selects_the_old_name_so_typing_replaces_it() {
    let mut s = shell();
    s.ask(Prompt::RenameFile("f2".to_owned()));
    assert_eq!(s.prompt_field.text, "Unique zenith");
    assert_eq!(
        (s.prompt_field.anchor, s.prompt_field.focus),
        (0, "Unique zenith".len()),
        "the whole name is selected"
    );
    assert!(s.prompt_field.focused, "and the field has the keyboard");
}

/// With a prompt open, the shell's own letters stop being shortcuts: `d` is a
/// character the field should get, not the dashboard key.
///
/// **This is the test for the mode.** Rune's input owns the characters now,
/// so what is asserted is that `navigate` declines them rather than that it
/// appends them — if it claimed them the field would never see them, which is
/// the bug this replaced.
#[test]
fn a_prompt_takes_the_keyboard_away_from_the_shortcuts() {
    let mut s = shell();
    let before = s.place;
    s.ask(Prompt::NewProject);

    for ch in ["d", "t", "e", "c"] {
        assert_eq!(
            navigate(&mut s, &Key::Text(ch.into())),
            super::Handled::No,
            "`{ch}` is the field's, so the shell passes"
        );
    }
    assert_eq!(s.place, before, "`d` did not toggle the dashboard");
    assert!(!s.canvas, "`c` did not reach the canvas");
    assert!(
        s.theme == State::default().theme,
        "`t` did not flip the theme"
    );
}

/// Escape still belongs to the shell, and leaves nothing behind.
#[test]
fn escape_abandons_the_prompt_and_clears_the_field() {
    let mut s = shell();
    s.ask(Prompt::NewProject);
    s.prompt_field.text = "Marketing".to_owned();

    navigate(&mut s, &Key::Escape);
    assert!(s.prompt.is_none(), "escape closes the prompt");
    assert_eq!(s.prompt_field.text, "", "and leaves nothing behind");
    assert!(!s.prompt_field.focused, "and gives the keyboard back");
}

/// Committing nothing is a dismissal, not a rename to the empty string —
/// which the server would refuse, and the person should not have to find out
/// from an error.
#[test]
fn an_empty_name_is_abandoned_rather_than_sent() {
    let mut s = shell();
    s.ask(Prompt::RenameFile("f1".to_owned()));
    s.prompt_field.text.clear();
    s.commit();
    assert!(s.prompt.is_none());
    assert!(s.task_rx.is_none(), "nothing was sent");
}

/// A dismissed search has to clear its results too, or the grid stays
/// filtered by a term with nothing on screen saying so.
#[test]
fn dismissing_a_search_unfilters_the_list() {
    let mut s = shell();
    s.found = Some((
        "quartz".to_owned(),
        vec![file("f1", "Inventive quartz", None)],
    ));
    s.ask(Prompt::Search);
    s.dismiss();

    assert!(s.found.is_none());
    assert_eq!(home::visible(&s).len(), 3);
}

/// Search acts on every keystroke; a rename must not, or it would write
/// `D`, `De`, `Des` to the server and keep whichever arrived last.
#[test]
fn only_search_acts_as_you_type() {
    assert!(Prompt::Search.live());
    for prompt in [
        Prompt::NewProject,
        Prompt::NewWorkspace,
        Prompt::RenameFile("f1".to_owned()),
        Prompt::RenameProject("p1".to_owned()),
    ] {
        assert!(!prompt.live(), "{:?} must wait for Return", prompt);
    }
}

/// Every prompt names itself, its field and its button. A missing word here
/// is a modal that says "Rename" over a field that creates something.
#[test]
fn every_prompt_has_its_own_words() {
    let prompts = [
        Prompt::Search,
        Prompt::NewProject,
        Prompt::NewWorkspace,
        Prompt::RenameFile("f1".to_owned()),
        Prompt::RenameProject("p1".to_owned()),
    ];
    for prompt in &prompts {
        assert!(!prompt.label().is_empty());
        assert!(!prompt.placeholder().is_empty());
        assert!(!prompt.verb().is_empty());
    }
    assert_eq!(Prompt::NewWorkspace.verb(), "Create");
    assert_eq!(Prompt::RenameFile("f1".to_owned()).verb(), "Rename");
}

// --- the workspace a token names ------------------------------------------

/// Switching workspace must not leave the editor on a file the new token
/// cannot open — its Durable Object belongs to the workspace being left.
#[test]
fn switching_workspace_closes_the_open_file() {
    let mut s = shell();
    s.file = Some(file("f1", "Inventive quartz", Some("p1")));
    s.project = Some("p1".to_owned());
    s.archive = vec![file("f9", "Old", None)];
    s.found = Some(("q".to_owned(), Vec::new()));

    s.switched(&crate::auth::Session {
        access_token: "new-token".to_owned(),
        refresh_token: None,
        expires_at: 0,
    });

    assert!(s.file.is_none(), "the file does not survive the switch");
    assert!(s.project.is_none(), "nor does a filter naming its project");
    assert!(s.archive.is_empty(), "nor the other workspace's trash");
    assert!(s.found.is_none(), "nor a search over it");
}

// --- coming back from the browser -----------------------------------------

/// **`open -b` with the wrong identifier does nothing, quietly.**
///
/// The app raises itself after sign-in by asking launchd to activate its own
/// bundle. If this string ever stops matching what `cargo xtask app` writes
/// into `Info.plist`, the raise becomes a no-op and the only symptom is a
/// person left looking at a browser tab — no error, no log, nothing to search
/// for. So the two copies are compared here rather than trusted.
#[test]
fn the_app_raises_the_bundle_it_is_built_as() {
    let plist = include_str!("../../../xtask/src/app.rs");
    let declared = plist
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix("pub(crate) const BUNDLE_ID: &str = \"")?;
            rest.split('"').next()
        })
        .expect("xtask must declare a bundle identifier");

    assert_eq!(
        declared,
        crate::auth::BUNDLE_ID,
        "apps/desktop raises `{}` but the bundle is built as `{declared}`",
        crate::auth::BUNDLE_ID,
    );
}

// --- the token the app is handed ------------------------------------------

/// **The bug that made the whole dashboard look broken.**
///
/// Without an RFC 8707 resource indicator the authorization server returns an
/// *opaque* access token. `crates/apiauth` verifies a JWT and nothing else, so
/// every call 401'd and the screen said *This Mac is no longer signed in* to
/// somebody who had just signed in — six features appearing to fail at once,
/// three layers from the cause.
#[test]
fn an_opaque_access_token_is_refused_at_sign_in() {
    let opaque = serde_json::json!({
        "access_token": "pRPbSYxKFTfwtGetiMdyEzbaKkGgxbxH",
        "expires_in": 900,
    });
    let err = crate::auth::session_from(&opaque, None).expect_err("an opaque token is unusable");
    assert!(
        matches!(err, crate::auth::AuthError::Server(_)),
        "it must fail at sign-in, not silently on every later request",
    );
}

/// The shape that works, proven against production before it was written:
/// `resource=https://api.freshdesign.ai/mcp` yields this, and `GET /me`
/// answered 200.
#[test]
fn a_signed_token_is_accepted() {
    let jwt = serde_json::json!({
        "access_token": "aaa.bbb.ccc",
        "refresh_token": "r",
        "expires_in": 900,
    });
    let session = crate::auth::session_from(&jwt, None).expect("a JWT is usable");
    assert_eq!(session.access_token, "aaa.bbb.ccc");
    assert_eq!(session.refresh_token.as_deref(), Some("r"));
}

/// The indicator must be the **MCP** identifier, derived from the API base.
///
/// The bare REST origin is refused by the server with `invalid_target: …
/// is not configured`, because `mcp({ resource })` is what registered one.
/// Deriving it from `api::base_url` is what keeps the local stack working
/// without a second variable to get wrong.
#[test]
fn the_resource_indicator_is_the_api_with_mcp_on_it() {
    assert_eq!(
        crate::auth::resource(),
        format!("{}/mcp", crate::api::base_url()),
    );
    if std::env::var_os("FRESH_API_URL").is_none() {
        assert_eq!(crate::auth::resource(), "https://api.freshdesign.ai/mcp");
    }
}

/// A failed landing must still land **on the dashboard** (D-087).
///
/// It used to leave `place` alone, which defaults to `Editor` — so a failed
/// `/start` dropped the person into a canvas holding a local seeded fixture
/// called `Untitled`, containing a checkout page they had never made.
#[test]
fn a_failed_landing_lands_on_the_dashboard_not_a_stranger_s_document() {
    let mut s = shell();
    s.place = crate::Place::Editor;
    s.landing_rx = Some(crate::spawn(None, || {
        Err(crate::api::ApiError::Refused(
            "Fresh refused that (500).".to_owned(),
        ))
    }));
    // Drain the worker thread's answer.
    while !crate::session::landing(&mut s) {
        std::thread::yield_now();
    }

    assert_eq!(s.place, crate::Place::Dashboard, "not the editor");
    assert!(s.trouble.is_some(), "and it says what went wrong");
    assert!(!s.signin, "the gate still clears — sign-in did succeed");
}

// --- the scene table ------------------------------------------------------

/// **No two scenes may render the same frame.**
///
/// `scenes_match_screens` checks which screen a scene *selects* and never what
/// the frame contains, which is how `live-dark` and `live-light` were pictures
/// of the sign-in screen for days. It happened again here: `home-settings` and
/// `home-invite` both set a `Place` the view's dispatch did not handle, so both
/// fell through to the gallery and captured **D-01** — two byte-identical PNGs
/// of a screen nobody asked for, sitting in `.github/pr` looking like evidence.
///
/// This compares the state each scene produces, on exactly the fields `view`
/// branches on. Two scenes that differ in nothing the renderer reads cannot
/// produce different pictures, whatever their names say.
#[test]
fn every_scene_renders_something_different() {
    use std::collections::HashMap;

    let mut seen: HashMap<String, &str> = HashMap::new();
    for (key, set) in crate::scenes::SCENES {
        let mut s = State::default();
        set(&mut s);

        let signature = format!(
            "signin={} auth={:?} canvas={} live={} place={:?} screen={} dark={:?} shelf={:?} \
             list={} menu={:?} prompt={:?} typed={} selection={:?} \
             found={:?} archive={} members={} file={:?} splash={}/{:?} mode={} \
             projects={} files={} edits={} field={} selected={:?} sort={:?}/{}",
            s.signin,
            // The splash's status line reads this, so two poses that are
            // otherwise identical still differ on screen.
            s.auth,
            s.canvas,
            s.live,
            s.place,
            s.screen,
            s.theme,
            s.shelf,
            s.list,
            s.menu,
            s.prompt,
            s.prompt_field.text,
            s.selection,
            s.found.as_ref().map(|(t, f)| (t.clone(), f.len())),
            s.archive.len(),
            s.members.len(),
            s.file.as_ref().map(|f| f.name.clone()),
            s.splash_on,
            // The splash scenes differ only in their pose, which is exactly
            // the kind of difference a signature that ignored it would call a
            // duplicate.
            s.splash,
            s.mode_dark,
            s.workspace.projects.len(),
            s.workspace.files.len(),
            // The live scenes differ in what has been done to the document.
            s.edits,
            s.field,
            s.doc.editor.selection().key(),
            // Two scenes that differ only in order still differ on screen.
            s.sort,
            s.sort_desc,
        );

        if let Some(other) = seen.insert(signature.clone(), key) {
            panic!(
                "scenes `{other}` and `{key}` set identical state, so they capture the \
                 same frame. One of them is not rendering what its name claims — check \
                 that `view` handles the `Place` it sets."
            );
        }
    }
}

// --- ordering -------------------------------------------------------------

/// The artboard lights `Edited` and puts a chevron on it, which is a sort
/// control. It was drawn and dead; these are what make the claim true.
#[test]
fn the_list_is_ordered_by_the_column_the_header_says() {
    let mut s = shell();
    s.workspace.files = vec![
        at("a", "Banana", 300),
        at("b", "apple", 100),
        at("c", "Cherry", 200),
    ];

    // Default: newest first, which is what `Recents` means.
    assert_eq!(names(&s), vec!["Banana", "Cherry", "apple"]);

    s.sort_by(Sort::Name);
    assert_eq!(
        names(&s),
        vec!["apple", "Banana", "Cherry"],
        "A to Z, case-blind"
    );

    s.sort_by(Sort::Name);
    assert_eq!(
        names(&s),
        vec!["Cherry", "Banana", "apple"],
        "pressing again reverses"
    );

    s.sort_by(Sort::Edited);
    assert_eq!(
        names(&s),
        vec!["Banana", "Cherry", "apple"],
        "back to newest first"
    );
}

/// The keyboard walks the order the eye sees. If `visible` sorted and the
/// arrow keys did not, pressing Down would jump around the screen.
#[test]
fn the_arrows_follow_the_sorted_order() {
    let mut s = shell();
    s.workspace.files = vec![
        at("a", "Banana", 300),
        at("b", "apple", 100),
        at("c", "Cherry", 200),
    ];
    s.sort_by(Sort::Name);

    let order: Vec<String> = home::visible(&s).iter().map(|f| f.id.clone()).collect();
    assert_eq!(order, vec!["b", "a", "c"]);
}

fn at(id: &str, name: &str, updated_at: u64) -> FileRow {
    FileRow {
        id: id.to_owned(),
        name: name.to_owned(),
        project: None,
        updated_at,
    }
}

fn names(s: &State) -> Vec<String> {
    home::visible(s).iter().map(|f| f.name.clone()).collect()
}

/// `load_members` needs a workspace id, and sign-in has not fetched one yet —
/// so asking there is a silent no-op that leaves `Shared with` empty forever.
#[test]
fn members_are_only_asked_for_once_there_is_a_workspace_to_ask_about() {
    let mut s = shell();
    // On `server`, then refolded: `workspace` is derived now (D-093), so
    // writing it directly would be undone by the next fold.
    s.server.me.workspace_id = None;
    s.refold();
    s.load_members();
    assert!(s.task_rx.is_none(), "nothing to ask about yet");

    s.server.me.workspace_id = Some("org_1".to_owned());
    s.refold();
    s.load_members();
    assert!(s.task_rx.is_some(), "and now there is something to ask");
}

// --- the menus (D-088: every item runs) ----------------------------------

use super::keys::Action;
use super::manage::Menu;
use super::menus::{self, Item};

/// The labels a plan draws, rules dropped, so a test reads like the menu.
fn labels(s: &State, menu: &Menu) -> Vec<String> {
    menus::plan(s, menu)
        .iter()
        .filter_map(Item::label)
        .collect()
}

/// A cursor position, for the menus that open at one. Which point does not
/// matter to any test here — only that a menu carries one.
fn somewhere() -> crate::manage::At {
    crate::manage::At::Point([10.0, 10.0, 0.0, 0.0])
}

/// **The rule that keeps a menu honest.** *Move to* offers the projects the
/// file is not in, and never the one it is — an item that moved a file where
/// it already is would do nothing, which is the dead control D-088 forbids.
#[test]
fn a_files_menu_omits_the_project_it_is_already_in() {
    let s = shell();
    let menu = Menu::File("f1".to_owned(), somewhere());
    let shown = labels(&s, &menu);

    assert!(
        shown.contains(&"Move to Product".to_owned()),
        "the other project is offered: {shown:?}"
    );
    assert!(
        !shown.contains(&"Move to Drafts".to_owned()),
        "its own project is not: {shown:?}"
    );
    assert!(
        shown.contains(&"Move out of project".to_owned()),
        "a filed file can leave its project: {shown:?}"
    );
}

/// A file in no project has nowhere to move *out* of.
#[test]
fn an_unfiled_file_is_not_offered_a_way_out() {
    let s = shell();
    let shown = labels(&s, &Menu::File("f3".to_owned(), somewhere()));
    assert!(shown.contains(&"Move to Drafts".to_owned()));
    assert!(shown.contains(&"Move to Product".to_owned()));
    assert!(
        !shown.contains(&"Move out of project".to_owned()),
        "{shown:?}"
    );
}

/// The trash can do one thing, so its menu says one thing. An item promising
/// a delete-forever the product does not have would be worse than no menu.
#[test]
fn the_archive_menu_offers_only_restore() {
    let s = shell();
    let shown = labels(&s, &Menu::Archived("f1".to_owned(), somewhere()));
    assert_eq!(shown, vec!["Restore".to_owned()]);
}

/// The background offers the *other* view, never the one already on screen.
#[test]
fn the_background_menu_offers_the_view_you_are_not_in() {
    let mut s = shell();
    assert!(labels(&s, &Menu::Background(somewhere())).contains(&"List view".to_owned()));
    s.list = true;
    assert!(labels(&s, &Menu::Background(somewhere())).contains(&"Grid view".to_owned()));
    assert!(!labels(&s, &Menu::Background(somewhere())).contains(&"List view".to_owned()));
}

/// A project the workspace no longer has keeps the one item that does not
/// act on a missing row. Reachable mid-refresh, and after a delete in
/// another window.
#[test]
fn a_project_that_is_gone_offers_nothing_that_would_fail() {
    let s = shell();
    let shown = labels(&s, &Menu::Project("ghost".to_owned(), somewhere()));
    assert_eq!(shown, vec!["New file here".to_owned()]);

    let real = labels(&s, &Menu::Project("p1".to_owned(), somewhere()));
    assert!(real.contains(&"Rename".to_owned()));
    assert!(real.contains(&"Delete project".to_owned()));
}

/// Every action a menu prints is one the keyboard can run, so the keycap
/// beside it is a promise the table keeps.
#[test]
fn every_menu_action_is_a_real_binding() {
    let s = shell();
    let menus = [
        Menu::File("f1".to_owned(), somewhere()),
        Menu::Background(somewhere()),
        Menu::Project("p1".to_owned(), somewhere()),
        Menu::Archived("f1".to_owned(), somewhere()),
    ];
    for menu in &menus {
        for item in menus::plan(&s, menu) {
            if let Item::Run(action) = item {
                assert!(
                    Action::ALL.contains(&action),
                    "{action:?} is printed but not in the table"
                );
            }
        }
    }
}

/// **Right-click selects what it is about.** Otherwise the menu describes one
/// file while the selection bar below describes another, and the next action
/// is wrong half the time.
#[test]
fn opening_a_files_menu_selects_that_file() {
    let mut s = shell();
    s.selection = Some("f2".to_owned());
    s.open_context(Menu::File("f1".to_owned(), somewhere()));
    assert_eq!(s.selection.as_deref(), Some("f1"));

    // And the background's menu is about no file, so it clears it.
    s.open_context(Menu::Background(somewhere()));
    assert_eq!(s.selection, None);
}

/// Escape walks the ladder one rung per press: the menu, then the search,
/// then the selection. Collapsing two would make the key feel like it skipped
/// something the person could see.
#[test]
fn escape_closes_one_thing_at_a_time() {
    let mut s = shell();
    s.found = Some(("quartz".to_owned(), vec![]));
    s.selection = Some("f1".to_owned());
    s.menu = Some(Menu::Background(somewhere()));

    // `manage::keys` directly, not `navigate`: the fixture has no API client
    // on purpose, and `navigate` routes the dashboard's keys only when there
    // is one. The ladder is what is under test, not the routing to it.
    super::manage::keys(&mut s, &Key::Escape);
    assert_eq!(s.menu, None, "the menu goes first");
    assert!(s.found.is_some(), "and nothing else with it");

    super::manage::keys(&mut s, &Key::Escape);
    assert_eq!(s.found, None, "then the search");
    assert_eq!(s.selection.as_deref(), Some("f1"));

    super::manage::keys(&mut s, &Key::Escape);
    assert_eq!(s.selection, None, "then the selection");
}

/// Two menus open at once is a state the type cannot hold, and opening one
/// while another is up replaces it rather than stacking.
#[test]
fn only_one_menu_is_ever_open() {
    let mut s = shell();
    s.toggle_menu(Menu::Workspace);
    assert_eq!(s.menu, Some(Menu::Workspace));

    s.toggle_menu(Menu::Account);
    assert_eq!(s.menu, Some(Menu::Account), "the new one replaces it");

    s.toggle_menu(Menu::Account);
    assert_eq!(s.menu, None, "and the trigger closes its own menu");
}

/// Running anything closes the menu that ran it. A rename prompt opening
/// under an still-open menu is the sort of thing nobody reports.
#[test]
fn running_an_action_closes_the_menu() {
    let mut s = shell();
    s.selection = Some("f1".to_owned());
    s.menu = Some(Menu::File("f1".to_owned(), somewhere()));
    super::manage::run(&mut s, Action::Rename);
    assert_eq!(s.menu, None);
    assert_eq!(s.prompt, Some(Prompt::RenameFile("f1".to_owned())));
}

// --- the dialogs and their inputs -----------------------------------------

/// **The shell must not claim the characters.** It used to append them to a
/// string of its own, which meant the field was a drawing: no caret, no
/// selection, no paste — and no space, because with nothing focusable on
/// screen the space bar went to whatever Rune had focused and pressed it.
///
/// Asserting the *absence* of handling is the point. The moment `navigate`
/// claims a printable key again, the field stops receiving it.
#[test]
fn the_shell_leaves_printable_keys_to_the_field() {
    let mut s = shell();
    s.ask(Prompt::NewProject);
    for ch in ["a", " ", "Z", "é", "1"] {
        assert_eq!(
            navigate(&mut s, &Key::Text(ch.into())),
            super::Handled::No,
            "{ch:?} belongs to the field, not the shell"
        );
    }
    assert!(
        s.prompt_field.text.is_empty(),
        "and the shell wrote none of them itself"
    );
}

/// Opening a prompt asks for the keyboard. Without this the dialog draws a
/// field nobody is typing into, which is how it shipped.
#[test]
fn a_prompt_asks_for_the_keyboard() {
    let mut s = shell();
    s.ask(Prompt::NewProject);
    assert_eq!(s.focus_field, Some("name"), "the dialog's field");

    s.ask(Prompt::Search);
    assert_eq!(s.focus_field, Some("search-input"), "the rail's field");
}

/// The live search runs when the field changes and not on every frame — it
/// is polled, so an unguarded version would spawn a request per frame.
#[test]
fn the_live_search_runs_once_per_change() {
    let mut s = shell();
    s.ask(Prompt::Search);
    s.prompt_field.text = "quartz".to_owned();

    assert!(s.live_search(), "the first look notices the new term");
    assert!(!s.live_search(), "the second finds nothing changed");

    s.prompt_field.text = "zenith".to_owned();
    assert!(s.live_search(), "and a new term runs again");
}

/// The switcher's filter narrows the list, and is empty every time it opens
/// — a leftover filter would hide workspaces for no visible reason.
#[test]
fn the_workspace_filter_clears_when_the_switcher_opens() {
    let mut s = shell();
    s.workspace_filter.text = "pay".to_owned();
    s.toggle_menu(Menu::Workspace);
    assert_eq!(s.workspace_filter.text, "", "opens unfiltered");
}
