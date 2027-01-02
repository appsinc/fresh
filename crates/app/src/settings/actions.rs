//! What the Team and Plan sections do, as actions on `State`.
//!
//! Split from [`crate::manage`] at the 800-line cap. They sit beside the
//! sections that call them rather than with the file actions, because they
//! are a different subject: `manage.rs` is about files and projects, and
//! these are about people and money.
//!
//! # None of these is optimistic, and files are (D-093)
//!
//! A file appears before the server answers, because a create can only fail
//! for reasons the client already knows. An invitation can be refused for
//! four it cannot — already a member, already invited, a role you may not
//! grant, a malformed address — and a seat change is money. A row that
//! appeared and then vanished under an error would be worse than the second
//! it takes to ask.

use crate::manage::Task;
use crate::{State, team};

impl State {
    /// Pending invitations, and whether this caller may manage the team.
    pub(crate) fn load_invitations(&mut self) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| {
            team::invitations(&token, &id).map(|(list, can)| Task::Invitations(list, can, true))
        });
    }

    pub(crate) fn load_billing(&mut self) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| team::billing(&token, &id).map(|b| Task::Billing(Box::new(b))));
    }

    /// Invite somebody, then re-read the list so the row appears.
    ///
    /// **Not optimistic**, unlike a file (D-093). An invitation can be
    /// refused for four different reasons the client cannot check — already a
    /// member, already invited, a role you may not grant — and a row that
    /// appears and then vanishes with an error is worse than a short wait.
    pub(crate) fn invite(&mut self, email: String, role: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.invite_draft.clear();
        self.auth_task(move |token| {
            // **The list is refetched whether or not the mail went.** The row
            // is committed by then, and reporting a failure without showing
            // the row is how the invitation came to appear only after
            // navigating away and back.
            let (_, emailed) = team::invite(&token, &id, &email, &role)?;
            team::invitations(&token, &id).map(|(list, can)| Task::Invitations(list, can, emailed))
        });
    }

    pub(crate) fn withdraw(&mut self, invitation: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| {
            team::withdraw(&token, &id, &invitation)?;
            team::invitations(&token, &id).map(|(list, can)| Task::Invitations(list, can, true))
        });
    }

    pub(crate) fn set_member_role(&mut self, user: String, role: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| {
            team::set_role(&token, &id, &user, &role)?;
            team::members(&token, &id).map(Task::Members)
        });
    }

    pub(crate) fn remove_member(&mut self, user: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| {
            team::remove_member(&token, &id, &user)?;
            team::members(&token, &id).map(Task::Members)
        });
    }

    /// Ask for a Stripe page — `checkout` to start paying, `portal` to manage.
    pub(crate) fn billing_link(&mut self, what: &'static str) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| team::billing_link(&token, &id, what).map(Task::BillingLink));
    }
}
