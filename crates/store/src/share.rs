//! Share links: the public read path.
//!
//! The token in the URL is not the row id. Revoking a link and issuing a new
//! one must not reuse an identifier somebody still has in a chat message.

use crate::sql::text;
use crate::{Result, StoreError};
use tokio_postgres::{Client, Row};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareLink {
    pub id: String,
    pub file_id: String,
    pub token: String,
    pub has_password: bool,
    pub allow_copy: bool,
    pub show_comments: bool,
    pub revoked: bool,
}

const COLUMNS: &str = r#"id, "fileId", token, ("passwordHash" IS NOT NULL) AS "hasPassword", "allowCopy", "showComments", "revokedAt""#;

fn map(row: &Row) -> ShareLink {
    ShareLink {
        id: row.get("id"),
        file_id: row.get("fileId"),
        token: row.get("token"),
        has_password: row.get("hasPassword"),
        allow_copy: row.get("allowCopy"),
        show_comments: row.get("showComments"),
        revoked: row
            .get::<_, Option<std::time::SystemTime>>("revokedAt")
            .is_some(),
    }
}

/// # Errors
/// [`StoreError::Database`].
pub async fn create_share_link(
    client: &Client,
    id: &str,
    file_id: &str,
    token: &str,
    created_by: &str,
    owner: &crate::Owner,
) -> Result<ShareLink> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"INSERT INTO share_link (id, "fileId", token, "createdBy")
                   SELECT $1, $2, $3, $4
                    WHERE EXISTS (
                          SELECT 1 FROM file
                           WHERE id = $2 AND "deletedAt" IS NULL
                             AND ($5::text IS NULL OR "workspaceId" = $5)
                             AND ($6::text IS NULL OR "ownerId" = $6))
                   RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                text(&file_id),
                text(&token),
                text(&created_by),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?
        // Not this caller's file, or not a file at all — one answer.
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// A link and the file it points at, in one query.
///
/// The public read path: no session, no bearer token, the token in the URL is
/// the whole credential (D-058). One statement rather than resolve-then-read,
/// because a second query needs a second connection and an abandoned one
/// poisons Hyperdrive's pool for whoever borrows it next (D-091).
///
/// # Errors
/// [`StoreError::NotFound`] when the token is unknown or its file is in the
/// trash. A revoked link still resolves, so the caller can say so.
pub async fn resolve_share_target(
    client: &Client,
    token: &str,
) -> Result<(ShareLink, String, String)> {
    let row = client
        .query_typed_opt(
            r#"SELECT s.id, s."fileId", s.token,
                      (s."passwordHash" IS NOT NULL) AS "hasPassword",
                      s."allowCopy", s."showComments", s."revokedAt",
                      f.name AS "fileName", f."documentId" AS "fileDocument"
                 FROM share_link s
                 JOIN file f ON f.id = s."fileId" AND f."deletedAt" IS NULL
                WHERE s.token = $1"#,
            &[text(&token)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    let name: String = row.get("fileName");
    let document: String = row.get("fileDocument");
    Ok((map(&row), name, document))
}

/// Resolve a public token to its link.
///
/// **Takes no caller**: this is the path a link recipient uses, and they have
/// no account. Revoked and expired links resolve to [`StoreError::NotFound`]
/// rather than to a distinguishable error — a revoked link should look exactly
/// like one that never existed.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn resolve_share_link(client: &Client, token: &str) -> Result<ShareLink> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"SELECT {COLUMNS} FROM share_link
                    WHERE token = $1
                      AND "revokedAt" IS NULL
                      AND ("expiresAt" IS NULL OR "expiresAt" > now())"#
            ),
            &[text(&token)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Change a link's settings: who may copy, and when it stops working.
///
/// **Ownership is a predicate inside the `UPDATE`** (D-091), exactly as it
/// is inside the `INSERT` that minted the link: changing somebody else's
/// link is the escalation this check exists to stop, and it is inseparable
/// from the write. `expires_hours` is `Some(None)` to clear an expiry,
/// `Some(Some(h))` to set one `h` hours out, `None` to leave it alone —
/// the same three-state shape `allow_copy` has with two.
///
/// # Errors
/// [`StoreError::NotFound`] when the link is not the caller's (or not a
/// link at all) — one answer, deliberately.
pub async fn update_share_link(
    client: &Client,
    id: &str,
    owner: &crate::Owner,
    allow_copy: Option<bool>,
    show_comments: Option<bool>,
    expires_hours: Option<Option<i64>>,
) -> Result<ShareLink> {
    let (set_expiry, hours) = match expires_hours {
        None => (false, 0),
        Some(None) => (true, -1),
        Some(Some(h)) => (true, h),
    };
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE share_link s
                      SET "allowCopy" = COALESCE($2, s."allowCopy"),
                          "showComments" = COALESCE($3, s."showComments"),
                          "expiresAt" = CASE
                              WHEN NOT $4 THEN s."expiresAt"
                              WHEN $5 < 0 THEN NULL
                              ELSE now() + make_interval(hours => $5::int)
                          END
                    WHERE s.id = $1
                      AND EXISTS (
                          SELECT 1 FROM file f
                           WHERE f.id = s."fileId" AND f."deletedAt" IS NULL
                             AND ($6::text IS NULL OR f."workspaceId" = $6)
                             AND ($7::text IS NULL OR f."ownerId" = $7))
                   RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                crate::sql::flag(&allow_copy),
                crate::sql::flag(&show_comments),
                crate::sql::flag(&set_expiry),
                crate::sql::int8(&hours),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Turn a link off for good. The same ownership predicate as the update
/// (D-091): revoking somebody else's link is the escalation it stops.
///
/// # Errors
/// [`StoreError::NotFound`] when the link is not the caller's, not live,
/// or not a link at all — one answer, deliberately.
pub async fn revoke_share_link(client: &Client, id: &str, owner: &crate::Owner) -> Result<()> {
    let affected = client
        .execute_typed(
            r#"UPDATE share_link s SET "revokedAt" = now()
                WHERE s.id = $1 AND s."revokedAt" IS NULL
                  AND EXISTS (
                      SELECT 1 FROM file f
                       WHERE f.id = s."fileId" AND f."deletedAt" IS NULL
                         AND ($2::text IS NULL OR f."workspaceId" = $2)
                         AND ($3::text IS NULL OR f."ownerId" = $3))"#,
            &[
                text(&id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?;
    if affected == 0 {
        return Err(StoreError::NotFound);
    }
    Ok(())
}
