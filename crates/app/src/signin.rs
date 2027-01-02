//! D-01 as a working screen rather than a picture of one.
//!
//! Matches the approved Paper auth screens (`D-01v2 · Auth · Dark` and
//! `D-01v2L · Auth · Light`) and renders identically across native desktop
//! (macOS, Windows, Linux) and browser `wasm32` (`app.freshdesign.ai`).
//!
//! **The browser is another process, so the result arrives on a thread.** The
//! shell is woken by `Waker` and collects it in `poll`; without that the window
//! would sit on "Waiting for your browser" until the user happened to press a
//! key.

use rune::{El, TextStyle, col, el, row, text};
use ui::c;
use ui::control::body_style;
use ui::tokens::{Palette, radius, space, tracking, weight};

use crate::State;
use crate::auth::{AuthError, Session};
use crate::brand;

/// Where sign-in has got to. One value, so the screen cannot show two states.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) enum SignIn {
    #[default]
    Idle,
    /// The browser is open and we are listening on loopback (native) or
    /// redirecting through OAuth PKCE (web).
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

    fn heading(&self) -> &'static str {
        match self {
            Self::Idle | Self::Failed(_) => "Sign in to Fresh",
            Self::Waiting => "Finish in your browser",
            Self::Done(_) => "Signed in to Fresh",
        }
    }

    fn subtitle(&self) -> &'static str {
        match self {
            Self::Idle | Self::Failed(_) => {
                "Design, vector, photo, shaders, motion, and code in one GPU canvas."
            }
            Self::Waiting => "This window is listening and will carry on by itself.",
            Self::Done(_) => "Your session is active and synced across local and cloud.",
        }
    }
}

/// Centered card width from `D-01v2 · Auth`.
const CARD_WIDTH: f32 = 420.0;
/// Inner padding of the centered auth card.
const CARD_PADDING: f32 = 36.0;
/// Outer viewport padding for the top and bottom chrome bars.
const SHELL_PAD_Y: f32 = 32.0;
const SHELL_PAD_X: f32 = 44.0;
/// Full-width OAuth action button height from `D-01v2 · Auth`.
const ACTION_HEIGHT: f32 = 44.0;
/// The mark's size at splash hand-off. Kept aligned with `splash::tests`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const LOCKUP_MARK: f32 = 40.0;

/// Which sign-in to start. Names the provider so the auth server does not land
/// on a page asking the same question again (`fresh_provider` on authorize).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Provider {
    GitHub,
    Google,
    /// No hint: the auth server offers everything, including email and signup.
    Any,
}

fn brand_wordmark_style() -> TextStyle {
    TextStyle::new(15.0, f32::from(weight::SEMIBOLD))
        .lh(20.0)
        .tracking(-0.02)
}

fn status_pill_style() -> TextStyle {
    TextStyle::new(10.0, f32::from(weight::MEDIUM))
        .lh(14.0)
        .tracking(0.02)
        .mono()
}

fn eyebrow_style() -> TextStyle {
    TextStyle::new(11.0, f32::from(weight::MEDIUM))
        .lh(16.0)
        .tracking(tracking::CAPS + 0.02)
        .mono()
}

fn card_title_style() -> TextStyle {
    TextStyle::new(26.0, f32::from(weight::SEMIBOLD))
        .lh(32.0)
        .tracking(-0.03)
}

fn card_subtitle_style() -> TextStyle {
    TextStyle::new(14.0, f32::from(weight::REGULAR)).lh(21.0)
}

fn action_label_style() -> TextStyle {
    TextStyle::new(14.0, f32::from(weight::MEDIUM))
        .lh(20.0)
        .tracking(-0.01)
}

fn divider_label_style() -> TextStyle {
    TextStyle::new(12.0, f32::from(weight::REGULAR)).lh(16.0)
}

fn prompt_dim_style() -> TextStyle {
    TextStyle::new(13.0, f32::from(weight::REGULAR)).lh(18.0)
}

fn prompt_link_style() -> TextStyle {
    TextStyle::new(13.0, f32::from(weight::MEDIUM)).lh(18.0)
}

fn footer_style() -> TextStyle {
    TextStyle::new(12.0, f32::from(weight::REGULAR)).lh(16.0)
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
        .px(SHELL_PAD_X)
        .py(SHELL_PAD_Y)
        .fill(c(p.canvas))
        .child(top_bar(p))
        .child(el().key("top-spacer").grow(1.0))
        .child(
            row()
                .key("card-stage")
                .w_full()
                .center()
                .child(card(s, p)),
        )
        .child(el().key("bottom-spacer").grow(1.0))
        .child(bottom_bar(p))
}

/// Minimal top chrome: Fresh luminous mark + wordmark on left, status pill on right.
fn top_bar(p: Palette) -> El {
    row()
        .key("auth-top-bar")
        .w_full()
        .items_center()
        .child(
            row()
                .key("brand-lockup")
                .items_center()
                .gap(10.0)
                .child(rune::icon(&brand::FRESH, 24.0))
                .child(
                    text("Fresh")
                        .font(brand_wordmark_style())
                        .color(c(p.text)),
                ),
        )
        .child(el().key("top-bar-spacer").grow(1.0))
        .child(
            row()
                .key("platform-pill")
                .items_center()
                .gap(6.0)
                .px(11.0)
                .py(5.0)
                .radius(radius::PILL)
                .fill(c(p.bg))
                .border(1.0, c(p.line))
                .child(
                    el().key("status-dot")
                        .w(6.0)
                        .h(6.0)
                        .radius(radius::PILL)
                        .fill(c(p.accept)),
                )
                .child(
                    text("Local + Cloud")
                        .font(status_pill_style())
                        .color(c(p.text_dim)),
                ),
        )
}

/// Centered elevated Sign-in Card matching `D-01v2 · Auth`.
fn card(s: &State, p: Palette) -> El {
    let mut c_el = col()
        .key("surface")
        .w(CARD_WIDTH)
        .padding(CARD_PADDING)
        .gap(space::S8)
        .radius(radius::MODAL)
        .fill(c(p.bg))
        .border(1.0, c(p.line_strong))
        .shadow(20.0, 56.0, c(p.shadow))
        .child(card_heading(s, p))
        .child(body(s, p));

    if !matches!(s.auth, SignIn::Done(_)) {
        c_el = c_el.child(create_account_prompt(p));
    }
    c_el
}

fn card_heading(s: &State, p: Palette) -> El {
    col()
        .key("card-heading")
        .w_full()
        .gap(space::S4)
        .child(
            text("CREATIVE STUDIO · MCP-FIRST")
                .font(eyebrow_style())
                .color(c(p.text_faint)),
        )
        .child(
            text(s.auth.heading())
                .font(card_title_style())
                .color(c(p.text)),
        )
        .child(
            text(s.auth.subtitle())
                .font(card_subtitle_style())
                .color(c(p.text_dim))
                .wrap(),
        )
}

/// Whatever the current auth state gives the user to act on.
fn body(s: &State, p: Palette) -> El {
    match &s.auth {
        SignIn::Idle => choices(p),
        SignIn::Waiting => col()
            .key("body")
            .w_full()
            .gap(space::S4)
            .child(
                row()
                    .key("waiting-pill")
                    .w_full()
                    .center()
                    .h(ACTION_HEIGHT)
                    .radius(radius::CARD)
                    .fill(c(p.panel))
                    .border(1.0, c(p.line))
                    .gap(space::S4)
                    .child(
                        el().key("waiting-dot")
                            .w(7.0)
                            .h(7.0)
                            .radius(radius::PILL)
                            .fill(c(p.accept)),
                    )
                    .child(
                        text("Waiting for sign-in...")
                            .font(action_label_style())
                            .color(c(p.text_dim)),
                    ),
            )
            .child(
                action("cancel-wait", "Try a different provider", None, ActionTone::Subtle, p)
                    .on_press(|st: &mut State| {
                        st.auth = SignIn::Idle;
                        st.auth_rx = None;
                    }),
            ),
        SignIn::Done(_) => col()
            .key("body")
            .w_full()
            .gap(space::S5)
            .child(
                action("signout", "Sign out", None, ActionTone::Secondary, p)
                    .on_press(|st: &mut State| st.sign_out()),
            ),
        SignIn::Failed(why) => col()
            .key("body")
            .w_full()
            .gap(space::S5)
            .child(
                row()
                    .key("auth-error")
                    .w_full()
                    .px(space::S5)
                    .py(10.0)
                    .radius(radius::CARD)
                    .fill(c(p.panel))
                    .border(1.0, c(p.reject))
                    .child(
                        text(why.clone())
                            .font(body_style())
                            .color(c(p.reject))
                            .wrap(),
                    ),
            )
            .child(choices(p)),
    }
}

/// The three sign-in providers in the approved order: GitHub primary, Google
/// secondary, hairline `or` divider, and Email.
fn choices(p: Palette) -> El {
    col()
        .key("choices")
        .w_full()
        .gap(10.0)
        .child(
            action(
                "github",
                "Continue with GitHub",
                Some(&brand::GITHUB),
                ActionTone::Primary,
                p,
            )
            .on_press(|st: &mut State| st.begin_sign_in(Provider::GitHub)),
        )
        .child(
            action(
                "google",
                "Continue with Google",
                Some(&brand::GOOGLE),
                ActionTone::Secondary,
                p,
            )
            .on_press(|st: &mut State| st.begin_sign_in(Provider::Google)),
        )
        .child(or_divider(p))
        .child(
            action(
                "email",
                "Continue with email",
                Some(&brand::MAIL),
                ActionTone::Subtle,
                p,
            )
            .on_press(|st: &mut State| st.begin_sign_in(Provider::Any)),
        )
}

fn or_divider(p: Palette) -> El {
    row()
        .key("or-divider")
        .w_full()
        .items_center()
        .gap(space::S5)
        .py(space::S2)
        .child(el().key("div-l").grow(1.0).h(1.0).fill(c(p.line)))
        .child(
            text("or")
                .font(divider_label_style())
                .color(c(p.text_faint)),
        )
        .child(el().key("div-r").grow(1.0).h(1.0).fill(c(p.line)))
}

#[derive(Clone, Copy)]
enum ActionTone {
    Primary,
    Secondary,
    Subtle,
}

/// A full-width auth button sized to 44px with clear visual hierarchy across
/// both Dark and Light palettes.
fn action(
    key: &str,
    label: &str,
    mark: Option<&'static rune::Icon>,
    tone: ActionTone,
    p: Palette,
) -> El {
    let (fill, hover, stroke, fg, icon_fg) = match tone {
        ActionTone::Primary => (
            c(p.text),
            c(p.text_dim),
            c(p.text),
            c(p.on_accent),
            c(p.on_accent),
        ),
        ActionTone::Secondary => (
            c(p.panel),
            c(p.well),
            c(p.line_strong),
            c(p.text),
            c(p.text),
        ),
        ActionTone::Subtle => (
            c(p.bg),
            c(p.panel),
            c(p.line_strong),
            c(p.text),
            c(p.text_dim),
        ),
    };

    let mut inner = row().key("inner").center().gap(10.0);
    if let Some(icon) = mark {
        inner = inner.child(rune::icon(icon, 16.0).color(icon_fg));
    }
    inner = inner.child(text(label).font(action_label_style()).color(fg));

    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .w_full()
        .h(ACTION_HEIGHT)
        .px(space::S6)
        .radius(radius::CARD)
        .fill(fill)
        .hover(hover)
        .border(1.0, stroke)
        .press_scale(0.985)
        .child(inner)
}

fn create_account_prompt(p: Palette) -> El {
    row()
        .key("foot")
        .w_full()
        .center()
        .gap(space::S3)
        .child(
            text("New to Fresh?")
                .font(prompt_dim_style())
                .color(c(p.text_faint)),
        )
        .child(
            text("Create account")
                .key("create-link")
                .role("link")
                .label("Create account")
                .focusable(true)
                .font(prompt_link_style())
                .color(c(p.text))
                .on_press(|st: &mut State| st.open_create_account()),
        )
}

/// Minimal bottom chrome: free tier note on left, universal Docs / Privacy links on right.
fn bottom_bar(p: Palette) -> El {
    row()
        .key("auth-bottom-bar")
        .w_full()
        .items_center()
        .child(
            row()
                .key("free-tier-note")
                .items_center()
                .gap(space::S4)
                .child(rune::icon(&ui::icon::LAYERS, 14.0).color(c(p.text_faint)))
                .child(
                    text("Free for personal use · Unlimited MCP")
                        .font(footer_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(el().key("bottom-bar-spacer").grow(1.0))
        .child(
            row()
                .key("footer-links")
                .items_center()
                .gap(space::S6)
                .child(
                    text("Docs")
                        .key("footer-docs")
                        .role("link")
                        .label("Docs")
                        .focusable(true)
                        .font(footer_style())
                        .color(c(p.text_faint))
                        .on_press(|_: &mut State| {
                            crate::host::open_external_url("https://freshdesign.ai/docs");
                        }),
                )
                .child(
                    text("Privacy")
                        .key("footer-privacy")
                        .role("link")
                        .label("Privacy")
                        .focusable(true)
                        .font(footer_style())
                        .color(c(p.text_faint))
                        .on_press(|_: &mut State| {
                            crate::host::open_external_url("https://freshdesign.ai/privacy");
                        }),
                ),
        )
}

impl State {
    /// Open the browser and start listening for OAuth sign-in.
    pub(crate) fn start_sign_in(&mut self, provider: Provider) {
        self.begin_sign_in(provider);
    }

    /// Start OAuth sign-in asynchronously so the UI stays responsive.
    fn begin_sign_in(&mut self, provider: Provider) {
        if matches!(self.auth, SignIn::Waiting) {
            return;
        }
        self.auth = SignIn::Waiting;
        self.auth_rx = crate::auth::begin_sign_in_async(self.waker.clone(), provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signin_view_builds_cleanly_in_both_themes_and_all_states() {
        let mut s = State::default();
        for dark in [true, false] {
            let p = Palette::new(dark);
            s.auth = SignIn::Idle;
            let _ = view(&s, p);

            s.auth = SignIn::Waiting;
            let _ = view(&s, p);

            s.auth = SignIn::Failed("Provider returned an error".to_owned());
            let _ = view(&s, p);
        }
    }

    #[test]
    fn describe_maps_every_auth_error_to_failed_state() {
        assert!(matches!(
            SignIn::describe(&AuthError::Abandoned),
            SignIn::Failed(_)
        ));
        assert!(matches!(
            SignIn::describe(&AuthError::StateMismatch),
            SignIn::Failed(_)
        ));
        assert!(matches!(
            SignIn::describe(&AuthError::Server("boom".to_owned())),
            SignIn::Failed(msg) if msg.contains("boom")
        ));
        assert!(matches!(
            SignIn::describe(&AuthError::Local("offline".to_owned())),
            SignIn::Failed(msg) if msg.contains("offline")
        ));
    }
}
