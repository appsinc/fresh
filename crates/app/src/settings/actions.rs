//! What the Team and Plan sections do, as actions on `State`.
//!
//! Split from [`crate::manage`] at the 800-line cap. Runs through
//! `State::auth_task` on both native desktop and browser wasm32.

use crate::manage::Task;
use crate::{State, team};

impl State {
    /// Pending invitations, and whether this caller may manage the team.
    pub(crate) fn load_invitations(&mut self) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::invitations(&token, &id)
                .await
                .map(|(list, can)| Task::Invitations(list, can, true))
        });
    }

    pub(crate) fn load_billing(&mut self) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::billing(&token, &id)
                .await
                .map(|b| Task::Billing(Box::new(b)))
        });
    }

    /// Invite somebody, then re-read the list so the row appears.
    pub(crate) fn invite(&mut self, email: String, role: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.invite_draft.clear();
        self.auth_task(move |token| async move {
            let (_, emailed) = team::invite(&token, &id, &email, &role).await?;
            team::invitations(&token, &id)
                .await
                .map(|(list, can)| Task::Invitations(list, can, emailed))
        });
    }

    pub(crate) fn withdraw(&mut self, invitation: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::withdraw(&token, &id, &invitation).await?;
            team::invitations(&token, &id)
                .await
                .map(|(list, can)| Task::Invitations(list, can, true))
        });
    }

    pub(crate) fn set_member_role(&mut self, user: String, role: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::set_role(&token, &id, &user, &role).await?;
            team::members(&token, &id).await.map(Task::Members)
        });
    }

    pub(crate) fn remove_member(&mut self, user: String) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::remove_member(&token, &id, &user).await?;
            team::members(&token, &id).await.map(Task::Members)
        });
    }

    /// Ask for a Stripe page: `checkout` to start paying, `portal` to manage.
    pub(crate) fn billing_link(&mut self, what: &'static str) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| async move {
            team::billing_link(&token, &id, what)
                .await
                .map(Task::BillingLink)
        });
    }
}
