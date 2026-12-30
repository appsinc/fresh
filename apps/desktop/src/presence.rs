//! D-47 — the people in the file, on the desktop's own canvas.
//!
//! The protocol half shipped with the browser shell (`0008-presence`); this
//! file is the viewport math the desktop adds. **Document space here is the
//! page's own coordinates** — the same space `document_scene`'s rects are in
//! — because two editors with different pans and zooms must still agree
//! where a cursor is. The canvas inset and the viewport transform are this
//! shell's business, applied on the way out and undone on the way in.

use rune::El;
use ui::tokens::Palette;

use crate::State;

impl State {
    /// Announce where this editor's pointer is, from element-local points.
    ///
    /// Called from the canvas's pointer-move alongside the hover tracking;
    /// the announcer throttles, so the per-move cost is a subtraction.
    pub(crate) fn announce_pointer(&mut self, x: f32, y: f32) {
        let (cx, cy) = self.to_canvas(x, y);
        let inset = crate::document_scene::INSET;
        self.doc.point(Some(sync::Cursor::new(
            (cx - inset).round() as i32,
            (cy - inset).round() as i32,
        )));
    }

    /// A peer's document-space cursor as window points, if it is on screen.
    ///
    /// `None` before the canvas has been measured, and for a cursor outside
    /// the canvas region — a peer panned somewhere else is still in the
    /// avatar stack, and a cursor pinned to the canvas edge would lie about
    /// where they are.
    #[must_use]
    pub(crate) fn peer_to_window(&self, cursor: sync::Cursor) -> Option<(f32, f32)> {
        let [sx, sy, sw, sh] = self.doc.surface();
        if sw <= 0.0 || sh <= 0.0 {
            return None;
        }
        let inset = crate::document_scene::INSET;
        let local_x = (cursor.x as f32 + inset - self.view.pan[0]) * self.view.zoom;
        let local_y = (cursor.y as f32 + inset - self.view.pan[1]) * self.view.zoom;
        if local_x < 0.0 || local_y < 0.0 || local_x > sw || local_y > sh {
            return None;
        }
        Some((sx + local_x, sy + local_y))
    }
}

/// Everyone else's pointer, placed in window points.
///
/// Attached at the live view's root, not inside the canvas: a cursor clipped
/// at the canvas edge would vanish halfway through leaving rather than
/// sliding out (the browser shell learned this first).
#[must_use]
pub(crate) fn cursors(s: &State, _p: Palette) -> Vec<El> {
    s.doc
        .peers()
        .cursors()
        .filter_map(|(peer, at)| {
            let (x, y) = s.peer_to_window(at)?;
            let tint = ui::presence::hue(peer.colour(ui::presence::PALETTE.len()));
            Some(
                ui::presence::cursor(&format!("cursor-{}", peer.actor), &peer.name, tint).pin(
                    Some(x),
                    Some(y),
                    None,
                    None,
                ),
            )
        })
        .collect()
}

/// The avatar strip and the "N editing" count for the top bar.
///
/// `None` while alone: D-47 draws the stack when there is a stack, and the
/// inspector's top bar is tight enough that an empty strip would still
/// spend the gap.
#[must_use]
pub(crate) fn top_bar(s: &State, _p: Palette) -> Option<El> {
    if s.doc.peers().is_empty() {
        return None;
    }
    let mut people: Vec<_> = s.doc.peers().peers().collect();
    people.sort_by_key(|peer| peer.actor);
    let mut strip = rune::row()
        .key("avatars")
        .gap(ui::tokens::space::S2)
        .center_y()
        // D-47's count, counting this editor: "2 editing" when one other
        // person is here.
        .child(
            rune::text(ui::presence::editing_label(s.doc.peers().len()))
                .font(ui::control::label_style())
                .color(ui::c(_p.text_faint))
                .mr(ui::tokens::space::S2),
        );
    for peer in people {
        let actor = peer.actor;
        let tint = ui::presence::hue(peer.colour(ui::presence::PALETTE.len()));
        strip = strip.child(
            ui::presence::avatar(&format!("av-{actor}"), &peer.name, tint)
                // Pressing somebody is following them (D-48); pressing them
                // again lets go.
                .on_press(move |st: &mut State| st.toggle_follow(actor)),
        );
    }
    Some(strip)
}

impl State {
    /// Start following a peer, or stop if they are already being followed
    /// (D-48). Pressing an avatar is the gesture, so it toggles.
    pub(crate) fn toggle_follow(&mut self, actor: u32) {
        let next = if self.doc.following() == Some(actor) {
            None
        } else {
            Some(actor)
        };
        self.doc.follow(next);
        self.edits += 1;
    }

    /// Stop following. Any deliberate viewport move calls this: a canvas
    /// that yanked itself back while you panned would be a fight, not a
    /// mode.
    pub(crate) fn break_follow(&mut self) {
        if self.doc.following().is_some() {
            self.doc.follow(None);
            self.edits += 1;
        }
    }

    /// Keep the viewport on the followed editor's pointer.
    ///
    /// Called from the frame loop. The wire carries their cursor, not their
    /// viewport, so following means keeping their pointer centred — which
    /// also reads honestly when they stop moving: the canvas rests.
    pub(crate) fn follow_viewport(&mut self) -> bool {
        let Some(actor) = self.doc.following() else {
            return false;
        };
        let Some((_, cursor)) = self
            .doc
            .peers()
            .cursors()
            .find(|(peer, _)| peer.actor == actor)
        else {
            return false;
        };
        let inset = crate::document_scene::INSET;
        let (w, h) = self.canvas_slot;
        let target = [
            cursor.x as f32 + inset - w / (2.0 * self.view.zoom),
            cursor.y as f32 + inset - h / (2.0 * self.view.zoom),
        ];
        if (self.view.pan[0] - target[0]).abs() < 0.5 && (self.view.pan[1] - target[1]).abs() < 0.5
        {
            return false;
        }
        // A step toward the target rather than a jump: a followed viewport
        // that teleports on every heartbeat reads as broken, not live.
        self.view.pan[0] += (target[0] - self.view.pan[0]) * 0.2;
        self.view.pan[1] += (target[1] - self.view.pan[1]) * 0.2;
        true
    }
}

/// D-48's pill: who is being followed, and the way out.
#[must_use]
pub(crate) fn follow_pill(s: &State, _p: Palette) -> Option<El> {
    let actor = s.doc.following()?;
    let peer = s.doc.peers().peers().find(|peer| peer.actor == actor)?;
    let tint = ui::presence::hue(peer.colour(ui::presence::PALETTE.len()));
    let name = peer.name.clone();
    Some(
        rune::row()
            .key("follow-pill")
            .center()
            .gap(ui::tokens::space::S4)
            .h(30.0)
            .px(ui::tokens::space::S4)
            .radius(ui::tokens::radius::PILL)
            .fill(ui::c(tint))
            .child(
                rune::text(format!("Following {name}"))
                    .font(ui::control::ui_style())
                    .color(ui::c(ui::presence::INK)),
            )
            .child(
                rune::row()
                    .key("exit")
                    .center()
                    .h(20.0)
                    .px(ui::tokens::space::S3)
                    .radius(10.0)
                    .fill(ui::c(ui::presence::INK))
                    .child(
                        rune::text("Exit")
                            .font(ui::control::label_style())
                            .color(ui::c(tint)),
                    )
                    .on_press(|st: &mut State| st.break_follow()),
            ),
    )
    .map(|pill| {
        rune::row()
            .key("follow-wrap")
            .w_full()
            .center()
            .child(pill)
            .pin(Some(0.0), Some(12.0), Some(0.0), None)
    })
}
