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

use rune::{El, col, row, text};
use ui::c;
use ui::control::{Emphasis, body_style, button, label_style, title_style};
use ui::tokens::{Palette, space};

use crate::State;
use crate::auth::{AuthError, Session};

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
}

const COLUMN: f32 = 320.0;

/// D-01, wired.
pub(crate) fn view(s: &State, p: Palette) -> El {
    col()
        .key("d01-live")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(
            row()
                .key("mark")
                .w_full()
                .padding(space::S8)
                .child(rune::icon(&ui::icon::FRAME, 28.0).color(c(p.text))),
        )
        .child(
            col()
                .key("col")
                .w_full()
                .grow(1.0)
                .center()
                .gap(space::S7)
                .child(
                    col()
                        .key("head")
                        .w(COLUMN)
                        .center()
                        .gap(space::S5)
                        .child(text(headline(&s.auth)).font(title_style()).color(c(p.text)))
                        .child(
                            text(subline(&s.auth))
                                .font(body_style())
                                .color(c(p.text_faint)),
                        ),
                )
                .child(cta(s, p))
                .child(alternatives(s, p)),
        )
}

fn headline(auth: &SignIn) -> &'static str {
    match auth {
        SignIn::Done(_) => "You're in.",
        _ => "Design is code.",
    }
}

fn subline(auth: &SignIn) -> String {
    match auth {
        SignIn::Idle => "Log in or create an account".to_owned(),
        SignIn::Waiting => "Finish in your browser — we're listening.".to_owned(),
        SignIn::Done(_) => "Signed in on this Mac.".to_owned(),
        SignIn::Failed(why) => why.clone(),
    }
}

fn cta(s: &State, p: Palette) -> El {
    let (key, label) = match s.auth {
        SignIn::Waiting => ("waiting", "Waiting for your browser…"),
        SignIn::Done(_) => ("signout", "Sign out"),
        SignIn::Failed(_) => ("retry", "Try again"),
        SignIn::Idle => ("login", "Log in with browser"),
    };

    let mut b = button(key, label, Emphasis::Primary, p).w_full().h(40.0);

    // While the browser is open there is nothing useful to press: a second
    // press would open a second tab and strand the first listener.
    if !matches!(s.auth, SignIn::Waiting) {
        b = b.on_press(|st: &mut State| match st.auth {
            SignIn::Done(_) => st.sign_out(),
            _ => st.begin_sign_in(),
        });
    }

    col().key("cta").w(COLUMN).child(b)
}

fn alternatives(s: &State, p: Palette) -> El {
    // Once signed in, neither alternative is an alternative to anything.
    if matches!(s.auth, SignIn::Done(_)) {
        return col().key("alt").h(0.0);
    }

    col()
        .key("alt")
        .center()
        .gap(space::S7)
        .child(
            row()
                .key("create")
                .center()
                .gap(space::S2)
                .child(
                    text("No account?")
                        .font(body_style())
                        .color(c(p.text_faint)),
                )
                .child(
                    text("Create one")
                        .key("create-link")
                        .role("link")
                        .label("Create one")
                        .focusable(true)
                        .font(body_style())
                        .color(c(p.accent))
                        // The same browser flow: /agent/sign-in is where an
                        // account is created too, so there is no second screen
                        // to send anyone to.
                        .on_press(|st: &mut State| st.begin_sign_in()),
                ),
        )
        .child(
            col()
                .key("offline")
                .center()
                .gap(space::S3)
                .child(
                    text("Or continue offline — your files stay on this Mac.")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(
                    button("offline", "Work offline", Emphasis::Ghost, p)
                        .on_press(|st: &mut State| st.work_offline()),
                ),
        )
}
