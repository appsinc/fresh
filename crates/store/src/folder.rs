//! Folders. A tree by parent pointer, owned the same way files are.

use crate::sql::text;
use crate::{Result, StoreError, file::Owner};
use tokio_postgres::{Client, Row};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub owner: Owner,
    pub parent_id: Option<String>,
    pub name: String,
}

const COLUMNS: &str = r#"id, "workspaceId", "ownerId", "parentId", name"#;

fn map(row: &Row) -> Folder {
    let workspace: Option<String> = row.get("workspaceId");
    let owner_id: Option<String> = row.get("ownerId");
    Folder {
        id: row.get("id"),
        owner: match (workspace, owner_id) {
            (Some(w), _) => Owner::Workspace(w),
            (None, Some(o)) => Owner::Personal(o),
            (None, None) => unreachable!("folder_one_owner constraint guarantees one owner"),
        },
        parent_id: row.get("parentId"),
        name: row.get("name"),
    }
}

/// # Errors
/// [`StoreError::Database`].
pub async fn create_folder(
    client: &Client,
    id: &str,
    owner: &Owner,
    name: &str,
    parent_id: Option<&str>,
) -> Result<Folder> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"INSERT INTO folder (id, "workspaceId", "ownerId", "parentId", name)
                   SELECT $1, $2, $3, $4, $5
                    WHERE $4::text IS NULL OR EXISTS (
                          SELECT 1 FROM folder
                           WHERE id = $4 AND "deletedAt" IS NULL
                             AND ($2::text IS NULL OR "workspaceId" = $2)
                             AND ($3::text IS NULL OR "ownerId" = $3))
               ON CONFLICT (id) DO NOTHING
                   RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&parent_id),
                text(&name),
            ],
        )
        .await?;

    // Idempotent for the reason `create_file` is (D-093): the id is the
    // client's, so the request can be retried, and a retry that made a second
    // project would be worse than the latency it hides.
    let row = match row {
        Some(row) => row,
        None => {
            let existing = get_folder(client, id).await?;
            if existing.owner != *owner {
                return Err(StoreError::NotFound);
            }
            return Ok(existing);
        }
    };
    Ok(map(&row))
}

/// Folders directly inside `parent_id`, or at the root when it is `None`.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn list_folders(
    client: &Client,
    owner: &Owner,
    parent_id: Option<&str>,
) -> Result<Vec<Folder>> {
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM folder
                    WHERE "deletedAt" IS NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                      AND "parentId" IS NOT DISTINCT FROM $3
                    ORDER BY name ASC"#
            ),
            &[
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&parent_id),
            ],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// Whether a folder belongs to this owner.
///
/// Used before a move: putting a file into somebody else's folder would be a
/// cross-workspace write that every role check above it had already passed.
///
/// # Errors
/// [`StoreError::NotFound`] when the folder does not exist at all.
pub async fn folder_belongs_to(client: &Client, folder_id: &str, owner: &Owner) -> Result<()> {
    let row = client
        .query_typed_opt(
            r#"SELECT "workspaceId", "ownerId" FROM folder WHERE id = $1 AND "deletedAt" IS NULL"#,
            &[text(&folder_id)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;

    let workspace: Option<String> = row.get("workspaceId");
    let owner_id: Option<String> = row.get("ownerId");
    let matches = match owner {
        Owner::Workspace(id) => workspace.as_deref() == Some(id.as_str()),
        Owner::Personal(id) => owner_id.as_deref() == Some(id.as_str()),
    };
    if matches {
        Ok(())
    } else {
        Err(StoreError::Forbidden)
    }
}

/// One folder, if it is not in the trash.
///
/// # Errors
/// [`StoreError::NotFound`] when absent or deleted.
pub async fn get_folder(client: &Client, id: &str) -> Result<Folder> {
    let row = client
        .query_typed_opt(
            &format!(r#"SELECT {COLUMNS} FROM folder WHERE id = $1 AND "deletedAt" IS NULL"#),
            &[text(&id)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Rename a project.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn rename_folder(client: &Client, id: &str, owner: &Owner, name: &str) -> Result<Folder> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE folder SET name = $4, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NULL
                      AND ($2::text IS NULL OR "workspaceId" = $2)
                      AND ($3::text IS NULL OR "ownerId" = $3)
                RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&name),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Delete a project. **The files in it survive, unfiled.**
///
/// Deleting a project is filing, not destruction: a person clearing up their
/// sidebar has not asked to lose the work inside it, and a design tool that
/// reads that click as "delete six files" is one nobody trusts twice. So the
/// folder goes to the trash and its files land in *All files* with no project
/// — recoverable by dragging them back, with nothing to recover.
///
/// **One statement, not a transaction** (D-091). A Hyperdrive connection here
/// serves exactly one query, so the three writes cannot be three statements:
/// the second would find the connection gone and leave a folder in the trash
/// still holding its files. Data-modifying CTEs run against one snapshot and
/// commit together, which is the atomicity a transaction would have given.
///
/// The owner check is **inside** the statement rather than a `SELECT` before
/// it. That is what removes the second query, and it closes a time-of-check
/// gap as a side effect: nothing can move the folder between the check and the
/// delete, because there is no between.
///
/// # Errors
/// [`StoreError::NotFound`] when the folder is absent, already deleted, or
/// belongs to somebody else — the three are deliberately one answer.
pub async fn delete_folder(client: &Client, id: &str, owner: &Owner) -> Result<()> {
    let rows = client
        .query_typed(
            r#"WITH target AS (
                   SELECT id FROM folder
                    WHERE id = $1 AND "deletedAt" IS NULL
                      AND ($2::text IS NULL OR "workspaceId" = $2)
                      AND ($3::text IS NULL OR "ownerId" = $3)
               ), unfiled AS (
                   UPDATE file SET "folderId" = NULL, "updatedAt" = now()
                    WHERE "folderId" IN (SELECT id FROM target)
                      AND "deletedAt" IS NULL
               ), subfolders AS (
                   -- One level, because the product has one: nesting is not
                   -- something a person can create yet, and a recursive CTE
                   -- here would be a guess about what it will mean when they
                   -- can.
                   UPDATE folder SET "deletedAt" = now()
                    WHERE "parentId" IN (SELECT id FROM target)
                      AND "deletedAt" IS NULL
               )
               UPDATE folder SET "deletedAt" = now()
                WHERE id IN (SELECT id FROM target)
               RETURNING id"#,
            &[
                text(&id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?;
    if rows.is_empty() {
        return Err(StoreError::NotFound);
    }
    Ok(())
}
