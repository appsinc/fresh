//! Share links: the public read path.
//!
//! The token in the URL is not the row id. Revoking a link and issuing a new
//! one must not reuse an identifier somebody still has in a chat message.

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
    password_hash: Option<&str>,
) -> Result<ShareLink> {
    let row = client
        .query_one(
            &format!(
                r#"INSERT INTO share_link (id, "fileId", token, "createdBy", "passwordHash")
                   VALUES ($1, $2, $3, $4, $5) RETURNING {COLUMNS}"#
            ),
            &[&id, &file_id, &token, &created_by, &password_hash],
        )
        .await?;
    Ok(map(&row))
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
        .query_opt(
            &format!(
                r#"SELECT {COLUMNS} FROM share_link
                    WHERE token = $1
                      AND "revokedAt" IS NULL
                      AND ("expiresAt" IS NULL OR "expiresAt" > now())"#
            ),
            &[&token],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// # Errors
/// [`StoreError::NotFound`].
pub async fn revoke_share_link(client: &Client, id: &str) -> Result<()> {
    let affected = client
        .execute(
            r#"UPDATE share_link SET "revokedAt" = now() WHERE id = $1 AND "revokedAt" IS NULL"#,
            &[&id],
        )
        .await?;
    if affected == 0 {
        return Err(StoreError::NotFound);
    }
    Ok(())
}
