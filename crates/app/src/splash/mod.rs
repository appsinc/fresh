//! The first second of the app.
//!
//! # What this is
//!
//! A designer's first impression of a design tool is formed before they have
//! read a word of it, and ours was a window that appeared already telling them
//! to go and finish something in their browser. This is the screen in front of
//! that.
//!
//! # The idea
//!
//! **The mark builds itself the way the tool builds anything.** The outline is
//! traced like a closed path under the pen tool, the gradients flood in behind
//! it, the sphere is drawn and filled, and then the whole thing is *selected* —
//! four crop marks snap around it, which is the first gesture every designer
//! recognises and the same one `signin.rs` already uses to frame D-01. By the
//! time the wordmark arrives, the screen has shown what the product is without
//! claiming anything.
//!
//! It opens on the app icon's own plate, at the app icon's own corner radius,
//! because the thing the user clicked a quarter-second ago was that icon in the
//! Dock. The splash is that icon, continuing.
//!
//! # The rule this screen lives under
//!
//! **A splash that makes launch slower is a splash that should not ship.** This
//! one covers work that already happens: `setup` fires `auth::resume` on a
//! thread at launch, which reads the keychain and may refresh a token over the
//! network, and until it answers there is nothing honest to show. So the beat is
//! paced to that window rather than added in front of it, and
//! [`Splash::ready_to_leave`] holds only until the *mark is finished*, never for
//! the rest of the choreography. A warm launch with a slow network sees the
//! whole thing; a cold launch with no account to restore sees about a second.
//!
//! The one thing it will not do is cut away mid-stroke. A half-drawn logo
//! dissolving is worse than the 300 ms it costs to finish the stroke, and that
//! is the only time this screen ever spends that the launch did not already owe.
//!
//! # Everything here is a function of one number
//!
//! `elapsed` goes in; every position, scale, alpha and trim comes out. No
//! property has its own timer and nothing accumulates frame to frame.
//!
//! That is not tidiness, it is the only way a capture can be evidence. Six
//! sign-in scenes once resolved back to Idle before their frame was taken, and
//! each was a faithful screenshot of a state nobody had rendered (`main.rs`,
//! `auth_auto`). `--scene splash-trace-dark` sets a number and gets the same
//! image on any machine, at any speed, under a debugger.

mod field;
pub(crate) mod mark;

use rune::Tx;
use rune::shape::LineCap;
use rune::{Color, Easing, El, Spring, col, el, text};
use ui::c;
use ui::control::{label_style, title_style};
use ui::tokens::{Palette, space};

use crate::State;
use crate::signin::SignIn;

/// The plate's side, which sets the scale of everything else on the screen.
const PLATE: f32 = 168.0;

/// How far the crop marks stand off the plate, and how long their arms are.
///
/// Both are `signin.rs`'s numbers scaled to this plate — the marks on the two
/// screens are the same object, and a designer flipping between them will see
/// it instantly if they are not.
const STANDOFF: f32 = 14.0;
const ARM: f32 = 22.0;
const STROKE: f32 = 1.5;

/// The beats, in seconds from the first frame.
///
/// They overlap on purpose. A sequence where each step waits for the last reads
/// as a list of things happening; an overlap reads as one thing happening.
mod beat {
    /// The plate arrives first and almost instantly — it is the Dock icon, and
    /// it should feel like it was already there.
    pub(super) const PLATE: (f32, f32) = (0.00, 0.22);
    /// The outline, drawn at close to a constant speed because that is what a
    /// pen does. `Easing::DRAW_ON` was the obvious choice and the wrong one: it
    /// spends 76% of itself in the first half of its window, so the outline was
    /// finished by the midpoint and the rest of the beat showed nothing.
    pub(super) const TRACE: (f32, f32) = (0.06, 0.62);
    /// The three bracket gradients flooding in. Starts before the outline
    /// closes, which is what makes the paint feel like it is chasing the pen.
    pub(super) const PAINT: (f32, f32) = (0.46, 0.84);
    /// The sphere filling, after its own circle has closed.
    pub(super) const BEAD: (f32, f32) = (0.60, 0.88);
    /// The construction line evaporating once the paint has settled.
    pub(super) const RIM: (f32, f32) = (0.68, 0.94);
    /// Selection. Starts while the paint is still arriving, so the marks land
    /// on a mark that is still settling rather than on a finished picture.
    pub(super) const MARKS: (f32, f32) = (0.76, 1.06);
    pub(super) const WORD: (f32, f32) = (0.94, 1.22);
    pub(super) const STATUS: (f32, f32) = (1.08, 1.36);
    /// The whole choreography, for the ground's reveal.
    pub(super) const FULL: f32 = 1.36;
}

/// The earliest the splash may leave: the moment the mark is complete.
///
/// The end of [`beat::RIM`], which is the last beat that changes the *mark*.
/// Everything after it — the crop marks, the wordmark, the status line — is
/// commentary the hand-off is allowed to cut into. Not zero, and not
/// [`beat::FULL`]. See the module header: this is the single number that decides
/// whether this screen costs the user anything.
const FLOOR: f32 = beat::RIM.1;

/// How long the hand-off to D-01 takes.
const EXIT: f32 = 0.30;

// What the floor means, checked when the crate compiles rather than when a test
// runs. These are three constants and one relationship between them, so the
// right moment to catch a bad edit is the build — not an afternoon later when
// somebody notices the splash is cutting the sphere in half.
const _: () = {
    assert!(
        FLOOR == beat::RIM.1,
        "the floor is the last beat that changes the mark itself"
    );
    assert!(
        FLOOR > beat::PAINT.1 && FLOOR > beat::BEAD.1,
        "every beat that builds the mark has landed by the floor"
    );
    assert!(
        FLOOR < beat::FULL,
        "while the commentary after it (marks, wordmark, status) may be cut into"
    );
};

/// The mark's size at the end of the hand-off.
///
/// D-01 draws its lockup at 40 points, so the mark finishes the exit at the
/// size it is about to reappear at. Ending anywhere else makes the hand-off a
/// cut; ending here makes it a landing.
const LANDING: f32 = 40.0 / mark_side();

const fn mark_side() -> f32 {
    PLATE * 0.6875
}

/// Where the splash has got to.
///
/// One clock and one flag. Deliberately not a phase enum: an enum would let the
/// view ask *which* phase and draw a different tree per answer, and the overlap
/// that makes this read as one movement would be the first casualty.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Splash {
    /// The frame clock at the first frame, or `None` before it.
    started: Option<f64>,
    /// Seconds since the first frame. The only input the view takes.
    pub(crate) elapsed: f32,
    /// The frame clock when the hand-off was asked for.
    left_at: Option<f64>,
    /// Seconds since the hand-off began, once it has.
    gone: f32,
    /// Held at a fixed moment for a capture, and deaf to the clock.
    ///
    /// **Not an optimisation, and not optional.** `poll` ticks the splash on
    /// every frame for every state, so without this a posed splash is advanced
    /// back to zero before its frame is taken — and at zero the plate has no
    /// alpha, the trace is empty and the type has no opacity. All twelve splash
    /// captures came back as a blank background, with `--snap` reporting one
    /// frame, 60 fps and no error at all.
    posed: bool,
}

impl Splash {
    /// The splash posed at `elapsed` seconds, with its clock stopped.
    ///
    /// **This is how a scene captures a moving screen.** The result is `posed`,
    /// so [`Splash::tick`] refuses it — `poll` goes on calling tick every frame
    /// and the pose does not move. `--scene splash-trace-dark` therefore renders
    /// the same pixels on a fast Mac, a slow one, and a loaded CI runner, which
    /// is the only condition under which a screenshot of an animation is
    /// evidence of anything.
    #[must_use]
    pub(crate) const fn at(elapsed: f32) -> Self {
        Self {
            started: None,
            elapsed,
            left_at: None,
            gone: 0.0,
            posed: true,
        }
    }

    /// The splash posed `gone` seconds into its hand-off.
    #[must_use]
    pub(crate) const fn leaving_at(elapsed: f32, gone: f32) -> Self {
        Self {
            started: None,
            elapsed,
            // Any value will do: only `tick` reads it, and `posed` is what
            // stops tick. It is `Some` because that is what `leaving` asks.
            left_at: Some(0.0),
            gone,
            posed: true,
        }
    }

    /// Advance to the frame clock `now`, and say whether anything moved.
    ///
    /// Takes the clock rather than a delta so a dropped frame does not shorten
    /// the animation: the beat is wall-clock choreography, not a frame count.
    /// Both clocks are read from the same `now` so the hand-off cannot drift
    /// away from the beat it interrupts.
    pub(crate) fn tick(&mut self, now: f64) -> bool {
        if self.posed {
            return false;
        }
        // The first frame is a change even though `elapsed` is still zero: it
        // is the frame that turns a default `Splash` into a running one, and
        // reporting it as nothing moving leaves the window showing whatever
        // preceded it until something else asks for a commit.
        let first = self.started.is_none();
        let start = *self.started.get_or_insert(now);
        let elapsed = (now - start).max(0.0) as f32;
        let gone = self.left_at.map_or(0.0, |at| (now - at).max(0.0) as f32);
        let moved = elapsed != self.elapsed || gone != self.gone;
        self.elapsed = elapsed;
        self.gone = gone;
        first || moved
    }

    /// Whether the mark has finished drawing, so leaving would not cut a stroke.
    #[must_use]
    pub(crate) fn ready_to_leave(&self) -> bool {
        self.elapsed >= FLOOR
    }

    /// Begin the hand-off at `now`. Idempotent: launch work can answer twice,
    /// and the second answer must not restart the exit.
    pub(crate) fn leave(&mut self, now: f64) {
        self.left_at.get_or_insert(now);
    }

    /// Whether the hand-off has begun.
    #[must_use]
    pub(crate) fn leaving(&self) -> bool {
        self.left_at.is_some()
    }

    /// Whether the splash is finished and the screen behind it should show.
    #[must_use]
    pub(crate) fn done(&self) -> bool {
        self.leaving() && self.gone >= EXIT
    }

    /// Whether this splash is held at a fixed moment for a capture.
    ///
    /// Only `scenes_match_screens` reads it, so it is `cfg(test)` rather than
    /// carrying a dead-code allow — the same treatment `CanvasCompositor::stats`
    /// gets next door. It reads existing state and changes no behaviour, which
    /// is what keeps it clear of `AGENTS.md`'s rule against test-only branches:
    /// there is no branch, and nothing about the built program differs.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_posed(&self) -> bool {
        self.posed
    }

    /// How far into the hand-off, 0 to 1.
    fn exit(&self) -> f32 {
        if self.leaving() {
            (self.gone / EXIT).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// `t` mapped to 0..1 across `[from, to]`, then eased by `curve`.
///
/// Clamped at both ends rather than extrapolated: a beat that overshoots its
/// window because the first frame was slow must land on its value, not sail
/// past it.
fn stage(t: f32, (from, to): (f32, f32), curve: Easing) -> f32 {
    if to <= from {
        return f32::from(t >= to);
    }
    curve.eval(((t - from) / (to - from)).clamp(0.0, 1.0))
}

/// A spring sampled at `t` seconds after `at`, settling from 0 to 1.
///
/// Rune's own spring rather than an eased curve, because the overshoot is the
/// point: the plate and the crop marks are the two things that should feel
/// *placed*, and a spring is what placement sounds like.
fn settle(t: f32, at: f32, spring: Spring) -> f32 {
    if t <= at {
        return 0.0;
    }
    spring.sample(0.0, 0.0, 1.0, t - at).0
}

/// What the screen says it is doing, which has to be true.
///
/// The defect this replaces: `setup` puts sign-in into `Waiting` at launch to
/// resume a session from the keychain, and `Waiting` renders *"Finish in your
/// browser — this window is listening"*. No browser was opened. Every launch
/// told the user to go and do something that did not exist.
fn status(auth: &SignIn) -> &'static str {
    match auth {
        SignIn::Waiting => "Restoring your session",
        SignIn::Done(_) => "Welcome back",
        // A failed resume is not a failure the user has to see here — D-01 is
        // about to ask them to sign in, which is the whole remedy.
        SignIn::Idle | SignIn::Failed(_) => "Ready",
    }
}

/// The splash.
pub(crate) fn view(s: &Splash, auth: &SignIn, p: Palette, dark: bool) -> El {
    let t = s.elapsed;
    let out = s.exit();

    // The ground arrives with the mark and then stays. It fades on the way out
    // slightly ahead of everything else, so the screen is already quiet by the
    // time the content goes.
    let reveal = stage(t, (0.0, beat::FULL), Easing::EASE_OUT) * (1.0 - out.powf(0.7));

    col()
        .key("splash")
        .w_full()
        .h_full()
        .center()
        .fill(c(p.bg))
        .child(
            field::bloom(reveal, dark)
                .absolute(0.0, 0.0)
                .w_full()
                .h_full(),
        )
        .child(stage_content(auth, p, t, out))
}

fn stage_content(auth: &SignIn, p: Palette, t: f32, out: f32) -> El {
    // One scale for the whole lockup, running from the plate's spring at the
    // start to the landing size at the end. Two separate transforms would let
    // the mark and its plate drift apart by a pixel mid-flight, which is the
    // kind of thing that reads as "cheap" without ever being nameable.
    let grow = settle(t, beat::PLATE.0, Spring::new(0.42, 0.18));
    let enter = 0.88 + 0.12 * grow;
    let scale = enter * (1.0 - out) + LANDING * out;

    col()
        .key("stage")
        .center()
        .scale(scale)
        .layer_opacity(1.0 - out.powf(1.6))
        .child(plate(t))
        .child(marks(p, t, out))
        .child(wordmark(p, t))
        .child(status_line(auth, p, t))
}

/// The app icon's plate, carrying the mark.
///
/// The mark is a [`rune::shape::Shape`] on this element rather than a child,
/// which is what lets one `trace` number drive stroke and fill together — see
/// [`mark::mark`]. It also means the plate and the mark cannot be laid out
/// apart from one another.
fn plate(t: f32) -> El {
    let build = mark::Build {
        trace: stage(t, beat::TRACE, Easing::EASE_IN_OUT),
        paint: stage(t, beat::PAINT, Easing::EASE_OUT),
        bead: stage(t, beat::BEAD, Easing::EASE_OUT),
        rim: 1.0 - stage(t, beat::RIM, Easing::EASE_IN_OUT),
    };
    let (side, offset) = mark::mark_in_plate(PLATE);
    // The plate itself fades up fast; it is a surface, not an event.
    let ink = Color::srgb(mark::PLATE_INK).alpha(stage(t, beat::PLATE, Easing::EASE_OUT));

    el().key("plate")
        .w(PLATE)
        .h(PLATE)
        .radius(mark::plate_radius(PLATE))
        .fill(ink)
        .shape(mark::mark(side, [offset, offset], build))
        .mt(0.0)
}

/// The four crop marks: the mark, selected.
///
/// Each corner is two strokes meeting at its own corner, so an arm reads as one
/// bracket rather than two stray lines — `signin.rs`'s construction, because
/// these are meant to be the same object on both screens.
///
/// **Drawn from the plate's measured rectangle**, and a *sibling* of it:
/// `shape_between` resolves its keys among siblings and silently draws nothing
/// from a parent. That cost a session once already.
fn marks(p: Palette, t: f32, out: f32) -> El {
    // The arms spring out from the plate's corners. On the way out they keep
    // going — past the plate, off the screen — which is the gesture that says
    // the selection has been let go rather than switched off.
    let land = settle(t, beat::MARKS.0, Spring::new(0.34, 0.22)).clamp(0.0, 1.4);
    let gap = STANDOFF * land + STANDOFF * 6.0 * out * out;
    let arm = ARM * land.min(1.0);
    let ink = c(p.accent).alpha((land.min(1.0) * (1.0 - out)).clamp(0.0, 1.0));

    el().key("marks")
        .w_full()
        .h(0.0)
        .shape_between(["plate".to_owned()], move |rects, shape| {
            let Some([[x, y, w, h]]) = rects else {
                return shape;
            };
            if arm <= 0.01 {
                return shape;
            }
            let (l, r) = (x - gap, x + w + gap);
            let (top, bottom) = (y - gap, y + h + gap);
            [
                ((l, top), (1.0, 1.0)),
                ((r, top), (-1.0, 1.0)),
                ((l, bottom), (1.0, -1.0)),
                ((r, bottom), (-1.0, -1.0)),
            ]
            .into_iter()
            .fold(shape, |out, ((cx, cy), (dx, dy))| {
                out.line([cx, cy], [cx + arm * dx, cy], STROKE, LineCap::Round, ink)
                    .line([cx, cy], [cx, cy + arm * dy], STROKE, LineCap::Round, ink)
            })
        })
}

/// The wordmark, rising a few points as it arrives.
///
/// Six points, not twenty. The distance is there to give the fade a direction,
/// not to be noticed as travel.
fn wordmark(p: Palette, t: f32) -> El {
    let k = stage(t, beat::WORD, Easing::ENTER);
    col()
        .key("word")
        .center()
        .w_full()
        .mt(space::S9 + 6.0 * (1.0 - k))
        .layer_opacity(k)
        .child(text("Fresh").font(title_style()).color(c(p.text)))
}

/// What the app is actually doing, in words that are true.
fn status_line(auth: &SignIn, p: Palette, t: f32) -> El {
    let k = stage(t, beat::STATUS, Easing::ENTER);
    col()
        .key("status")
        .center()
        .w_full()
        .mt(space::S4)
        .layer_opacity(k)
        .child(
            text(status(auth))
                .font(label_style())
                .color(c(p.text_faint)),
        )
}

/// The finished mark, at `side` points, as an element anything can place.
///
/// **D-01 uses this, and that is the point.** The splash's hand-off shrinks the
/// lockup to exactly [`LANDING`] — 40 points — and then D-01 draws its own
/// lockup at 40 points in the same place. If the two were different pictures the
/// hand-off would be a cut; because they are the same geometry at the same size,
/// it is a landing.
///
/// D-01 drew `ui::icon::FRAME` before this existed: a generic grid glyph,
/// standing in for the logo on the one screen that is nothing but the logo.
#[must_use]
#[allow(dead_code)]
pub(crate) fn finished_mark(side: f32) -> El {
    el().key("fresh-mark").w(side).h(side).shape(mark::mark(
        side,
        [0.0, 0.0],
        mark::Build {
            trace: 1.0,
            paint: 1.0,
            bead: 1.0,
            // Zero. The construction line belongs to the splash, and a logo
            // that keeps it is not the logo.
            rim: 0.0,
        },
    ))
}

// ---------------------------------------------------------------------------
// Driving it.
//
// These two live here rather than in `main.rs` because that file reached the
// 800-line cap the moment they were added to it, and because the rule the
// first one encodes is this screen's rule rather than the shell's.
// ---------------------------------------------------------------------------

/// Step the splash, and decide whether it is time to hand over to D-01.
///
/// Split out of [`poll`] so it can be tested: `poll` needs a `Tx`, and a `Tx`
/// needs a live runtime, while the rule this function encodes — *leave once the
/// mark is finished and launch has nothing outstanding* — is the whole claim
/// that the splash costs the user nothing.
///
/// Returns whether the view has to be rebuilt.
pub(crate) fn advance(s: &mut State, now: f64) -> bool {
    if !s.splash_on || s.splash.done() {
        return false;
    }
    let moved = s.splash.tick(now);
    // `auth_rx` is `Some` exactly while a resume is in flight. `None` means the
    // keychain and the network have both answered — or were never asked, which
    // is the same thing from here.
    if !s.splash.leaving() && s.splash.ready_to_leave() && s.auth_rx.is_none() {
        s.splash.leave(now);
        return true;
    }
    moved
}

/// [`advance`], plus the request for another frame.
///
/// **`wake_after(ZERO)` is what keeps the animation running.** Rune draws on
/// demand: without a standing request the window renders the first frame and
/// then sits there, which is a still image of a logo mid-stroke. Asking from
/// `poll` is the documented way to step an app's own motion at the display's
/// rate — on macOS that is the display link, so this paces rather than spins —
/// and the request stops the moment the splash is done.
pub(crate) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let changed = advance(s, now);
    if s.splash_on && !s.splash.done() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    changed
}

#[cfg(test)]
mod tests;
