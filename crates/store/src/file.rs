//! Files: the row, not the document.
//!
//! The document itself lives in a Durable Object keyed by `document_id`, which
//! is stable for the file's life — renaming or moving a file never strands the
//! CRDT behind it.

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

fn map(row: &Row) -> File {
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
const COLUMNS: &str = r#"id, "workspaceId", "ownerId", "folderId", name, "documentId", "createdBy", "deletedAt", "updatedAt""#;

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
        .query_one(
            &format!(
                r#"INSERT INTO file (id, "workspaceId", "ownerId", "folderId", name, "documentId", "createdBy")
                   VALUES ($1, $2, $3, $4, $5, $6, $7)
                   RETURNING {COLUMNS}"#
            ),
            &[
                &id,
                &owner.workspace_id(),
                &owner.owner_id(),
                &folder_id,
                &name,
                &document_id,
                &created_by,
            ],
        )
        .await?;
    Ok(map(&row))
}

/// One file, if it is not in the trash.
///
/// # Errors
/// [`StoreError::NotFound`] when absent or deleted.
pub async fn get_file(client: &Client, id: &str) -> Result<File> {
    let row = client
        .query_opt(
            &format!(r#"SELECT {COLUMNS} FROM file WHERE id = $1 AND "deletedAt" IS NULL"#),
            &[&id],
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
        .query(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                      AND ($3::text IS NULL OR "folderId" = $3)
                    ORDER BY "createdAt" DESC"#
            ),
            &[&owner.workspace_id(), &owner.owner_id(), &folder_id],
        )
        .await?;
    Ok(rows.iter().map(map).collect())
}

/// Rename. The document id does not change, so nothing is stranded.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn rename_file(client: &Client, id: &str, name: &str) -> Result<File> {
    let row = client
        .query_opt(
            &format!(
                r#"UPDATE file SET name = $2, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NULL
                RETURNING {COLUMNS}"#
            ),
            &[&id, &name],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Move between folders, and possibly between owners.
///
/// Changing owner is a column write and nothing else — which is the whole
/// point of D-046, and the reason the first invitation is an insert rather
/// than a migration.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn move_file(
    client: &Client,
    id: &str,
    owner: &Owner,
    folder_id: Option<&str>,
) -> Result<File> {
    let row = client
        .query_opt(
            &format!(
                r#"UPDATE file
                      SET "workspaceId" = $2, "ownerId" = $3, "folderId" = $4, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NULL
                RETURNING {COLUMNS}"#
            ),
            &[&id, &owner.workspace_id(), &owner.owner_id(), &folder_id],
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
pub async fn delete_file(client: &Client, id: &str) -> Result<()> {
    let affected = client
        .execute(
            r#"UPDATE file SET "deletedAt" = now() WHERE id = $1 AND "deletedAt" IS NULL"#,
            &[&id],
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
pub async fn restore_file(client: &Client, id: &str) -> Result<File> {
    let row = client
        .query_opt(
            &format!(
                r#"UPDATE file SET "deletedAt" = NULL, "updatedAt" = now()
                    WHERE id = $1 AND "deletedAt" IS NOT NULL
                RETURNING {COLUMNS}"#
            ),
            &[&id],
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
        .query(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                      AND name ILIKE $3 ESCAPE '\'
                    ORDER BY "createdAt" DESC"#
            ),
            &[&owner.workspace_id(), &owner.owner_id(), &pattern],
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
        .query(
            &format!(
                r#"SELECT {COLUMNS} FROM file
                    WHERE "deletedAt" IS NOT NULL
                      AND ($1::text IS NULL OR "workspaceId" = $1)
                      AND ($2::text IS NULL OR "ownerId" = $2)
                    ORDER BY "deletedAt" DESC"#
            ),
            &[&owner.workspace_id(), &owner.owner_id()],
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
        .query_opt(
            &format!(r#"SELECT {COLUMNS} FROM file WHERE id = $1"#),
            &[&id],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}

/// Make a `LIKE` term match itself.
///
/// `%`, `_` and the escape character are wildcards; a file named `100%` is not
/// a request for every file.
fn escape_like(term: &str) -> String {
    let mut out = String::with_capacity(term.len());
    for ch in term.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// First run: the project and the file, in **one statement** (D-086, D-090).
///
/// Two inserts that must both happen. They cannot be two statements here — a
/// Hyperdrive connection serves one query — and they should not be even if
/// they could: a folder that exists with no file in it means the next
/// `POST /start` finds no files and creates a *second* `Drafts`. A
/// data-modifying CTE commits both or neither.
///
/// # Errors
/// [`StoreError::Database`].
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
) -> Result<File> {
    let row = client
        .query_one(
            &format!(
                r#"WITH new_folder AS (
                       INSERT INTO folder (id, "workspaceId", "ownerId", "parentId", name)
                       VALUES ($1, $2, $3, NULL, $4)
                       RETURNING id
                   )
                   INSERT INTO file (id, "workspaceId", "ownerId", "folderId",
                                     name, "documentId", "createdBy")
                   SELECT $5, $2, $3, new_folder.id, $6, $7, $8 FROM new_folder
                   RETURNING {COLUMNS}"#
            ),
            &[
                &folder_id,
                &owner.workspace_id(),
                &owner.owner_id(),
                &folder_name,
                &file_id,
                &file_name,
                &document_id,
                &created_by,
            ],
        )
        .await?;
    Ok(map(&row))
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
