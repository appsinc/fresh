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

/// The roles a person can be given, in the order the menu offers them.
///
/// `owner` is absent: transferring a workspace is a deliberate act with its
/// own confirmation, not an entry in a dropdown next to "Can view".
const ROLES: [(&str, &str); 3] = [
    ("admin", "Can manage"),
    ("member", "Can edit"),
    ("viewer", "Can view"),
];

pub(crate) fn view(s: &State, p: Palette) -> El {
    let manage = s.team_permission.manage;
    let mut page = col()
        .key("team")
        .w_full()
        .gap(space::S7)
        .child(heading("tm-h", "Team", p));

    page = page.child(if manage {
        invite_row(s, p)
    } else {
        note(
            "tm-readonly",
            "Only an owner or an admin can invite people or change roles.",
            p,
        )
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
    let grantable: Vec<&(&str, &str)> = ROLES
        .iter()
        .filter(|(id, _)| s.team_permission.grantable.iter().any(|g| g == id))
        .collect();

    let mut roles = row()
        .key("tm-roles")
        .center_y()
        .gap(space::S1)
        .padding(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well));
    for (id, label) in grantable {
        let on = s.invite_role == *id;
        let chosen = (*id).to_owned();
        roles = roles.child(
            row()
                .key(*id)
                .role("button")
                .label(*label)
                .focusable(true)
                .center()
                .h(26.0)
                .px(space::S4)
                .radius(3.0)
                .fill(if on { c(p.raised) } else { ui::clear() })
                .child(
                    text((*label).to_owned())
                        .font(label_style())
                        .color(c(if on { p.text } else { p.text_faint })),
                )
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
                    field_shell(
                        "tm-field",
                        p,
                        input(&s.invite_draft, "Email address", p)
                            // Enter sends it, because a person typing an
                            // address does not reach for the mouse next.
                            .on_submit(|st: &mut State, _| send(st)),
                    )
                    .grow(1.0),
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
                role_label(&m.role),
                p,
                // **No controls on the owner and none on yourself.** The
                // server refuses both, and a button that is refused is worse
                // than one that is absent (D-088).
                if manage && m.role != "owner" && !you {
                    Some(member_actions(m, p))
                } else {
                    None
                },
            )
        })
        .collect()
}

fn member_actions(m: &team::Member, p: Palette) -> El {
    let mut strip = row().key("act").center_y().gap(space::S2);
    for (id, label) in ROLES {
        if m.role == id {
            continue;
        }
        let (user, role) = (m.id.clone(), id.to_owned());
        strip = strip.child(
            button(id, label, Emphasis::Ghost, p)
                .on_press(move |st: &mut State| st.set_member_role(user.clone(), role.clone())),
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
        manage.then(|| {
            button("withdraw", "Withdraw", Emphasis::Ghost, p)
                .on_press(move |st: &mut State| st.withdraw(id.clone()))
        }),
    )
}

/// One person: avatar, name, address, their role, and what you can do.
fn person(key: &str, name: &str, detail: &str, role: &str, p: Palette, actions: Option<El>) -> El {
    let mut line = row()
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
        .child(
            text(role.to_owned())
                .font(label_style())
                .color(c(p.text_dim)),
        );
    if let Some(actions) = actions {
        line = line.child(actions);
    }
    line
}

/// The server's word for a role, in the product's vocabulary.
fn role_label(role: &str) -> &'static str {
    match role {
        "owner" => "Owner",
        "admin" => "Can manage",
        "viewer" => "Can view",
        _ => "Can edit",
    }
}

#[cfg(test)]
mod tests {
    use super::{ROLES, role_label};

    /// **Ownership is never in the dropdown.** Promoting somebody to owner is
    /// a transfer; the server refuses it through this surface, and offering
    /// it here would be a control that cannot work.
    #[test]
    fn owner_is_not_a_role_you_can_pick() {
        assert!(!ROLES.iter().any(|(id, _)| *id == "owner"));
    }

    /// Every role the server can send back renders as words a person reads,
    /// never as the database's spelling.
    #[test]
    fn every_stored_role_has_a_label() {
        for stored in ["owner", "admin", "member", "viewer"] {
            let label = role_label(stored);
            assert!(!label.is_empty());
            assert_ne!(label, stored, "`{stored}` reached the screen untranslated");
        }
    }
}
