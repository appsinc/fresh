//! Comments, including the ones an agent writes.
//!
//! A reply is a comment with a parent, not a separate table: threading is a
//! pointer, and a schema that makes replies special makes every query special.
//!
//! **Access is a predicate inside every statement** (D-091): a comment can be
//! written, read or resolved only through a file the caller's workspace owns,
//! and the check is inseparable from the write it guards.

use crate::sql::{flag, text};
use crate::{Result, StoreError};
use tokio_postgres::{Client, Row};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub file_id: String,
    pub parent_id: Option<String>,
    pub author_id: String,
    /// The author's display name, joined in so the panel never has to ask
    /// `apps/auth` who somebody is per row.
    pub author: String,
    pub node_id: Option<String>,
    pub body: String,
    /// Attributed "via MCP" in the interface (D-49). An agent's reply is
    /// never anonymous and never passed off as the person's.
    pub via_agent: bool,
    pub resolved: bool,
    pub created_at: std::time::SystemTime,
}

const COLUMNS: &str = r#"c.id, c."fileId", c."parentId", c."authorId", u.name AS author,
                         c."nodeId", c.body, c."viaAgent", c."resolvedAt", c."createdAt""#;

fn map(row: &Row) -> Comment {
    Comment {
        id: row.get("id"),
        file_id: row.get("fileId"),
        parent_id: row.get("parentId"),
        author_id: row.get("authorId"),
        author: row.get("author"),
        node_id: row.get("nodeId"),
        body: row.get("body"),
        via_agent: row.get("viaAgent"),
        resolved: row
            .get::<_, Option<std::time::SystemTime>>("resolvedAt")
            .is_some(),
        created_at: row.get("createdAt"),
    }
}

/// The file-access predicate every comment statement carries.
const FILE_IS_OURS: &str = r#"EXISTS (
    SELECT 1 FROM file f
     WHERE f.id = $2 AND f."deletedAt" IS NULL
       AND ($8::text IS NULL OR f."workspaceId" = $8)
       AND ($9::text IS NULL OR f."ownerId" = $9))"#;

/// # Errors
/// [`StoreError::NotFound`] when the file is not the caller's; a reply to a
/// comment on another file is the same answer, deliberately.
#[allow(clippy::too_many_arguments)]
pub async fn create_comment(
    client: &Client,
    id: &str,
    file_id: &str,
    author_id: &str,
    body: &str,
    node_id: Option<&str>,
    parent_id: Option<&str>,
    via_agent: bool,
    owner: &crate::Owner,
) -> Result<Comment> {
    let inserted = client
        .query_typed_opt(
            &format!(
                r#"WITH inserted AS (
                       INSERT INTO comment (id, "fileId", "authorId", body, "nodeId", "parentId", "viaAgent")
                       SELECT $1, $2, $3, $4, $5, $6, $7
                        WHERE {FILE_IS_OURS}
                          AND ($6::text IS NULL OR EXISTS (
                              SELECT 1 FROM comment p
                               WHERE p.id = $6 AND p."fileId" = $2 AND p."deletedAt" IS NULL))
                       RETURNING *)
                   SELECT {COLUMNS} FROM inserted c JOIN "user" u ON u.id = c."authorId""#
            ),
            &[
                text(&id),
                text(&file_id),
                text(&author_id),
                text(&body),
                text(&node_id),
                text(&parent_id),
                flag(&via_agent),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?;
    inserted.as_ref().map(map).ok_or(StoreError::NotFound)
}

/// Every live comment on a file, oldest first so a thread reads in order.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn list_comments(
    client: &Client,
    file_id: &str,
    owner: &crate::Owner,
) -> Result<Vec<Comment>> {
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM comment c
                     JOIN "user" u ON u.id = c."authorId"
                    WHERE c."fileId" = $1 AND c."deletedAt" IS NULL
                      AND EXISTS (
                          SELECT 1 FROM file f
                           WHERE f.id = $1 AND f."deletedAt" IS NULL
                             AND ($2::text IS NULL OR f."workspaceId" = $2)
                             AND ($3::text IS NULL OR f."ownerId" = $3))
                    ORDER BY c."createdAt" ASC"#
            ),
            &[
                text(&file_id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// Resolve one comment — in practice a thread's root, though any member
/// answers to it.
///
/// # Errors
/// [`StoreError::NotFound`] when the comment is not on a file the caller's
/// workspace owns, or does not exist — one answer, deliberately.
pub async fn resolve_comment(
    client: &Client,
    id: &str,
    by: &str,
    owner: &crate::Owner,
) -> Result<Comment> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"WITH updated AS (
                       UPDATE comment SET "resolvedAt" = now(), "resolvedBy" = $2, "updatedAt" = now()
                        WHERE id = $1 AND "deletedAt" IS NULL
                          AND EXISTS (
                              SELECT 1 FROM file f
                               WHERE f.id = comment."fileId" AND f."deletedAt" IS NULL
                                 AND ($3::text IS NULL OR f."workspaceId" = $3)
                                 AND ($4::text IS NULL OR f."ownerId" = $4))
                       RETURNING *)
                   SELECT {COLUMNS} FROM updated c JOIN "user" u ON u.id = c."authorId""#
            ),
            &[
                text(&id),
                text(&by),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}
