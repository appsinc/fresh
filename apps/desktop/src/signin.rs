//! D-01 as a working screen rather than a picture of one.
//!
//! Sits beside the gallery for the same reason `live` does: the 64 screens are
//! `fn(Palette) -> El` static renders, and this one is a function of state that
//! changes while you watch it.
//!
//! **The browser is another process, so the result arrives on a thread.** The
//! shell is woken by `Waker` and collects it in `poll`; without that the window
//! would sit on "Waiting for your browser" until the user happened to press a
//! key — a screen that only updates when you touch it, which is the exact trap
//! `handoff.md` records against `apps/web`.
//!
//! # The design
//!
//! **The screen is a frame on a canvas, and it says so.** A sign-in card with
//! a hairline border and a centred stack is what every tool ships; it tells a
//! designer nothing about what they have just opened. So this one is drawn the
//! way Fresh draws anything: a selected frame, outlined in the selection
//! colour, with its name on a tab above the top-left corner — the first thing
//! a designer recognises in any editor, and here it is the product
//! demonstrating itself before asking for anything.
//!
//! Three consequences worth keeping:
//!
//! 1. **The frame's name is the status.** `Sign in` becomes `Signing in…`,
//!    then `Signed in`. A label that was going to be decoration does a job, and
//!    the state is legible from the one place the eye already is.
//! 2. **The only accent on the screen is the selection.** Buttons carry their
//!    own weight through fill and border, so blue reads as *selected* rather
//!    than as *press me* — which is what blue means everywhere else in this app.
//! 3. **The mark is the headline.** A near-empty screen can carry a mark or a
//!    sentence; the mark says the same thing without asking to be read, and it
//!    leaves the three real choices as the only words with weight.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{body_style, label_style, title_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::auth::{AuthError, Session};
use crate::brand;

/// Where sign-in has got to. One value, so the screen cannot show two states.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) enum SignIn {
    #[default]
    Idle,
    /// The browser is open and we are listening on loopback.
    Waiting,
    /// Signed in. Holds the session so the next screen has it.
    Done(Session),
    /// Readable text, already shaped for a person rather than a log.
    Failed(String),
}

impl SignIn {
    /// What went wrong, in words a user can act on.
    pub(crate) fn describe(error: &AuthError) -> Self {
        Self::Failed(match error {
            AuthError::Abandoned => "Sign-in was not finished. Try again?".to_owned(),
            AuthError::StateMismatch => {
                "That reply did not match this request, so it was refused.".to_owned()
            }
            AuthError::Server(m) => format!("The sign-in server said: {m}"),
            AuthError::Local(m) => format!("Could not reach sign-in: {m}"),
        })
    }

    /// The colour of the frame's name. Selection blue, except when the tab is
    /// reporting a failure — a red sentence under a blue label reads as two
    /// unrelated facts.
    fn frame_tint(&self, p: Palette) -> rune::Color {
        match self {
            Self::Failed(_) => c(p.reject),
            _ => c(p.accent),
        }
    }

    /// The name on the frame's tab, which is also where the state is readable.
    fn frame_name(&self) -> &'static str {
        match self {
            Self::Idle => "Sign in",
            Self::Waiting => "Signing in…",
            Self::Done(_) => "Signed in",
            Self::Failed(_) => "Sign in failed",
        }
    }
}

/// The frame's own width. Everything inside is full-width within its padding,
/// so this one number sets the proportions of the whole screen.
const FRAME: f32 = 360.0;
/// Room around the frame for the crop marks, which are drawn outside it.
const BLEED: f32 = 14.0;
/// How far the marks stand off the surface. The name tab clears the top-left
/// mark by this much too, or the mark's arm runs through the label like a
/// strikethrough — which is exactly how it first rendered.
const STANDOFF: f32 = 7.0;
const INSET: f32 = 28.0;
/// macOS control height for a primary action. Matches D-01.
const ACTION: f32 = 40.0;
/// The mark's size in the lockup. The splash's hand-off ends here, so the two
/// screens have to agree — `splash::tests` asserts they do.
pub(crate) const LOCKUP_MARK: f32 = 40.0;

/// Which sign-in to start. The desktop names its provider so the browser does
/// not land on a page asking the same question again — `fresh_provider` on the
/// authorize request, signed by the server along with everything else.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Provider {
    GitHub,
    Google,
    /// No hint: the browser offers everything, including creating an account.
    Any,
}

/// D-01, wired (or D-02 Create account when chosen from the secondary link).
pub(crate) fn view(s: &State, p: Palette) -> El {
    if s.onboarding == crate::onboarding::OnboardingStep::CreateAccount {
        return crate::onboarding::create_account_live(s, p);
    }
    col()
        .key("d01-live")
        .w_full()
        .h_full()
        .center()
        .gap(space::S5)
        .fill(c(p.bg))
        .child(frame(s, p))
        .child(footnote(s, p))
}

/// The selected frame: a name tab, the surface it names, and the crop marks
/// that say it is selected.
///
/// **The marks are drawn from the surface's measured rectangle, not from
/// arithmetic.** `shape_between` hands the builder a keyed element's presented
/// rect, which matters more than it sounds: the card's height is the sum of a
/// font's metrics and whichever state is showing, so a hardcoded number would
/// be right in the screenshot and wrong the first time an error wrapped onto a
/// second line.
///
/// Corner marks rather than Figma's filled squares, for two reasons. They sit
/// wholly outside the surface, so nothing paints over them — a square centred
/// on the corner is half-hidden by the card, which is drawn after it. And a
/// crop mark is already our own: the Fresh logo is four of them.
fn frame(s: &State, p: Palette) -> El {
    col()
        .key("frame")
        .w(FRAME + BLEED * 2.0)
        .px(BLEED)
        .pb(BLEED)
        // The tab sits against the frame's left edge, as it does on a canvas.
        .child(
            row().key("tab").w_full().pb(STANDOFF + 4.0).child(
                text(s.auth.frame_name())
                    .font(label_style())
                    .color(s.auth.frame_tint(p)),
            ),
        )
        .child(
            col()
                .key("surface")
                .w_full()
                .padding(INSET)
                .gap(space::S8)
                .radius(radius::PANEL)
                .fill(c(p.panel))
                // **The outline is the selection, not a focus ring.** It is
                // the one accent on the screen, which is what makes it read as
                // the frame being selected rather than the card being active.
                .border(1.0, c(p.accent))
                .child(lockup(p))
                .child(body(s, p)),
        )
        .child(marks(p))
}

/// The crop marks, drawn from the surface's measured rectangle.
///
/// **Last, and a sibling of the surface, for two separate reasons.**
/// `shape_between` resolves its keys among siblings, so from the parent it
/// silently draws nothing — measured with a deliberately garish probe, after
/// the marks failed to appear and the code looked right. And a shape paints
/// under later children, so drawn any earlier the card would cover the half of
/// each mark that overlaps it.
fn marks(p: Palette) -> El {
    const ARM: f32 = 11.0;
    const GAP: f32 = STANDOFF;
    const STROKE: f32 = 1.25;
    let ink = c(p.accent);

    rune::el().key("marks").w_full().h(0.0).shape_between(
        ["surface".to_owned()],
        move |rects, shape| {
            let Some([[x, y, w, h]]) = rects else {
                return shape;
            };
            let (l, r) = (x - GAP, x + w + GAP);
            let (t, b) = (y - GAP, y + h + GAP);
            // Each corner is two strokes meeting at the mark's own corner, so
            // the arms read as one bracket rather than two stray lines.
            [
                ((l, t), (1.0, 1.0)),
                ((r, t), (-1.0, 1.0)),
                ((l, b), (1.0, -1.0)),
                ((r, b), (-1.0, -1.0)),
            ]
            .into_iter()
            .fold(shape, |out, ((cx, cy), (dx, dy))| {
                out.line(
                    [cx, cy],
                    [cx + ARM * dx, cy],
                    STROKE,
                    rune::LineCap::Round,
                    ink,
                )
                .line(
                    [cx, cy],
                    [cx, cy + ARM * dy],
                    STROKE,
                    rune::LineCap::Round,
                    ink,
                )
            })
        },
    )
}

/// Mark over wordmark. The logo, not a tagline.
///
/// **The real mark, at the size the splash hands it over at.** This drew
/// `ui::icon::FRAME` first — a generic grid glyph standing in for the logo on
/// the one screen that is nothing but the logo. The splash shrinks its lockup to
/// 40 points and dissolves; D-01 draws the same geometry at 40 points in the
/// same place, so what the eye sees is the mark settling rather than one picture
/// being swapped for another.
fn lockup(p: Palette) -> El {
    col()
        .key("lockup")
        .w_full()
        .center()
        .gap(space::S3)
        .child(crate::splash::finished_mark(LOCKUP_MARK))
        .child(text("Fresh").font(title_style()).color(c(p.text)))
}

/// Whatever the current state gives you to do.
fn body(s: &State, p: Palette) -> El {
    match &s.auth {
        SignIn::Idle => choices(p),
        SignIn::Waiting => col()
            .key("body")
            .w_full()
            .center()
            .gap(space::S4)
            .child(
                text("Finish in your browser")
                    .font(body_style())
                    .color(c(p.text)),
            )
            .child(
                text("This window is listening, and will carry on by itself.")
                    .font(label_style())
                    .color(c(p.text_faint)),
            ),
        SignIn::Done(_) => col()
            .key("body")
            .w_full()
            .center()
            .gap(space::S6)
            .child(
                text("You are signed in on this Mac.")
                    .font(body_style())
                    .color(c(p.text)),
            )
            .child(
                action("signout", "Sign out", None, false, p)
                    .on_press(|st: &mut State| st.sign_out()),
            ),
        SignIn::Failed(why) => col()
            .key("body")
            .w_full()
            .gap(space::S6)
            .child(
                // Red for the sentence only. The frame's tab already says the
                // state, so the outline does not have to shout it too.
                text(why.clone())
                    .font(label_style())
                    .color(c(p.reject))
                    .wrap(),
            )
            .child(choices(p)),
    }
}

/// The three ways in, in the order D-02 fixes: GitHub first, because the
/// documents are git repositories and most of our users already have one.
fn choices(p: Palette) -> El {
    col()
        .key("choices")
        .w_full()
        .gap(space::S3)
        .child(
            action(
                "github",
                "Continue with GitHub",
                Some(&brand::GITHUB),
                true,
                p,
            )
            .on_press(|st: &mut State| st.begin_sign_in(Provider::GitHub)),
        )
        .child(
            action(
                "google",
                "Continue with Google",
                Some(&brand::GOOGLE),
                false,
                p,
            )
            .on_press(|st: &mut State| st.begin_sign_in(Provider::Google)),
        )
        .child(
            action("email", "Continue with email", None, false, p)
                .on_press(|st: &mut State| st.begin_sign_in(Provider::Any)),
        )
}

/// A full-width action. Not `ui::control::button`: that one is 28pt and hugs
/// its label because that is right for a toolbar, and a screen asks for the
/// size it wants rather than the shared component growing a variant for one
/// caller.
fn action(key: &str, label: &str, mark: Option<&'static rune::Icon>, lead: bool, p: Palette) -> El {
    // **Weight without accent, and the same weight in both themes.** The
    // recommended path inverts — ink where the screen is paper and paper where
    // it is ink — so it is the highest-contrast object on the card either way.
    //
    // It was `raised` first, which is lighter than `well` in the dark palette
    // and *white* in the light one: on a near-white card the recommended
    // button came out quieter than the two below it. A weight that depends on
    // which way the palette happens to run is not a weight.
    let (fill, hover, stroke, fg) = if lead {
        (c(p.text), c(p.text_dim), c(p.text), c(p.bg))
    } else {
        (c(p.well), c(p.raised), c(p.line), c(p.text))
    };

    let mut inner = row().key("inner").center().gap(space::S4);
    if let Some(icon) = mark {
        inner = inner.child(rune::icon(icon, 16.0).color(fg));
    }
    inner = inner.child(text(label).font(body_style()).color(fg));

    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .w_full()
        .h(ACTION)
        .radius(radius::CONTROL)
        .fill(fill)
        .hover(hover)
        .border(1.0, stroke)
        .press_scale(0.985)
        .child(inner)
}

/// Outside the frame, because it is not part of the design — it is the way out
/// of it. Kept even now that an account is required: a new person has to have
/// somewhere to go from the first screen they ever see.
fn footnote(s: &State, p: Palette) -> El {
    if matches!(s.auth, SignIn::Done(_)) {
        return col().key("foot").h(0.0);
    }

    row()
        .key("foot")
        .center()
        .gap(space::S2)
        .child(
            text("No account?")
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(
            text("Create account")
                .key("create-link")
                .role("link")
                .label("Create account")
                .focusable(true)
                .font(label_style())
                .color(c(p.text_dim))
                .on_press(|st: &mut State| st.open_create_account()),
        )
}

impl State {
    /// Open the browser and start listening for OAuth sign-in.
    pub(crate) fn start_sign_in(&mut self, provider: Provider) {
        self.begin_sign_in(provider);
    }

    /// Open the browser and start listening. Returns immediately: the flow
    /// blocks on a person, and blocking the UI thread on a person is how an
    /// app earns a spinning beachball.
    fn begin_sign_in(&mut self, provider: Provider) {
        if matches!(self.auth, SignIn::Waiting) {
            return;
        }
        self.auth = SignIn::Waiting;
        self.auth_rx = Some(crate::spawn(self.waker.clone(), move || {
            crate::auth::sign_in(provider)
        }));
    }
}
