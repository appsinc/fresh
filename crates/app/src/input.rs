//! Every key the shell reads, and where each one goes.
//!
//! Split from `main.rs` at the 800-line cap. The seam is a real one: this file
//! is the whole of "a key arrived, who wants it", and what is left there is
//! state and app wiring. The order the handlers are tried in is the subject
//! here, and it is the part that is easy to get wrong — a prompt that does not
//! claim text first turns typing a project name into a theme toggle.

use rune::{Key, KeyEvent, Tx};

use crate::{Handled, Place, State, home, keys, live, manage, screens};

/// Returns what the key did, which is what consumes it.
pub(crate) fn navigate(s: &mut State, key: &Key) -> Handled {
    let last = screens::SCREENS.len() - 1;

    // **Typing comes first, and has to.** With a prompt open every other
    // branch below is wrong: `d` would toggle the dashboard rather than write
    // a `d`, `t` would flip the theme, and naming a project `td` would be
    // impossible. A text field is a mode, and this is where the mode is.
    // **Typing comes first, and has to** — but only for the two keys the field
    // does not own. Rune's input handles the characters, the caret, the
    // selection and the clipboard now; this shell handling them is what made
    // the space bar press a button instead of typing a space.
    if s.prompt.is_some() {
        match key {
            Key::Escape => s.dismiss(),
            Key::Enter => s.commit(),
            _ => return Handled::No,
        }
        return Handled::Commit;
    }

    // **A field on screen is a mode**, for the reason the prompt above is.
    // Enter and Escape are already claimed in `on_key`; everything else
    // belongs to the field, and the branches below would otherwise read `d`
    // as "go to the dashboard" and `t` as "flip the theme" while somebody is
    // typing into it.
    if s.picker.is_some()
        || s.renaming.is_some()
        || s.token_open.is_some()
        || s.find_field.focused
        || s.creative.shader_wgsl.focused
        || s.creative.html_import_text.focused
        || s.palette_open
        || s.insert_open
        || s.import_open
        || s.onboarding != crate::onboarding::OnboardingStep::None
    {
        return Handled::No;
    }

    // On the canvas, the arrows pan instead of changing screen. A pan is a
    // viewport change, so it never commits.
    if s.canvas {
        let step = 64.0;
        // A deliberate viewport key breaks a follow (D-48): the canvas must
        // never fight the person holding it.
        if matches!(key, Key::Right | Key::Left | Key::Down | Key::Up) {
            s.break_follow();
        }
        match key {
            Key::Right => s.view.pan[0] += step,
            Key::Left => s.view.pan[0] -= step,
            Key::Down => s.view.pan[1] += step,
            Key::Up => s.view.pan[1] -= step,
            Key::Text(c) if c == "+" || c == "=" => s.view.zoom *= 1.25,
            Key::Text(c) if c == "-" => s.view.zoom /= 1.25,
            Key::Text(c) if c.eq_ignore_ascii_case("t") => {
                s.theme = s.theme.next();
                return Handled::Commit;
            }
            Key::Text(c) if c.eq_ignore_ascii_case("c") => {
                s.canvas = false;
                return Handled::Commit;
            }
            _ => return Handled::No,
        }
        return Handled::LiveOnly;
    }

    // The dashboard's own keys, before the gallery's. See `manage::keys`.
    if s.place == Place::Dashboard
        && s.api.is_some()
        && let Some(handled) = manage::keys(s, key)
    {
        return handled;
    }

    // The way between the product's two surfaces (D-086). Before the live
    // branch below, so it works from the editor as well as from the gallery —
    // and only when signed in, because a dashboard with no workspace behind it
    // is an empty screen pretending to be a product.
    if s.api.is_some()
        && let Key::Text(ch) = key
        && ch.eq_ignore_ascii_case("d")
    {
        home::toggle(s);
        return Handled::Commit;
    }

    // In live mode the arrows move the *selection* rather than the screen, which
    // is what they mean in a layer panel. Everything else still passes through,
    // so the theme key and the way out are where they always were.
    if s.live
        && let Some(handled) = live::live_key(s, key)
    {
        return handled;
    }

    match key {
        // Wrapping at both ends matters more than it sounds: F-5 is the last
        // screen and D-01 the first, and they are the two you most want to
        // flip between when checking a token against its use.
        Key::Right | Key::Down => s.screen = if s.screen == last { 0 } else { s.screen + 1 },
        Key::Left | Key::Up => s.screen = if s.screen == 0 { last } else { s.screen - 1 },
        Key::Home => s.screen = 0,
        Key::End => s.screen = last,
        Key::Text(c) if c.eq_ignore_ascii_case("t") => s.theme = s.theme.next(),
        // The canvas is not one of the 64 designed screens, so an arrow walk
        // never reaches it and a window opens on the default state. `--scene`
        // does reach it, now that the `tooling` feature is on, but only for a
        // capture — this key is how you look at it by hand.
        Key::Text(c) if c.eq_ignore_ascii_case("c") => s.canvas = !s.canvas,
        // The live screen is not one of the 64 either: it is D-16 driven by a
        // document rather than by fixtures, and it changes under the keyboard.
        Key::Text(c) if c.eq_ignore_ascii_case("e") => s.live = !s.live,
        _ => return Handled::No,
    }
    Handled::Commit
}

/// Nothing in the gallery takes focus, so every key arrives here.
/// Carry out one editor chord.
pub(crate) fn run_edit(s: &mut State, edit: keys::Edit) {
    use keys::Edit;
    match edit {
        Edit::Copy => s.copy_selection(),
        // A request, not the paste itself: deciding between the system
        // clipboard's SVG and the editor's own subtree needs a `Tx`, which
        // this table deliberately does not have. `flush_paste` runs on the
        // next seam that does (see `svg_paste`).
        Edit::Paste => s.request_paste(),
        Edit::CopyProps => s.copy_properties(),
        Edit::PasteProps => s.paste_properties(),
        Edit::Duplicate => s.duplicate_selection(),
        Edit::Group => s.group_selection(),
        Edit::Ungroup => s.ungroup_selection(),
        Edit::AutoLayout => s.begin_auto_layout(),
        // **In the rail, where the name is drawn**, not in a dialog over the
        // canvas: a rename that happened somewhere else left the person
        // checking afterwards that it had landed on the right layer.
        Edit::MakeComponent => s.make_component(),
        Edit::Detach => s.detach_selection(),
        // **One chord, two searches, split here.** The native menu owns the
        // `⌘F` key equivalent and swallows it before `on_key` ever runs, so
        // the dashboard's own binding in `chords` is unreachable from a real
        // keyboard: the menu action is the only place that sees the press on
        // every screen, which makes it the place that routes by screen.
        Edit::Find => match s.place {
            Place::Editor => s.open_search(),
            Place::Dashboard | Place::Settings | Place::Invite => {
                manage::run(s, keys::Action::Search);
            }
        },
        Edit::Rename => {
            if let Some(node) = s.doc.editor.selection().key() {
                s.begin_rename(node);
            }
        }
        Edit::Delete => s.delete_selection(),
        Edit::Undo => s.undo(),
        Edit::Redo => s.redo(),
        Edit::ZoomIn | Edit::ZoomOut => {
            let (w, h) = s.canvas_slot;
            let ticks = if matches!(edit, Edit::ZoomIn) {
                1.0
            } else {
                -1.0
            };
            s.zoom_at(ticks, w / 2.0, h / 2.0);
        }
        Edit::ZoomActual => s.zoom_reset(),
        Edit::ZoomFit => s.zoom_to_fit(),
        Edit::ToggleRail => s.toggle_rail(),
        // Viewport affordances, not document edits: the flags live on the
        // state and the scene generation hashes them, so the commit this
        // chord causes is what rebuilds the canvas.
        Edit::ToggleLayoutGrids => s.grids_shown = !s.grids_shown,
        Edit::TogglePixelGrid => s.pixel_grid = !s.pixel_grid,
        Edit::ToggleVisibility => {
            if let Some(node) = s.doc.editor.selection().key() {
                s.toggle_hidden(node);
            }
        }
    }
}

pub(crate) fn on_key(s: &mut State, k: &KeyEvent, tx: &mut Tx) -> bool {
    // Whatever an agent did since the last key, applied before this one is.
    //
    // On the key rather than on a timer because this shell has no frame hook to
    // hang it on, and a keystroke is the moment the document is about to be read
    // anyway. The cost is that an agent's edit lands on the next interaction
    // rather than instantly — honest for a shell whose redraw is key-driven,
    // and the thing to revisit when live rendering arrives.
    let alt_changed = s.set_alt_held(k.mods.alt || tx.mods().alt);
    let agent_ops = s.agent.drain();
    let agent_edited = !agent_ops.is_empty();
    if agent_edited {
        // `receive`, not a command: these ops are already stamped and already
        // in the log. Re-running them as commands would mint a second set.
        s.doc.incorporate(&agent_ops);
        s.record_agent_handshake("mcp_write", &format!("{} ops applied", agent_ops.len()), 4);
    }

    if let Some(handled) = chords(s, k) {
        // A `⌘V` in the table above can only *request* a paste (the table
        // has no `Tx`), so the read happens here, where one exists: an OS
        // image places as an image fill, svg markup becomes an svg node,
        // anything else is the layer clipboard (0045).
        s.flush_paste(tx);
        return handled || agent_edited || alt_changed;
    }

    match navigate(s, &k.key) {
        Handled::No => {
            if alt_changed && !agent_edited {
                tx.live_only();
                true
            } else {
                agent_edited || alt_changed
            }
        }
        Handled::Commit => true,
        Handled::LiveOnly if !agent_edited => {
            // The canvas is not built from Rune elements (D-005), so a viewport
            // change moves nothing the *view* reads. Committing would rebuild
            // and relayout the whole shell to draw an identical tree.
            tx.live_only();
            true
        }
        // An agent's edit *does* move what the view reads, so a pan that
        // arrives in the same breath has to commit rather than stay live-only.
        Handled::LiveOnly => true,
    }
}

/// Every chord, in the order they are tried. `Some` when one of them took it.
///
/// **Separated from [`on_key`] because it needs no `Tx`**, and the order these
/// are tried in is the part that is easy to get wrong *and* the part worth a
/// test: a sheet that only opens on one of the product's two surfaces, a tool
/// letter stealing a keystroke from a field. A `Tx` needs a live runtime, so
/// anything that needed one could not be driven from a test at all.
pub(crate) fn chords(s: &mut State, k: &KeyEvent) -> Option<bool> {
    // **Chords, before anything that only sees a `Key`.** `navigate` takes a
    // key and not a `KeyEvent` on purpose — `Tx` needs a live runtime, so the
    // tested seam is the key alone — which means a modifier combination has to
    // be read here. The rail advertises `⌘F`; this is what makes that true
    // rather than a label.
    // `⌘/` opens the keyboard shortcuts dialog everywhere, including offline
    // (`s.api.is_none()`), as long as the sign-in gate and text modes are closed.
    if !s.signin
        && k.is_command('/')
        && s.prompt.is_none()
        && s.picker.is_none()
        && s.renaming.is_none()
    {
        s.shortcuts_open = !s.shortcuts_open;
        return Some(true);
    }

    if s.api.is_some() && !s.signin {
        if k.is_command('o') && k.mods.shift {
            home::toggle(s);
            return Some(true);
        }
        // **The dashboard's table, before anything that only sees a `Key`.**
        // `navigate` takes a bare key on purpose — `Tx` needs a live runtime,
        // so the tested seam is the key alone — which means every chord has to
        // be resolved here. `keys::binding` is that table, and the menus print
        // from the same one, so a shortcut cannot disagree with the menu item
        // that advertises it.
        if matches!(s.place, Place::Dashboard | Place::Settings | Place::Invite)
            && s.prompt.is_none()
            && let Some(action) = keys::binding(k)
        {
            // An action needing a selection with nothing selected is not ours
            // to swallow: it falls through so the gallery still sees the key.
            if !action.needs_selection() || s.selection.is_some() {
                return Some(matches!(manage::run(s, action), Handled::Commit));
            }
        }
    }

    // **A rename in place owns Enter and Escape**, for the same reason the
    // picker below does: a name being typed is the most specific thing on
    // screen, and a key it does not claim would reach a tool letter and
    // change the tool under the person's hands.
    // Presentation mode owns Escape, R (restart), and Left (back) while open.
    if s.proto_session.is_some() {
        match &k.key {
            Key::Escape => {
                s.escape_presentation();
                return Some(true);
            }
            Key::Left => {
                s.back_presentation();
                return Some(true);
            }
            Key::Text(t)
                if t.eq_ignore_ascii_case("r") && !k.mods.cmd && !k.mods.ctrl && !k.mods.alt =>
            {
                s.restart_presentation();
                return Some(true);
            }
            _ => {}
        }
        return Some(false);
    }

    // Active onboarding modal owns Escape and blocks canvas chords underneath.
    if s.onboarding != crate::onboarding::OnboardingStep::None {
        if matches!(k.key, Key::Escape) {
            s.skip_onboarding();
            return Some(true);
        }
        if s.onboarding == crate::onboarding::OnboardingStep::CreateAccount {
            // Let Rune's email TextEdit receive typing and submit keys.
            return None;
        }
        return Some(false);
    }

    // Escape closes the shortcuts sheet wherever it was opened from. The
    // dashboard's own handler does this too, and only reaches it there.
    if s.shortcuts_open && matches!(k.key, Key::Escape) {
        s.shortcuts_open = false;
        return Some(true);
    }

    if s.renaming.is_some() {
        match &k.key {
            Key::Enter => {
                s.commit_rename();
                return Some(true);
            }
            Key::Escape => {
                s.cancel_rename();
                return Some(true);
            }
            _ => {}
        }
    }

    // The export dialog: Escape puts it away (D-56).
    if s.export_open && matches!(k.key, Key::Escape) {
        s.close_export();
        return Some(true);
    }

    // The import dialog and its report modal: Escape puts them away (0047).
    if s.import_open && matches!(k.key, Key::Escape) {
        s.close_import();
        return Some(true);
    }
    if s.import_report_open && matches!(k.key, Key::Escape) {
        s.close_import_report();
        return Some(true);
    }

    // A comment thread or composer: Escape closes the popover first, then a
    // second Escape puts the sidebar away (D-49, D-50).
    if (s.open_thread.is_some() || s.composing.is_some()) && matches!(k.key, Key::Escape) {
        s.open_thread = None;
        s.composing = None;
        s.comment_field.focused = false;
        s.edits += 1;
        return Some(true);
    }
    if s.comments_open && matches!(k.key, Key::Escape) {
        s.close_comments();
        return Some(true);
    }

    // An open search: Escape puts it away. Enter is the field's own
    // `on_submit`, which selects the first hit.
    if s.find_open && matches!(k.key, Key::Escape) {
        s.clear_search();
        return Some(true);
    }

    // A theme variable being edited is the same mode again (D-27).
    if s.token_open.is_some() {
        match &k.key {
            Key::Enter => {
                s.commit_token();
                return Some(true);
            }
            Key::Escape => {
                s.cancel_token();
                return Some(true);
            }
            _ => {}
        }
    }

    // **The picker owns Enter and Escape while it is open**, before anything
    // else reads them: a hex being typed into a field is the most specific
    // thing on screen, and a key it does not claim would fall through to a
    // tool letter and change the tool under the person's hands.
    if s.picker.is_some() {
        match &k.key {
            Key::Enter => {
                s.commit_hex();
                return Some(true);
            }
            Key::Escape => {
                s.close_picker();
                return Some(true);
            }
            _ => {}
        }
    }

    // **The palette owns its keys while it is up (D-54).** Typing belongs
    // to its field; Enter is the field's own submit; Escape here is the way
    // out, before anything else can read it as a tool change.
    if s.palette_open || s.insert_open {
        match k.key {
            Key::Escape => {
                s.close_palette();
                s.close_insert();
                return Some(true);
            }
            // The footer promises arrows, so arrows move the lit row.
            Key::Down => {
                s.palette_move(true);
                return Some(true);
            }
            Key::Up => {
                s.palette_move(false);
                return Some(true);
            }
            _ => {}
        }
        return None;
    }

    // **A pending Add auto layout owns Enter and Escape (0047)**: the strip
    // on screen names the two keys, so they must mean what it says wherever
    // focus sits.
    if s.convert.is_some() {
        match k.key {
            Key::Enter => {
                s.apply_auto_layout();
                return Some(true);
            }
            Key::Escape => {
                s.cancel_auto_layout();
                return Some(true);
            }
            _ => {}
        }
    }

    // **The editor's own chords, from the same table the cheat sheet prints.**
    // Resolved here for the reason the dashboard's are: `navigate` takes a
    // bare key on purpose, so anything with a modifier has to be read where
    // the `KeyEvent` still exists.
    if s.live
        && s.prompt.is_none()
        && s.picker.is_none()
        && s.renaming.is_none()
        && s.token_open.is_none()
        && !s.find_field.focused
        && !s.creative.shader_wgsl.focused
        && !s.creative.html_import_text.focused
    {
        // `⌘K` is the palette's, by D-54's own line in the screen list —
        // which is why Make component sits on `⌥⌘K` now.
        if k.is_command('k') && !k.mods.alt {
            s.open_palette();
            return Some(true);
        }
        // D-56, on Figma's own chord. A menu item too, because the native
        // menu owns key equivalents in a real window.
        if k.is_command('e') && k.mods.shift {
            s.open_export();
            return Some(true);
        }
        // D-55, on Figma's own chord. A bare chord rather than a menu item:
        // a shift-only key equivalent would make the native menu eat every
        // capital I, including the ones typed into fields.
        if let Key::Text(t) = &k.key
            && t.eq_ignore_ascii_case("i")
            && k.mods.shift
            && !k.mods.cmd
        {
            s.open_insert();
            return Some(true);
        }
        if let Some(edit) = keys::editing(k) {
            // Paste alone needs the `Tx` (an OS-clipboard image places as an
            // image fill, 0045), and this function deliberately has none so
            // it stays testable. The ask is parked on the state; `on_key`
            // settles it in the same keystroke.
            if edit == keys::Edit::Paste {
                s.paste_wanted = true;
            } else {
                run_edit(s, edit);
            }
            return Some(true);
        }
        // Arrow keys nudge selected absolute nodes by 1px (or 10px with Shift)
        // when no text field, modal, or canvas-pan mode is active.
        if !s.signin
            && !s.canvas
            && s.place == Place::Editor
            && !s.export_open
            && !s.import_open
            && !s.import_report_open
            && !s.share_open
            && !s.shortcuts_open
            && s.text_editing.is_none()
            && !s.alt_field.focused
            && s.composing.is_none()
            && !s.comment_field.focused
            && s.field_entry.is_none()
            && !k.mods.cmd
            && !k.mods.ctrl
            && !k.mods.alt
        {
            let step = if k.mods.shift { 10.0 } else { 1.0 };
            let delta = match k.key {
                Key::Left => Some((-step, 0.0)),
                Key::Right => Some((step, 0.0)),
                Key::Up => Some((0.0, -step)),
                Key::Down => Some((0.0, step)),
                _ => None,
            };
            if let Some((dx, dy)) = delta
                && s.nudge_selection(dx, dy)
            {
                return Some(true);
            }
        }
        if s.creative.mode == crate::creative_state::EditorMode::Photo
            && !k.mods.cmd
            && !k.mods.ctrl
            && !k.mods.alt
            && s.text_editing.is_none()
            && !s.alt_field.focused
            && !s.comment_field.focused
            && matches!(&k.key, Key::Text(t) if t == "\\")
        {
            s.toggle_photo_before_after();
            return Some(true);
        }
        if s.creative.mode == crate::creative_state::EditorMode::Vector
            && !k.mods.cmd
            && !k.mods.ctrl
            && !k.mods.alt
            && s.text_editing.is_none()
            && !s.alt_field.focused
            && !s.comment_field.focused
            && s.field_entry.is_none()
        {
            match &k.key {
                Key::Text(t) if t.eq_ignore_ascii_case("p") => {
                    s.set_vector_tool(crate::vector_motion_state::VectorTool::Pen);
                    return Some(true);
                }
                Key::Text(t) if t.eq_ignore_ascii_case("a") => {
                    s.set_vector_tool(crate::vector_motion_state::VectorTool::NodeEdit);
                    return Some(true);
                }
                Key::Enter
                    if s.vm.vector_tool == crate::vector_motion_state::VectorTool::Pen
                        || s.vm.pen_node.is_some() =>
                {
                    s.pen_close_path();
                    return Some(true);
                }
                _ => {}
            }
        }
        if s.creative.mode == crate::creative_state::EditorMode::Motion
            && !k.mods.cmd
            && !k.mods.ctrl
            && !k.mods.alt
            && s.text_editing.is_none()
            && !s.alt_field.focused
            && !s.comment_field.focused
            && s.field_entry.is_none()
            && matches!(&k.key, Key::Text(t) if t == " ")
        {
            s.toggle_motion_playing();
            return Some(true);
        }
        // A bare letter picks a tool. After the chords, so `⌘V` is paste and
        // not the select tool, which is the one pair that would otherwise
        // collide.
        if let Some(tool) = keys::tool(k) {
            s.choose_tool(tool);
            return Some(true);
        }
    }

    None
}
