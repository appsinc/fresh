//! The shell's frame: the window floor, the stage size, and the one
//! function that routes a frame to splash, gate, dashboard, editor or
//! gallery.
//!
//! Split from `main.rs` at the 800-line cap.

use rune::{Cx, El, col, row};
use ui::c;
use ui::tokens::Palette;

use crate::{Place, State, canvas_host, home, live, screens, signin, splash};

/// The smallest window we let a person make.
///
/// **Derived, not chosen.** The height is the tab bar plus the rail's docked
/// foot (`container::RAIL_DOCK` — the invite card, the account row and the
/// footer link) plus room for the search field and a nav row or two above it.
/// Below this the account block — the only way to reach Settings or sign out
/// — would have to be clipped, and `chrome::rail_docked` exists precisely so
/// that cannot happen quietly. The width is the rail plus enough content
/// column to show a file row with its date.
pub(crate) const FLOOR: (f32, f32) = (
    ui::tokens::container::RAIL + 360.0,
    36.0 + ui::tokens::container::RAIL_DOCK + 140.0,
);

/// The size every screen was drawn at, from `docs/specs/0013-design-conventions.md`.
///
/// A capture at any other size cannot be compared to its artboard: the rail and
/// the inspector are fixed pixel widths, so a narrower window does not scale the
/// layout down, it takes the difference out of the canvas.
pub(crate) const STAGE_W: f32 = 1440.0;
pub(crate) const STAGE_H: f32 = 900.0;

// **There is no caption strip, and the window is exactly the artboard.**
//
// There was one: a 22px line naming the screen, stacked above a 1440 × 900
// stage, which made the window 922 tall. That was correct for the gallery and
// wrong for the product, because the live editor fills its window rather than
// sitting on a stage, so a live capture came out 1440 × 922 and could not be
// laid over a 1440 × 900 artboard without someone doing arithmetic in their
// head and getting it right every time.
//
// What the caption bought was a screenshot that names itself in a pull
// request. The file name already does that. What it cost was the one
// guarantee worth having: that a capture and its artboard are the same
// rectangle.

pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    // **The OS preference is read here, every frame, rather than cached.**
    // macOS can change appearance while the window is open; a value copied
    // into state at launch is right once and then quietly wrong.
    let dark = s.theme.is_dark(cx.system_dark());
    let p = Palette::new(dark);

    // In front of everything, including the gate: the splash is what covers the
    // launch work that decides whether the gate is even needed.
    if s.splash_on && !s.splash.done() {
        return splash::view(&s.splash, &s.auth, p, dark);
    }
    if s.signin {
        return signin::view(s, p);
    }
    if s.canvas {
        return canvas_host::canvas_view(&p);
    }
    // Settings and the invite sheet are destinations *inside* the dashboard,
    // reached from its rail and keeping its chrome, so the dashboard draws
    // them. Leaving this as `Dashboard` alone sent both scenes to the gallery,
    // which rendered D-01 and produced two byte-identical captures of a screen
    // nobody had asked for.
    if matches!(s.place, Place::Dashboard | Place::Settings | Place::Invite) {
        return home::view(s, p);
    }
    if s.live {
        return live::live_view(s, p, dark);
    }

    col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(screens::nth(s.screen, p)),
        )
}
