//! The team and the bill, over the token the desktop already holds.
//!
//! Split from [`crate::auth`] at the 800-line cap. Everything here talks to
//! the first-party endpoints `apps/auth` serves for a client with no cookie
//! jar (D-089) — `apps/auth/src/team.ts` says why those exist rather than
//! better-auth's own organization routes.
//!
//! **Paying opens a browser.** Both billing calls answer with a
//! Stripe-hosted URL rather than anything to render: the card never reaches
//! this process, which keeps a native app out of PCI scope and gives people
//! Stripe's invoices and cancellation for free.

use crate::auth::{AuthError, base_url, get, server};

/// An invitation that has been sent and not yet accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invitation {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) role: String,
    pub(crate) role_label: String,
    /// Unix seconds.
    pub(crate) expires_at: u64,
    pub(crate) invited_by: String,
}

/// Who may change the team, and which roles they may hand out.
///
/// **From the server, not inferred from the caller's own role here.** The
/// rule lives in `apps/auth/src/team.ts` and a second copy in the client
/// would be a second answer — one that shows a control the server refuses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct TeamPermission {
    pub(crate) manage: bool,
    /// The roles this caller may grant, **with the product's word for each**.
    ///
    /// The label comes with the id because the client must not own a second
    /// copy of the mapping. It did, and disagreed: the app offered "Can edit"
    /// for `member`, which the server calls "Can comment", so picking it
    /// granted a role other than the one on screen (D-048).
    pub(crate) grantable: Vec<Role>,
}

/// A role id and the word for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Role {
    pub(crate) id: String,
    pub(crate) label: String,
}

/// `GET /workspaces/:id/invitations`.
pub(crate) fn invitations(
    token: &str,
    workspace: &str,
) -> Result<(Vec<Invitation>, TeamPermission), AuthError> {
    let json = get(
        &format!("{}/workspaces/{workspace}/invitations", base_url()),
        token,
    )?;
    let list = json
        .get("invitations")
        .and_then(serde_json::Value::as_array)
        .map(|rows| rows.iter().filter_map(invitation).collect())
        .unwrap_or_default();
    let permission = json
        .get("permission")
        .map(|p| TeamPermission {
            manage: p
                .get("manage")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            grantable: p
                .get("grantable")
                .and_then(serde_json::Value::as_array)
                .map(|r| {
                    r.iter()
                        .filter_map(|v| {
                            Some(Role {
                                id: v.get("id")?.as_str()?.to_owned(),
                                label: v.get("label")?.as_str()?.to_owned(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .unwrap_or_default();
    Ok((list, permission))
}

fn invitation(value: &serde_json::Value) -> Option<Invitation> {
    let field = |k: &str| {
        value
            .get(k)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    Some(Invitation {
        id: field("id")?,
        email: field("email")?,
        role: field("role").unwrap_or_else(|| "member".to_owned()),
        role_label: field("roleLabel").unwrap_or_else(|| "Can edit".to_owned()),
        expires_at: value
            .get("expiresAt")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        invited_by: field("invitedBy").unwrap_or_default(),
    })
}

/// `POST /workspaces/:id/invitations`.
///
/// The server's refusal travels back as its own sentence — "they are already
/// in this workspace" is something a person can act on and "invite failed"
/// is not.
pub(crate) fn invite(
    token: &str,
    workspace: &str,
    email: &str,
    role: &str,
) -> Result<(Invitation, bool), AuthError> {
    let json = post(
        &format!("{}/workspaces/{workspace}/invitations", base_url()),
        token,
        &serde_json::json!({ "email": email, "role": role }),
    )?;
    // **`emailed` comes back separately from success.** The invitation is
    // committed either way; whether the person was told is a different fact,
    // and the only one who can tell them another way is whoever invited them.
    let emailed = json
        .get("emailed")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    json.get("invitation")
        .and_then(invitation)
        .map(|i| (i, emailed))
        .ok_or_else(|| AuthError::Server("the server did not describe the invitation".to_owned()))
}

/// `DELETE /workspaces/:id/invitations/:id`.
pub(crate) fn withdraw(token: &str, workspace: &str, invitation: &str) -> Result<(), AuthError> {
    delete(
        &format!(
            "{}/workspaces/{workspace}/invitations/{invitation}",
            base_url()
        ),
        token,
    )
}

/// `PATCH /workspaces/:id/members/:userId`.
pub(crate) fn set_role(
    token: &str,
    workspace: &str,
    user: &str,
    role: &str,
) -> Result<(), AuthError> {
    let mut reply = ureq::patch(&format!(
        "{}/workspaces/{workspace}/members/{user}",
        base_url()
    ))
    .header("authorization", &format!("Bearer {token}"))
    .send_json(serde_json::json!({ "role": role }))
    .map_err(server)?;
    let _ = reply.body_mut().read_to_string();
    Ok(())
}

/// `DELETE /workspaces/:id/members/:userId`.
pub(crate) fn remove_member(token: &str, workspace: &str, user: &str) -> Result<(), AuthError> {
    delete(
        &format!("{}/workspaces/{workspace}/members/{user}", base_url()),
        token,
    )
}

// ---- paying ----------------------------------------------------------------

/// What the Plan section shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Billing {
    /// `free`, `active`, `past_due`, `canceled` — the server's vocabulary.
    pub(crate) status: String,
    pub(crate) plan: String,
    pub(crate) seats: u32,
    /// Whether this caller may start or manage a subscription.
    pub(crate) can_manage: bool,
    /// Per seat per month, in minor units, with its currency.
    pub(crate) unit_amount: Option<u64>,
    pub(crate) currency: Option<String>,
    /// Why the workspace is read-only, when it is.
    pub(crate) read_only: Option<String>,
}

/// `GET /workspaces/:id/billing`.
pub(crate) fn billing(token: &str, workspace: &str) -> Result<Billing, AuthError> {
    let json = get(
        &format!("{}/workspaces/{workspace}/billing", base_url()),
        token,
    )?;
    let plan = json.get("plan");
    let str_at = |v: Option<&serde_json::Value>, k: &str| {
        v.and_then(|v| v.get(k))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    Ok(Billing {
        status: str_at(plan, "status").unwrap_or_else(|| "free".to_owned()),
        plan: str_at(plan, "plan").unwrap_or_else(|| "free".to_owned()),
        seats: json
            .get("seats")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .try_into()
            .unwrap_or(0),
        can_manage: json
            .get("canManage")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        unit_amount: json.get("unitAmount").and_then(serde_json::Value::as_u64),
        currency: json
            .get("currency")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        read_only: str_at(plan, "readOnlyReason"),
    })
}

/// Start paying, or manage an existing subscription.
///
/// Both answer with a **Stripe-hosted URL** that the app opens in the
/// person's browser. We never see a card number, and the portal carries
/// invoices and cancellation we would otherwise have to build.
pub(crate) fn billing_link(token: &str, workspace: &str, what: &str) -> Result<String, AuthError> {
    let json = post(
        &format!("{}/workspaces/{workspace}/billing/{what}", base_url()),
        token,
        &serde_json::json!({}),
    )?;
    json.get("url")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AuthError::Server("the server did not return a link".to_owned()))
}

fn post(url: &str, token: &str, body: &serde_json::Value) -> Result<serde_json::Value, AuthError> {
    let mut reply = ureq::post(url)
        .header("authorization", &format!("Bearer {token}"))
        .send_json(body)
        .map_err(server)?;
    reply.body_mut().read_json().map_err(server)
}

fn delete(url: &str, token: &str) -> Result<(), AuthError> {
    let mut reply = ureq::delete(url)
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(server)?;
    let _ = reply.body_mut().read_to_string();
    Ok(())
}

/// Somebody in the workspace, for the Team section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Member {
    /// The product's word for `role`, from the server.
    pub(crate) role_label: String,
    /// The user id — what every operation on this person is keyed by, so the
    /// client never has to hold a second identifier for the same human.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) role: String,
}

/// `GET /workspaces/:id/members` — who else is here.
///
/// `apps/auth` answers because `member` and `user` are its tables (D-027).
pub(crate) fn members(token: &str, workspace: &str) -> Result<Vec<Member>, AuthError> {
    let json = get(
        &format!("{}/workspaces/{workspace}/members", base_url()),
        token,
    )?;
    Ok(json
        .get("members")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| {
                    let field = |k: &str| {
                        m.get(k)
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    };
                    Some(Member {
                        id: field("id")?,
                        // A person with no display name is shown by address,
                        // which is what they signed up with.
                        name: field("name")
                            .filter(|n| !n.trim().is_empty())
                            .or_else(|| field("email"))?,
                        email: field("email").unwrap_or_default(),
                        role: field("role").unwrap_or_else(|| "member".to_owned()),
                        role_label: field("roleLabel").unwrap_or_else(|| "Can comment".to_owned()),
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}
