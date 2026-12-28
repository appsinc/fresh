//! Comments, including the ones an agent writes.
//!
//! A reply is a comment with a parent, not a separate table: threading is a
//! pointer, and a schema that makes replies special makes every query special.

use crate::sql::{flag, text};
use crate::{Result, StoreError};
use tokio_postgres::{Client, Row};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub file_id: String,
    pub parent_id: Option<String>,
    pub author_id: String,
    pub node_id: Option<String>,
    pub body: String,
    /// Attributed "via MCP" in the interface (D-49). An agent's reply is
    /// never anonymous and never passed off as the person's.
    pub via_agent: bool,
    pub resolved: bool,
}

const COLUMNS: &str =
    r#"id, "fileId", "parentId", "authorId", "nodeId", body, "viaAgent", "resolvedAt""#;

fn map(row: &Row) -> Comment {
    Comment {
        id: row.get("id"),
        file_id: row.get("fileId"),
        parent_id: row.get("parentId"),
        author_id: row.get("authorId"),
        node_id: row.get("nodeId"),
        body: row.get("body"),
        via_agent: row.get("viaAgent"),
        resolved: row
            .get::<_, Option<std::time::SystemTime>>("resolvedAt")
            .is_some(),
    }
}

/// # Errors
/// [`StoreError::Database`].
pub async fn create_comment(
    client: &Client,
    id: &str,
    file_id: &str,
    author_id: &str,
    body: &str,
    node_id: Option<&str>,
    parent_id: Option<&str>,
    via_agent: bool,
) -> Result<Comment> {
    let row = client
        .query_typed_one(
            &format!(
                r#"INSERT INTO comment (id, "fileId", "authorId", body, "nodeId", "parentId", "viaAgent")
                   VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNS}"#
            ),
            &[text(&id), text(&file_id), text(&author_id), text(&body), text(&node_id), text(&parent_id), flag(&via_agent)],
        )
        .await?;
    Ok(map(&row))
}

/// Every live comment on a file, oldest first so a thread reads in order.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn list_comments(client: &Client, file_id: &str) -> Result<Vec<Comment>> {
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM comment
                    WHERE "fileId" = $1 AND "deletedAt" IS NULL
                    ORDER BY "createdAt" ASC"#
            ),
            &[text(&file_id)],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// # Errors
/// [`StoreError::NotFound`].
pub async fn resolve_comment(client: &Client, id: &str, by: &str) -> Result<Comment> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE comment SET "resolvedAt" = now(), "resolvedBy" = $2, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NULL
                RETURNING {COLUMNS}"#
            ),
            &[text(&id), text(&by)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}
