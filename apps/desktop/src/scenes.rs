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
    let rows = focus_rows(&s.editor);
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
    crate::navigate(s, &Key::Text("v".into()));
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
