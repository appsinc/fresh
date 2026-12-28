//! The two destinations the rail reaches that are not a list of files.
//!
//! Split from [`crate::home`] at the 800-line cap. Both keep the dashboard's
//! rail and tab bar because both are reached *from* the rail, and leaving one
//! means coming back to the files — they are places inside the dashboard, not
//! screens beside it.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{Emphasis, body_style, button, label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::screens::dashboard;
use crate::{Place, State};

/// **D-61** — the account, drawn from `/me` rather than from a fixture.
pub(crate) fn settings(s: &State, p: Palette) -> El {
    let field = |key: &'static str, label: &'static str, value: String| {
        col()
            .key(key)
            .w_full()
            .gap(space::S2)
            .child(
                text(label.to_owned())
                    .font(label_style())
                    .color(c(p.text_faint)),
            )
            .child(text(value).font(ui_style()).color(c(p.text)))
    };

    col()
        .key("settings")
        .w(420.0)
        .gap(space::S6)
        .child(field(
            "s-name",
            "NAME",
            s.workspace
                .me
                .name
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-email",
            "EMAIL",
            s.workspace
                .me
                .email
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-workspace",
            "WORKSPACE",
            s.workspace
                .me
                .workspace
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-plan",
            "PLAN",
            s.workspace
                .me
                .plan
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(
            row().key("s-actions").gap(space::S4).child(
                button("s-signout", "Sign out", Emphasis::Secondary, p)
                    .on_press(|st: &mut State| st.sign_out()),
            ),
        )
}

/// **D-14** — members and seats, reached from the rail's invite card.
///
/// It lists who is really in the workspace. Inviting somebody is `apps/auth`'s
/// and is not built yet, so the field says so rather than offering a box that
/// swallows an address — D-088's rule about controls that do nothing.
pub(crate) fn invite(s: &State, p: Palette) -> El {
    let mut panel = col()
        .key("invite-sheet")
        .w(420.0)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text(format!(
                "Members of {}",
                s.workspace.me.workspace.clone().unwrap_or_default()
            ))
            .font(title_style())
            .color(c(p.text)),
        );

    for (i, member) in s.members.iter().enumerate() {
        panel = panel.child(
            row()
                .key(format!("m{i}"))
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S4)
                .child(
                    row()
                        .key("av")
                        .center()
                        .size(26.0, 26.0)
                        .radius(radius::PILL)
                        // The same hue this person wears in `Shared with` and
                        // on a live cursor — one identity across the product.
                        .fill(c(ui::presence::hue(ui::presence::seat(&member.name))))
                        .child(
                            text(dashboard::initials(&member.name))
                                .font(label_style())
                                .color(c(ui::presence::INK)),
                        ),
                )
                .child(
                    text(member.name.clone())
                        .font(body_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(crate::rail::role_word(&member.role))
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        );
    }

    panel
        .child(
            text(format!(
                "{} of 5 seats \u{00b7} {}",
                s.members.len().max(1),
                s.workspace
                    .me
                    .plan
                    .clone()
                    .unwrap_or_else(|| "Free".to_owned()),
            ))
            .font(label_style())
            .color(c(p.text_faint)),
        )
        .child(
            button("inv-back", "Back to files", Emphasis::Secondary, p)
                .on_press(|st: &mut State| st.place = Place::Dashboard),
        )
}
