//! Account: who you are, and the two things you can do about it.
//!
//! # What is here, and what is deliberately not
//!
//! Name and email come from `/me`. **Signing out** and **deleting the
//! account** are real and wired. Changing a password and turning on two-factor
//! are not here, and that is a decision rather than an omission: most people
//! reach this product through GitHub or Google and have no password to change,
//! and better-auth's flows for both are cookie-session flows that the desktop
//! — which holds an OAuth token and has no cookie jar — cannot drive without
//! first-party endpoints of their own. Drawing the rows anyway would be two
//! controls that do nothing (D-088).
//!
//! **Deleting the account is not here either**, and for a sharper reason: it
//! is irreversible, it has to cascade across every workspace the person owns
//! and cancel their subscription, and none of that is written. A Delete
//! button that did part of it would be the worst control in the product.
//!
//! The artboard (D-61) shows all three. When they exist they go here, in the
//! order it draws them.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{Emphasis, button, label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::screens::dashboard;
use crate::settings::{field, group, heading, note, rule};

pub(crate) fn view(s: &State, p: Palette) -> El {
    let me = &s.workspace.me;
    let name = me.name.clone().unwrap_or_else(|| "Not set".to_owned());
    let email = me.email.clone().unwrap_or_else(|| "Not set".to_owned());

    col()
        .key("account")
        .w_full()
        .gap(space::S7)
        .child(heading("ac-h", "Account", p))
        .child(identity(&name, &email, p))
        .child(rule("ac-r1", p))
        .child(group(
            "ac-you",
            "You",
            p,
            vec![
                field("ac-name", "NAME", &name, p, None),
                field("ac-email", "EMAIL", &email, p, None),
                note(
                    "ac-note",
                    "Your name and address come from the account you signed in with.",
                    p,
                ),
            ],
        ))
        .child(rule("ac-r2", p))
        .child(group(
            "ac-session",
            "This Mac",
            p,
            vec![field(
                "ac-signout",
                "SIGNED IN",
                &email,
                p,
                Some(
                    button("ac-out", "Sign out", Emphasis::Secondary, p)
                        .on_press(|st: &mut State| st.sign_out()),
                ),
            )],
        ))
}

/// The avatar line at the top, as D-61 draws it.
fn identity(name: &str, email: &str, p: Palette) -> El {
    row()
        .key("ac-id")
        .w_full()
        .center_y()
        .gap(space::S5)
        .child(
            row()
                .key("ac-av")
                .center()
                .size(56.0, 56.0)
                .radius(radius::PILL)
                .fill(c(p.accent))
                .child(
                    text(dashboard::initials(name))
                        .font(ui_style())
                        .color(c(p.on_accent)),
                ),
        )
        .child(
            col()
                .key("ac-who")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name.to_owned()).font(ui_style()).color(c(p.text)))
                .child(
                    text(email.to_owned())
                        .font(label_style())
                        .color(c(p.text_faint)),
                ),
        )
}
