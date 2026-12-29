//! Files: the row, not the document.
//!
//! The document itself lives in a Durable Object keyed by `document_id`, which
//! is stable for the file's life — renaming or moving a file never strands the
//! CRDT behind it.

use crate::sql::text;
use crate::{Result, StoreError};
use tokio_postgres::{Client, Row};

/// Who a file belongs to. Exactly one of the two, enforced by a database
/// constraint as well as by this type: a file in both places, or neither, is
/// a file nobody can authorize (D-046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// A workspace. Authorized by the caller's role in it.
    Workspace(String),
    /// A person, outside any workspace. Authorized by being them.
    Personal(String),
}

impl Owner {
    #[must_use]
    pub fn workspace_id(&self) -> Option<&str> {
        match self {
            Self::Workspace(id) => Some(id),
            Self::Personal(_) => None,
        }
    }

    #[must_use]
    pub fn owner_id(&self) -> Option<&str> {
        match self {
            Self::Personal(id) => Some(id),
            Self::Workspace(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub id: String,
    pub owner: Owner,
    pub folder_id: Option<String>,
    pub name: String,
    /// The Durable Object holding the live CRDT.
    pub document_id: String,
    pub created_by: String,
    /// When the row last changed, in Unix seconds. `0` when the column is
    /// null, which no live row is.
    pub updated_at: u64,
    pub deleted: bool,
}

pub(crate) fn map(row: &Row) -> File {
    let workspace: Option<String> = row.get("workspaceId");
    let owner_id: Option<String> = row.get("ownerId");
    File {
        id: row.get("id"),
        // The database constraint guarantees exactly one is set, so the
        // fallback is unreachable rather than a silent default.
        owner: match (workspace, owner_id) {
            (Some(w), _) => Owner::Workspace(w),
            (None, Some(o)) => Owner::Personal(o),
            (None, None) => unreachable!("file_one_owner constraint guarantees one owner"),
        },
        folder_id: row.get("folderId"),
        name: row.get("name"),
        document_id: row.get("documentId"),
        created_by: row.get("createdBy"),
        deleted: row
            .get::<_, Option<std::time::SystemTime>>("deletedAt")
            .is_some(),
        // Unix seconds. The dashboard's `Edited` column needs a time, and a
        // `SystemTime` cannot cross into JSON or into `apps/desktop` without
        // one of them growing a date library.
        updated_at: row
            .get::<_, Option<std::time::SystemTime>>("updatedAt")
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs()),
    }
}

// One line on purpose: `\` is not an escape inside a raw string, so a line
// continuation here puts a literal backslash into the SQL and every query
// using it fails with a syntax error.
pub(crate) const COLUMNS: &str = r#"id, "workspaceId", "ownerId", "folderId", name, "documentId", "createdBy", "deletedAt", "updatedAt""#;

/// Create a file and the document id its Durable Object will be named by.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn create_file(
    client: &Client,
    id: &str,
    document_id: &str,
    owner: &Owner,
    created_by: &str,
    name: &str,
    folder_id: Option<&str>,
) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"INSERT INTO file (id, "workspaceId", "ownerId", "folderId", name, "documentId", "createdBy")
                   SELECT $1, $2, $3, $4, $5, $6, $7
                    WHERE $4::text IS NULL OR EXISTS (
                          SELECT 1 FROM folder
                           WHERE id = $4 AND "deletedAt" IS NULL
                             AND ($2::text IS NULL OR "workspaceId" = $2)
                             AND ($3::text IS NULL OR "ownerId" = $3))
               ON CONFLICT (id) DO NOTHING
                   RETURNING {COLUMNS}"#
            ),
            &[text(&id), text(&owner.workspace_id()), text(&owner.owner_id()), text(&folder_id), text(&name), text(&document_id), text(&created_by)],
        )
        .await?;

    // **Idempotent, because the id is the client's** (D-093). The desktop
    // mints it so the row can be on screen before the request is sent, which
    // means the request can be retried — and a retry that made a second file
    // would be worse than the latency it is there to hide. The same id twice
    // gives back the same row.
    //
    // `ON CONFLICT DO NOTHING` returns nothing on a conflict, which is
    // indistinguishable here from the folder check failing, so the row is read
    // back to tell those two apart. Only on the conflict path: the common case
    // is still one statement.
    let row = match row {
        Some(row) => row,
        None => {
            let existing = get_file(client, id).await?;
            // Somebody else's id is not yours to collide with. Owner mismatch
            // is the same 404 every other read gives, for the same reason.
            if existing.owner != *owner {
                return Err(StoreError::NotFound);
            }
            return Ok(existing);
        }
    };
    Ok(map(&row))
}

/// One file, if it is not in the trash.
///
/// # Errors
/// [`StoreError::NotFound`] when absent or deleted.
pub async fn get_file(client: &Client, id: &str) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(r#"SELECT {COLUMNS} FROM file WHERE id = $1 AND "deletedAt" IS NULL"#),
            &[text(&id)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Files in a workspace or a personal space, newest first.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn list_files(
    client: &Client,
    owner: &Owner,
    folder_id: Option<&str>,
) -> Result<Vec<File>> {
    // Two shapes of owner means two predicates, written once rather than at
    // every call site.
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                      AND ($3::text IS NULL OR "folderId" = $3)
                    ORDER BY "createdAt" DESC"#
            ),
            &[
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&folder_id),
            ],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// Rename. The document id does not change, so nothing is stranded.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn rename_file(client: &Client, id: &str, owner: &Owner, name: &str) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE file SET name = $4, "updatedAt" = now()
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

/// Move between folders, and possibly between owners.
///
/// Changing owner is a column write and nothing else — which is the whole
/// point of D-046, and the reason the first invitation is an insert rather
/// than a migration. `from` is who must own it already and `to` is where it
/// lands; the API passes the same owner for both, and the personal-workspace
/// conversion is the one caller that does not.
///
/// Both checks are predicates rather than a `SELECT` first (D-091): one
/// statement, one connection, and no gap between checking and writing.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn move_file(
    client: &Client,
    id: &str,
    from: &Owner,
    to: &Owner,
    folder_id: Option<&str>,
) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE file
                      SET "workspaceId" = $4, "ownerId" = $5, "folderId" = $6, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NULL
                      -- Who it belongs to *now*. The caller has to own it
                      -- before they may move it anywhere.
                      AND ($2::text IS NULL OR "workspaceId" = $2)
                      AND ($3::text IS NULL OR "ownerId" = $3)
                      -- And the destination folder has to be somewhere the
                      -- new owner may put it. Without this a legitimate
                      -- caller could file work into somebody else's tree.
                      AND ($6::text IS NULL OR EXISTS (
                            SELECT 1 FROM folder
                             WHERE id = $6 AND "deletedAt" IS NULL
                               AND ($4::text IS NULL OR "workspaceId" = $4)
                               AND ($5::text IS NULL OR "ownerId" = $5)))
                RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                text(&from.workspace_id()),
                text(&from.owner_id()),
                text(&to.workspace_id()),
                text(&to.owner_id()),
                text(&folder_id),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Move to trash. **Never a hard delete.**
///
/// A design tool that destroys work on a misclick is one nobody trusts twice,
/// and trust is most of what we are selling.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn delete_file(client: &Client, id: &str, owner: &Owner) -> Result<()> {
    let affected = client
        .execute_typed(
            r#"UPDATE file SET "deletedAt" = now()
                WHERE id = $1 AND "deletedAt" IS NULL
                  AND ($2::text IS NULL OR "workspaceId" = $2)
                  AND ($3::text IS NULL OR "ownerId" = $3)"#,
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

/// Bring one back out of the trash.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn restore_file(client: &Client, id: &str, owner: &Owner) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(
                r#"UPDATE file SET "deletedAt" = NULL, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NOT NULL
                      AND ($2::text IS NULL OR "workspaceId" = $2)
                      AND ($3::text IS NULL OR "ownerId" = $3)
                RETURNING {COLUMNS}"#
            ),
            &[
                text(&id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Files matching `query` by name, newest first.
///
/// `ILIKE` with the term escaped, not a full-text index: the thing being
/// searched is a short human-chosen name, and `to_tsvector` would tokenise
/// `Inventive quartz` into words a person typing `quar` never matches. The
/// escape matters — a name containing `%` is a name, and without it a search
/// for it returns the whole workspace.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn search_files(client: &Client, owner: &Owner, query: &str) -> Result<Vec<File>> {
    let pattern = format!("%{}%", escape_like(query));
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                      AND name ILIKE $3 ESCAPE '\'
                    ORDER BY "createdAt" DESC"#
            ),
            &[
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&pattern),
            ],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// What is in the trash, most recently deleted first.
///
/// # Errors
/// [`StoreError::Database`].
pub async fn list_deleted_files(client: &Client, owner: &Owner) -> Result<Vec<File>> {
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NOT NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                    ORDER BY "deletedAt" DESC"#
            ),
            &[text(&owner.workspace_id()), text(&owner.owner_id())],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// One file whether or not it is in the trash.
///
/// [`get_file`] deliberately hides deleted rows, which is right everywhere
/// except restore: the caller has to be allowed to look at the thing it is
/// about to bring back, and has to be checked for owning it first.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn get_file_including_deleted(client: &Client, id: &str) -> Result<File> {
    let row = client
        .query_typed_opt(
            &format!(r#"SELECT {COLUMNS} FROM file WHERE id = $1"#),
            &[text(&id)],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Make a `LIKE` term match itself.
///
/// `%`, `_` and the escape character are wildcards; a file named `100%` is not
/// a request for every file.
pub(crate) fn escape_like(term: &str) -> String {
    let mut out = String::with_capacity(term.len());
    for ch in term.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// The landing, in **one statement**: the file to open, created if there is
/// none (D-086, D-091).
///
/// Returns the file and whether this call made it.
///
/// **Why one statement and not three.** A Hyperdrive connection serves one
/// query, and a second connection left abandoned goes back to the pool
/// mid-conversation — the next request to borrow it dies on `unexpected
/// message from server`, measured at nine failures in twenty. So list, create
/// folder and create file are a single data-modifying CTE, which also makes
/// first run atomic: a folder created without its file would make the next
/// `POST /start` find no files and create a *second* `Drafts`.
#[allow(clippy::too_many_arguments)]
pub async fn start_workspace(
    client: &Client,
    folder_id: &str,
    folder_name: &str,
    file_id: &str,
    document_id: &str,
    owner: &Owner,
    created_by: &str,
    file_name: &str,
) -> Result<(File, bool)> {
    let row = client
        .query_typed_one(
            &format!(
                r#"WITH existing AS (
                       SELECT {COLUMNS} FROM file
                        WHERE "deletedAt" IS NULL
                          AND ($2::text IS NULL OR "workspaceId" = $2)
                          AND ($3::text IS NULL OR "ownerId" = $3)
                        ORDER BY "createdAt" DESC
                        LIMIT 1
                   ), new_folder AS (
                       INSERT INTO folder (id, "workspaceId", "ownerId", "parentId", name)
                       SELECT $1, $2, $3, NULL, $4
                        WHERE NOT EXISTS (SELECT 1 FROM existing)
                       RETURNING id
                   ), new_file AS (
                       INSERT INTO file (id, "workspaceId", "ownerId", "folderId",
                                         name, "documentId", "createdBy")
                       SELECT $5, $2, $3, nf.id, $6, $7, $8 FROM new_folder nf
                       RETURNING {COLUMNS}
                   )
                   SELECT {COLUMNS}, FALSE AS created FROM existing
                   UNION ALL
                   SELECT {COLUMNS}, TRUE AS created FROM new_file"#
            ),
            &[
                text(&folder_id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&folder_name),
                text(&file_id),
                text(&file_name),
                text(&document_id),
                text(&created_by),
            ],
        )
        .await?;
    let created: bool = row.get("created");
    Ok((map(&row), created))
}

#[cfg(test)]
mod like_tests {
    use super::escape_like;

    /// The wildcards, and the escape itself — a name is a name.
    #[test]
    fn wildcards_in_a_name_are_not_wildcards() {
        assert_eq!(escape_like("100%"), r"100\%");
        assert_eq!(escape_like("a_b"), r"a\_b");
        assert_eq!(escape_like(r"back\slash"), r"back\\slash");
        assert_eq!(escape_like("Inventive quartz"), "Inventive quartz");
    }
}
