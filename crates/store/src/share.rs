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

/// # Errors
/// [`StoreError::NotFound`].
pub async fn revoke_share_link(client: &Client, id: &str) -> Result<()> {
    let affected = client
        .execute_typed(
            r#"UPDATE share_link SET "revokedAt" = now() WHERE id = $1 AND "revokedAt" IS NULL"#,
            &[text(&id)],
        )
        .await?;
    if affected == 0 {
        return Err(StoreError::NotFound);
    }
    Ok(())
}
