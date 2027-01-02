//! Team: who is here, who has been asked, and who may change either.
//!
//! # The permission comes from the server
//!
//! `team_permission` is read from `GET /workspaces/:id/invitations`, not
//! worked out from the caller's own role. A second copy of the rule in the
//! client would eventually disagree with `apps/auth/src/team.ts`, and the way
//! it disagrees is always the same: a control that is offered and then
//! refused. A viewer sees the team and no buttons, because that is what the
//! server will actually allow.
//!
//! # Inviting is not optimistic, and files are
//!
//! A file appears before the server answers (D-093) because a create can
//! only fail for reasons the client already knows. An invitation can be
//! refused for four it cannot — already a member, already invited, a role you
//! may not grant, a malformed address — so a row that appeared and then
//! vanished under an error would be worse than the second it takes to ask.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{Emphasis, button, field_shell, input, label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::screens::dashboard;
use crate::settings::{group, heading, note, rule};
use crate::{State, team};

pub(crate) fn view(s: &State, p: Palette) -> El {
    let manage = s.team_permission.as_ref().is_some_and(|t| t.manage);
    let mut page = col()
        .key("team")
        .w_full()
        .gap(space::S7)
        .child(heading("tm-h", "Team", p));

    // **Three states, not two.** Until the server has answered we know
    // nothing, and saying "you cannot invite people" to somebody who can is
    // worse than saying nothing at all.
    page = page.child(match s.team_permission.as_ref() {
        Some(permission) if permission.manage => invite_row(s, p),
        Some(_) => note(
            "tm-readonly",
            "Only an owner or an admin can invite people or change roles.",
            p,
        ),
        None => note("tm-loading", "Reading your team…", p),
    });

    page = page.child(rule("tm-r1", p)).child(group(
        "tm-members",
        "Members",
        p,
        members(s, manage, p),
    ));

    if !s.invitations.is_empty() {
        page = page.child(rule("tm-r2", p)).child(group(
            "tm-pending",
            "Invited",
            p,
            s.invitations
                .iter()
                .map(|i| pending(i, manage, p))
                .collect(),
        ));
    }
    page
}

/// The address field and the role it will carry.
fn invite_row(s: &State, p: Palette) -> El {
    let mut roles = row()
        .key("tm-roles")
        .center_y()
        .gap(space::S1)
        .padding(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well));
    for role in grantable(s) {
        let on = s.invite_role == role.id;
        let chosen = role.id.clone();
        roles = roles.child(
            row()
                .key(&role.id)
                .role("button")
                .label(&role.label)
                .focusable(true)
                .center()
                .h(26.0)
                .px(space::S4)
                .radius(3.0)
                .fill(if on { c(p.raised) } else { ui::clear() })
                .child(text(role.label.clone()).font(label_style()).color(c(if on {
                    p.text
                } else {
                    p.text_faint
                })))
                .on_press(move |st: &mut State| st.invite_role = chosen.clone()),
        );
    }

    col()
        .key("tm-invite")
        .w_full()
        .gap(space::S4)
        .child(
            row()
                .key("tm-invite-row")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    // **Clicking the well focuses the field.** The input is
                    // inset inside it, so a click near the edge lands on the
                    // shell — and a text box that looks focusable and
                    // swallows the keystroke is the exact failure the naming
                    // dialog already shipped once (`State::focus_field`).
                    field_shell(
                        "tm-field",
                        p,
                        input(&s.invite_draft, "Email address", p)
                            // **Without this the field swallows every
                            // keystroke.** `on_edit` is what tells Rune where
                            // the text goes; a `text_input` with no sink
                            // draws a caret, accepts focus and discards what
                            // you type — the exact silent failure the naming
                            // dialog shipped once already.
                            .on_edit(|st: &mut State| &mut st.invite_draft)
                            // Enter sends it, because a person typing an
                            // address does not reach for the mouse next.
                            .on_submit(|st: &mut State, _| send(st)),
                    )
                    .grow(1.0)
                    // Focused by the **shell's** key, not the input's: that is
                    // what `Tx::focus` resolves against, and it is what the
                    // naming dialog passes.
                    .on_press(|st: &mut State| st.focus_field = Some("tm-field")),
                )
                .child(roles)
                .child(
                    button("tm-send", "Invite", Emphasis::Primary, p)
                        .on_press(|st: &mut State| send(st)),
                ),
        )
        .child(note(
            "tm-invite-note",
            "They get an email with a link. It expires in seven days, and you can \
             withdraw it until they use it.",
            p,
        ))
}

fn send(s: &mut State) {
    let email = s.invite_draft.text.trim().to_owned();
    if email.is_empty() {
        return;
    }
    let role = s.invite_role.clone();
    s.invite(email, role);
}

fn members(s: &State, manage: bool, p: Palette) -> Vec<El> {
    s.members
        .iter()
        .map(|m| {
            let you = s.workspace.me.email.as_deref() == Some(m.email.as_str());
            person(
                &format!("tm-m-{}", m.id),
                &m.name,
                &m.email,
                &m.role_label,
                p,
                // **No controls on the owner and none on yourself.** The
                // server refuses both, and a button that is refused is worse
                // than one that is absent (D-088).
                if manage && m.role != "owner" && !you {
                    Some(member_actions(s, m, p))
                } else {
                    None
                },
            )
        })
        .collect()
}

/// The roles this caller may grant, or none while we are still asking.
fn grantable(s: &State) -> &[team::Role] {
    s.team_permission
        .as_ref()
        .map_or(&[], |permission| permission.grantable.as_slice())
}

fn member_actions(s: &State, m: &team::Member, p: Palette) -> El {
    let mut strip = row().key("act").center_y().gap(space::S2);
    for role in grantable(s) {
        if m.role == role.id {
            continue;
        }
        let (user, to) = (m.id.clone(), role.id.clone());
        strip = strip.child(
            button(&role.id, &role.label, Emphasis::Ghost, p)
                .on_press(move |st: &mut State| st.set_member_role(user.clone(), to.clone())),
        );
    }
    let user = m.id.clone();
    strip.child(
        button("remove", "Remove", Emphasis::Ghost, p)
            .on_press(move |st: &mut State| st.remove_member(user.clone())),
    )
}

fn pending(i: &team::Invitation, manage: bool, p: Palette) -> El {
    let id = i.id.clone();
    person(
        &format!("tm-i-{}", i.id),
        &i.email,
        &format!("Invited by {} · {}", i.invited_by, i.role_label),
        // Said plainly rather than as a status chip: "Invited" is the state,
        // and the thing a person wants to know is whether to chase them.
        "Waiting",
        p,
        // **Secondary, not ghost.** A ghost button is a word floating next to
        // the status, which is what made "Waiting   Withdraw" read as two
        // labels rather than a state and an action. A bordered control is
        // visibly a thing you press, and it sits on the same baseline as the
        // role chips on a member row, so the two kinds of row line up.
        manage.then(|| {
            button("withdraw", "Withdraw", Emphasis::Secondary, p)
                .on_press(move |st: &mut State| st.withdraw(id.clone()))
        }),
    )
}

/// One person: avatar, name, address, their role, and what you can do.
fn person(key: &str, name: &str, detail: &str, role: &str, p: Palette, actions: Option<El>) -> El {
    let line = row()
        .key(key)
        .w_full()
        .center_y()
        .gap(space::S5)
        .py(space::S4)
        .child(
            row()
                .key("av")
                .center()
                .size(32.0, 32.0)
                .radius(radius::PILL)
                .fill(c(p.well))
                .child(
                    text(dashboard::initials(name))
                        .font(label_style())
                        .color(c(p.text_dim)),
                ),
        )
        .child(
            col()
                .key("who")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name.to_owned()).font(ui_style()).color(c(p.text)))
                .child(
                    text(detail.to_owned())
                        .font(label_style())
                        .color(c(p.text_faint)),
                ),
        )
        // **A fixed lane for the status.** "Owner", "Can edit" and "Waiting"
        // are different widths, and without a lane every row's trailing
        // control starts somewhere else — which is what made the Invited row
        // look unaligned against the Members row above it.
        .child(
            row().key("status").w(96.0).justify_end().child(
                text(role.to_owned())
                    .font(label_style())
                    .color(c(p.text_dim)),
            ),
        );
    // **Every row reserves the action lane, with or without an action.**
    // Without it the owner's "Owner" sits hard against the right edge while
    // an invited row's "Waiting" stops a button's width short, and the two
    // lists read as two different tables.
    line.child(
        row()
            .key("do")
            .min_w(ACTION_LANE)
            .justify_end()
            .center_y()
            .child(actions.unwrap_or_else(|| rune::el().key("none"))),
    )
}

/// What the trailing control column is worth, in points.
///
/// Wide enough for `Withdraw`, which is the widest single action a row
/// carries. A member row being managed holds more than that and simply grows
/// past it — the lane is a floor so the common rows line up, not a cage.
const ACTION_LANE: f32 = 96.0;

#[cfg(test)]
mod tests {
    /// **This module maps no roles, and that is the test.**
    ///
    /// It used to, and disagreed with the server: the dropdown offered "Can
    /// edit" for `member`, which `apps/auth/src/seats.ts` calls "Can
    /// comment", so picking it granted a different role from the one on
    /// screen. Both the id and the word now arrive together from the one
    /// place that decides them, and this fails if a table creeps back.
    #[test]
    fn no_role_vocabulary_lives_here() {
        // Looks for the *shape* of a mapping — a stored role matched to
        // something — rather than for the words, which this test would
        // otherwise find in itself.
        let source = include_str!("team.rs");
        for stored in ["owner", "admin", "member", "viewer"] {
            let arm = format!("\"{stored}\" =>");
            assert!(
                !source.contains(&arm),
                "`{arm}` maps a role here as well as in the server; one will be wrong",
            );
        }
    }
}
