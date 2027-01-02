//! The team and the bill, over the token the shell already holds.
//!
//! Split from [`crate::auth`] at the 800-line cap. Everything here talks to
//! the first-party endpoints `apps/auth` serves for a client with no cookie
//! jar (D-089), running through `host::http` on both native and wasm32.

use crate::auth::{
    AuthError, base_url, delete_async, get_async, patch_json_async, post_json_async,
};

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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct TeamPermission {
    pub(crate) manage: bool,
    pub(crate) grantable: Vec<Role>,
}

/// A role id and the word for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Role {
    pub(crate) id: String,
    pub(crate) label: String,
}

/// `GET /workspaces/:id/invitations`.
pub(crate) async fn invitations(
    token: &str,
    workspace: &str,
) -> Result<(Vec<Invitation>, TeamPermission), AuthError> {
    let json = get_async(
        &format!("{}/workspaces/{workspace}/invitations", base_url()),
        token,
    )
    .await?;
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
pub(crate) async fn invite(
    token: &str,
    workspace: &str,
    email: &str,
    role: &str,
) -> Result<(Invitation, bool), AuthError> {
    let json = post_json_async(
        &format!("{}/workspaces/{workspace}/invitations", base_url()),
        token,
        &serde_json::json!({ "email": email, "role": role }),
    )
    .await?;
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
pub(crate) async fn withdraw(
    token: &str,
    workspace: &str,
    invitation: &str,
) -> Result<(), AuthError> {
    delete_async(
        &format!(
            "{}/workspaces/{workspace}/invitations/{invitation}",
            base_url()
        ),
        token,
    )
    .await
}

/// `PATCH /workspaces/:id/members/:userId`.
pub(crate) async fn set_role(
    token: &str,
    workspace: &str,
    user: &str,
    role: &str,
) -> Result<(), AuthError> {
    patch_json_async(
        &format!("{}/workspaces/{workspace}/members/{user}", base_url()),
        token,
        &serde_json::json!({ "role": role }),
    )
    .await
}

/// `DELETE /workspaces/:id/members/:userId`.
pub(crate) async fn remove_member(
    token: &str,
    workspace: &str,
    user: &str,
) -> Result<(), AuthError> {
    delete_async(
        &format!("{}/workspaces/{workspace}/members/{user}", base_url()),
        token,
    )
    .await
}

// ---- paying ----------------------------------------------------------------

/// What the Plan section shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Billing {
    /// `free`, `active`, `past_due`, `canceled`: the server's vocabulary.
    pub(crate) status: String,
    pub(crate) plan: String,
    pub(crate) seats: u32,
    pub(crate) can_manage: bool,
    pub(crate) unit_amount: Option<u64>,
    pub(crate) currency: Option<String>,
    pub(crate) read_only: Option<String>,
}

/// `GET /workspaces/:id/billing`.
pub(crate) async fn billing(token: &str, workspace: &str) -> Result<Billing, AuthError> {
    let json = get_async(
        &format!("{}/workspaces/{workspace}/billing", base_url()),
        token,
    )
    .await?;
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

/// Start paying, or manage an existing subscription via a Stripe-hosted URL.
pub(crate) async fn billing_link(
    token: &str,
    workspace: &str,
    what: &str,
) -> Result<String, AuthError> {
    let json = post_json_async(
        &format!("{}/workspaces/{workspace}/billing/{what}", base_url()),
        token,
        &serde_json::json!({}),
    )
    .await?;
    json.get("url")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AuthError::Server("the server did not return a link".to_owned()))
}

/// Somebody in the workspace, for the Team section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) role_label: String,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) email: String,
    pub(crate) role: String,
}

/// `GET /workspaces/:id/members`: who else is here.
pub(crate) async fn members(token: &str, workspace: &str) -> Result<Vec<Member>, AuthError> {
    let json = get_async(
        &format!("{}/workspaces/{workspace}/members", base_url()),
        token,
    )
    .await?;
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
