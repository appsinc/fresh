//! The scene table: that every `--scene` key renders a different frame.
//!
//! Split from `manage_tests.rs` at the 800-line cap, and the seam is a real
//! one: nothing here is about managing a workspace. It is about the capture
//! harness, which is the thing that produces the screenshots a review reads.

use super::canvas_host::HasView;
use super::*;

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
            "signin={} auth={:?} canvas={}/{} live={} place={:?} screen={} dark={:?} shelf={:?} \
             list={} menu={:?} prompt={:?} typed={} selection={:?} \
             found={:?} archive={} members={} file={:?} splash={}/{:?} mode={} \
             projects={} files={} edits={} field={} selected={:?} class={:?} sort={:?}/{} scene={} sheet={} renaming={:?} rail={:?}/{} token={:?} find={}/{} palette={} insert={} export={} import={}/{:?}/{}/{} convert={} toasts={} peers={} share={}/{} code={} proto={} presenting={} onboarding={:?} alt={}/{:?} comments={}/{} preview={:?} creative={:?}/{:?} vm={}/{:?}",
            s.signin,
            // The splash's status line reads this, so two poses that are
            // otherwise identical still differ on screen.
            s.auth,
            s.canvas,
            // The scale scene differs from `canvas` only in which scene the
            // compositor builds, which is exactly the kind of difference a
            // signature that ignored it would call a duplicate.
            s.scale_file,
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
            // The selected node's class string: two scenes making the same
            // NUMBER of edits to the same selection still differ in what
            // those edits wrote, and the inspector draws exactly this.
            s.doc
                .editor
                .selection()
                .key()
                .and_then(|node| s.doc.editor.document().get(node, client::layout::CLASS))
                .map(ToOwned::to_owned),
            // Two scenes that differ only in order still differ on screen.
            s.sort,
            s.sort_desc,
            // **What the canvas will draw**, in one number: the selection, the
            // marquee, the insertion line and the mode all fold into it. A
            // scene that differs only mid-gesture differs here and nowhere
            // else in this signature.
            s.scene_generation(),
            // Overlays the view draws over whatever is behind them.
            s.shortcuts_open,
            s.renaming,
            // Which of the rail's panels is showing, and what is in it.
            s.rail_tab,
            client::component::names(&s.doc.editor).len(),
            s.token_open.clone(),
            s.find_open,
            s.find_field.text.clone(),
            // The overlays and axes Phase 3 and 4 added.
            s.palette_open,
            s.insert_open,
            s.export_open,
            s.import_open,
            s.import_tab,
            s.import_report_open,
            s.import_detail,
            s.convert.is_some(),
            s.toasts.len(),
            s.doc.peers().len(),
            s.share_open,
            // D-51 vs D-52: the same modal, before and after the mint.
            s.share_link.is_some(),
            s.inspector_code,
            s.inspector_proto,
            s.proto_session.is_some(),
            s.onboarding,
            s.alt_held,
            s.hovered_node,
            s.comments_open,
            s.comments.len(),
            s.preview,
            s.creative.mode,
            s.creative.code_target,
            s.vm.motion_time_ms.to_bits(),
            s.vm.vector_tool,
        );

        if let Some(other) = seen.insert(signature.clone(), key) {
            panic!(
                "scenes `{other}` and `{key}` set identical state, so they capture the \
                 same frame. One of them is not rendering what its name claims. Check \
                 that `view` handles the `Place` it sets."
            );
        }
    }
}
