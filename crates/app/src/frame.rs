//! The frame loop: what happens once at startup, and what happens every
//! frame after that.
//!
//! Split from `main.rs` at the 800-line cap. Nothing changed in the move.
//!
//! **`poll` is where every answer from another thread lands** — the auth
//! flow, the workspace fetches, the document socket, an agent's MCP write,
//! and the workspace feed that says a colleague changed something (D-098).
//! Each one is a channel or a queue drained here, because a `Tx` only exists
//! inside this function and several of them need one.

use rune::Tx;

use crate::{State, auth, manage, mcp_workspace, session, signin, splash};

/// Keep the waker, and try to resume a session without showing a browser.
///
/// Somebody who signed in yesterday should find the app already signed in.
pub(crate) fn setup(s: &mut State, waker: rune::Waker) {
    s.waker = Some(waker.clone());
    // The MCP mount wakes the loop when an agent writes, or the edit would
    // sit in the inbox until the next keystroke.
    s.agent.set_waker(waker.clone());
    if !s.auth_auto {
        return;
    }
    s.auth = signin::SignIn::Waiting;
    s.auth_rx = Some(auth::resume_async(Some(waker)));
}

/// Collect whatever the auth thread has finished.
///
/// Returns `true` only when something changed, so an idle app still draws
/// nothing — `poll` runs every frame and committing on every one of them would
/// rebuild the tree sixty times a second for no reason.
pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;

    s.clock = now;
    // A confirmation that never expires is a label.
    //
    // **The app has to stay awake for the whole window, not just the frame
    // that clears it.** Rune stops polling an idle app, so returning `true`
    // only on expiry means the expiry is never reached: the button said
    // "Copied" until something unrelated caused a redraw.
    let confirming = s.copied.is_some();
    if s.copied
        .as_ref()
        .is_some_and(|(_, at)| now - at > ui::control::COPIED_FOR)
    {
        s.copied = None;
    }

    // The splash first, because it is the only thing on screen while it runs
    // and it has to keep drawing whether or not the auth thread has anything
    // to say.
    let motion_anim = s.live && s.vm.motion_playing && s.auth_auto && s.advance_motion_clock(now);
    let animating = splash::poll(s, now, tx)
        || confirming
        || motion_anim
        || (s.live && s.creative.shader_playing && s.has_animated_shaders() && s.auth_auto);

    // A field asked for the keyboard; this is the first frame with a `Tx` to
    // ask through.
    if let Some(key) = s.focus_field.take() {
        tx.focus(key, false);
    }
    s.flush_import(tx);

    // The search box, every frame. Rune owns the field now and gives no
    // change hook, so this is where a new term is noticed (`manage::keys`).
    let searched = s.live_search() || s.find_changed();

    // The document, every frame: a message that arrived on the socket thread
    // is only in the document once this runs, and a reconnect only happens
    // because a tick noticed the socket had gone.
    // **An agent's edit lands now, not on the next keystroke.** The drain
    // lived in the key handler with a comment saying this shell had no frame
    // hook; this is the frame hook. The key handler keeps its own drain for
    // the op that arrives in the same instant as a key.
    // D-18: the in-place editor's content lands as an op on the frame the
    // keystroke happened, which is what makes it visible to the agent mount
    // and a peer in the same breath.
    let mut synced = s.sync_text_edit();
    // The Alt text field (0045), the same bargain: reload on a new
    // selection, write the moment the field moves.
    synced |= s.sync_alt_edit();
    // The overlay can only be placed once the canvas has been measured,
    // which happens after the first view build: flip once so the frame
    // that learns the rect also draws the editor there.
    let placeable = s.text_edit_rect().is_some();
    if placeable != s.text_overlay_placed {
        s.text_overlay_placed = placeable;
        synced = true;
    }
    let agent_ops = s.agent.drain();
    if !agent_ops.is_empty() {
        s.doc.incorporate(&agent_ops);
        s.record_agent_handshake("mcp_write", &format!("{} ops applied", agent_ops.len()), 4);
        s.migrate_pages();
    }
    // Sync Option-hover measure state from live OS modifiers/pointer without
    // clobbering headless `--scene` capture fixtures where `auth_auto == false`
    // and no pointer has entered the window yet.
    let alt_changed = if s.auth_auto || s.pointer.is_some() {
        s.set_alt_held(tx.mods().alt) | s.update_hover()
    } else {
        false
    };
    let mut changed =
        synced || !agent_ops.is_empty() || searched || alt_changed || s.doc.tick(now) > 0;
    if changed {
        // A collaborator's op is an edit to the same document an agent reads
        // over local MCP, so the mount hears about it too (D-020).
        let arrived = s.doc.drain_arrived();
        s.agent.record(&arrived);
        s.edits += 1;
        // **A document that arrived without a page gets one** (D-100). Here
        // rather than at open, because a document arrives over the socket
        // some frames after the file does, and running it at open would
        // migrate an empty editor and then do nothing to the real one.
        changed |= s.live && s.migrate_pages();
    }
    // **The falling edge of "syncing" is what "saved" means.** Watching for
    // the word alone would restamp the time on every idle frame, so the strip
    // would say "Saved just now" forever on a document nobody had touched.
    let syncing = s.doc.status_label() == "syncing";
    if s.was_syncing && !syncing && s.doc.status_label() == "synced" {
        s.saved_at = Some(now);
        changed = true;
    }
    s.was_syncing = syncing;

    // **The edges the status strip cannot shout (D-59).** The strip reports
    // state; these transitions are events, and a failed save that only dims
    // a dot is a failed save nobody saw.
    let sync_now = s.doc.status_label();
    if sync_now != s.last_sync {
        if sync_now == "conflict" {
            s.toast(
                crate::toast::Tone::Reject,
                "Couldn't sync changes",
                "Another editor saved first. Reload, then try again.",
            );
        }
        // Only the offline edge that has work in flight: going quiet while
        // idle is the strip's business, not a shout.
        if sync_now == "offline" && s.last_sync == "syncing" {
            s.toast(
                crate::toast::Tone::Caution,
                "Offline",
                "Edits are kept here and sync when the connection returns.",
            );
        }
        s.last_sync = sync_now;
        changed = true;
    }
    // D-47: a peer arrived, moved, left or expired — the repaint edge ops
    // already have and presence did not, which left cursors frozen until
    // something else caused a frame.
    changed |= s.doc.take_presence_dirty();
    // **An idle editor must keep announcing.** Rune stops polling an app at
    // rest, which starved the heartbeat and expired this editor from every
    // other screen within ten seconds of its person stopping. One timed
    // wake per heartbeat while the room is live; the same cure the toasts
    // needed, for the same reason.
    if s.doc.status_label() != "offline" && s.place == crate::Place::Editor {
        tx.wake_after(std::time::Duration::from_secs_f64(
            sync::presence::HEARTBEAT,
        ));
    }

    // D-48: a followed editor's pointer pulls the viewport, one eased step
    // a frame. Live-state only — the tree does not change — but the canvas
    // must redraw, which `changed` buys.
    changed |= s.follow_viewport();

    changed |= s.poll_share();
    changed |= s.poll_share_patch();
    changed |= s.poll_comments();
    changed |= s.poll_comment_write();
    changed |= s.poll_figma();
    changed |= s.poll_web_io();

    // Typing in the palette re-arms the first match: the lit row is an
    // answer to the query, and a stale index would light a survivor of the
    // previous one.
    if (s.palette_open || s.insert_open) && s.palette_field.text != s.palette_last_query {
        s.palette_last_query = s.palette_field.text.clone();
        s.palette_index = 0;
        changed = true;
    }
    let (expired, _) = s.tick_toasts(now);
    changed |= expired;
    // **A toast's countdown needs a wake the frame loop will not give it.**
    // Rune stops polling an app at rest, so an expiry that waits for the
    // next frame waits for the next mouse move — the first cut stayed on
    // screen until the pointer happened to pass. One timed wake per toast
    // window, not a 60fps spin: `wake_after` uses no timer thread.
    if let Some(oldest) = s.toasts.first() {
        let remaining = (crate::toast::SHOWN_FOR - (now - oldest.at)).max(0.0);
        // A short cadence rather than one wake at expiry: the artboard's
        // countdown bar drains while the toast is up, and a bar that only
        // repaints at the end is a static decoration.
        tx.wake_after(std::time::Duration::from_secs_f64(
            remaining.min(0.2) + 0.05,
        ));
        changed = true;
    }

    changed |= session::landing(s);
    changed |= session::workspace(s);
    changed |= manage::poll(s);
    // The asset store (0045), both directions. New references in the
    // document want bytes the cache does not hold: scanned when an edit
    // landed, never per frame. Then the queue: requeue what the last drain
    // could not land, start a new one when there is work and a token to do
    // it with. Offline costs nothing: with no api the store keeps what it
    // holds and the canvas draws from the cache.
    if s.live && s.edits != s.assets_scanned {
        s.assets_scanned = s.edits;
        if let Some(file) = s.file.as_ref().map(|f| f.id.clone()) {
            let doc = s.doc.editor.document();
            let mut names: Vec<String> = Vec::new();
            for node in doc.nodes() {
                if let Some(class) = doc.get(node, "class") {
                    names.extend(doc::assets::names_in(class).iter().map(|n| (*n).to_owned()));
                }
            }
            s.assets.request(&file, names.clone());
            // New texels feed the compositor through image_revision alone:
            // it re-uploads the atlas and the scene when that moves.
            let _ = s.assets.decode_pass(&names);
        }
        // The svg nodes' rasters, in the same scan and on the same terms:
        // outside the file guard, because a raster needs no server: the
        // source and the paint are both in the document.
        let jobs = crate::svg_raster::jobs(&s.doc.editor, s.active());
        let _ = s.assets.raster_pass(&jobs);
    }
    let waker = s.waker.clone();
    let api = s.api.clone();
    changed |= s.assets.poll(api.as_ref(), waker);

    // **The agent's half of the dashboard** (D-094). Commands it staged are
    // carried out through the same actions the buttons call, so an agent's
    // rename is optimistic on exactly the same terms as a person's; then the
    // fold is republished so the agent's next read sees what it just did.
    if mcp_workspace::agent_commands(s) {
        s.record_agent_handshake("workspace_command", "live workspace", 3);
        changed = true;
    }
    // **Somebody else changed something.** The feed says which slice; the
    // refetch is the same one a manual refresh runs, which is what makes
    // this impossible to drift (D-098).
    changed |= s.live();

    let Some(rx) = s.auth_rx.as_ref() else {
        return animating || changed;
    };
    match rx.try_recv() {
        Ok(Ok(session)) => {
            s.signed_in(&session);
            s.auth = signin::SignIn::Done(session);
            s.auth_rx = None;
            true
        }
        // A resume that found nothing lands here as `Abandoned`, and the
        // honest screen for that is the idle one, not an error.
        Ok(Err(auth::AuthError::Abandoned)) if matches!(s.auth, signin::SignIn::Waiting) => {
            s.auth = signin::SignIn::Idle;
            s.auth_rx = None;
            true
        }
        Ok(Err(e)) => {
            s.auth = signin::SignIn::describe(&e);
            s.auth_rx = None;
            true
        }
        Err(TryRecvError::Empty) => animating || changed,
        Err(TryRecvError::Disconnected) => {
            s.auth = signin::SignIn::Failed("Sign-in stopped unexpectedly.".to_owned());
            s.auth_rx = None;
            true
        }
    }
}

/// Run `job` off the UI thread and wake the shell when it answers (native only).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn<T: Send + 'static>(
    waker: Option<rune::Waker>,
    job: impl FnOnce() -> T + Send + 'static,
) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = job();
        let _ = tx.send(answer);
        if let Some(wake) = waker {
            wake();
        }
    });
    rx
}

impl State {
    /// Drain browser file-picker and async PNG export channels.
    pub(crate) fn poll_web_io(&mut self) -> bool {
        use std::sync::mpsc::TryRecvError;

        let mut changed = false;
        if let Some(rx) = self.import_file_rx.as_ref() {
            match rx.try_recv() {
                Ok(Some((_name, bytes))) => {
                    self.import_file_rx = None;
                    match String::from_utf8(bytes) {
                        Ok(text) => self.import_source(&text),
                        Err(e) => {
                            self.import_status = Some(format!("Could not read that file: {e}."));
                            self.edits += 1;
                        }
                    }
                    changed = true;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.import_file_rx = None;
                    changed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = self.image_file_rx.as_ref() {
            match rx.try_recv() {
                Ok(Some((name, bytes))) => {
                    self.image_file_rx = None;
                    self.place_image_named(&name, bytes);
                    changed = true;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.image_file_rx = None;
                    self.tool = crate::tools::Tool::Select;
                    self.edits += 1;
                    changed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = self.export_web_rx.as_ref() {
            match rx.try_recv() {
                Ok(Ok((filename, bytes))) => {
                    self.export_web_rx = None;
                    self.toast(
                        crate::toast::Tone::Accept,
                        format!("Exported {filename}"),
                        "Downloaded to your browser".to_owned(),
                    );
                    self.export_status = Some(format!(
                        "Exported {filename} \u{00B7} {} KB",
                        bytes.div_ceil(1024)
                    ));
                    self.edits += 1;
                    changed = true;
                }
                Ok(Err(why)) => {
                    self.export_web_rx = None;
                    self.toast(crate::toast::Tone::Reject, "Export failed", why.clone());
                    self.export_status = Some(format!("Export failed: {why}"));
                    self.edits += 1;
                    changed = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.export_web_rx = None;
                    changed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        changed
    }
}
