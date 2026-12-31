//! Assets: the row behind an image's bytes (0045).
//!
//! The bytes themselves live in R2 under `<owner id>/<name>`; this table is
//! what says an owner has them, what type they are, and how big. `name` is
//! content-addressed (`doc::assets`), so inserting the same bytes twice is a
//! no-op by construction rather than by a check.

use crate::sql::{int8, text};
use crate::{Owner, Result, StoreError};
use tokio_postgres::{Client, Row};

/// One asset, as the serve path needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// The content-addressed file name: `<32 hex>.<ext>`.
    pub name: String,
    pub owner: Owner,
    pub content_type: String,
    pub byte_size: u64,
}

const COLUMNS: &str = r#"name, "workspaceId", "ownerId", "contentType", "byteSize""#;

fn map(row: &Row) -> Asset {
    let workspace: Option<String> = row.get("workspaceId");
    let owner_id: Option<String> = row.get("ownerId");
    Asset {
        name: row.get("name"),
        owner: match (workspace, owner_id) {
            (Some(w), _) => Owner::Workspace(w),
            (None, Some(o)) => Owner::Personal(o),
            (None, None) => unreachable!("asset_one_owner guarantees one owner"),
        },
        content_type: row.get("contentType"),
        // BIGINT in the schema; a negative size is not a size.
        byte_size: u64::try_from(row.get::<_, i64>("byteSize")).unwrap_or(0),
    }
}

/// Record an asset against the owner of `file_id`, insert-or-noop.
///
/// Returns the row and whether this call made it: `false` means the same
/// bytes were already there, which is dedupe working rather than an error.
///
/// **The file check is a predicate inside the insert** (D-091): the asset
/// lands under the file's owner only when the file exists, is not in the
/// trash, and belongs to the caller. A bogus or foreign file id inserts
/// nothing and reads back as [`StoreError::NotFound`].
///
/// # Errors
/// [`StoreError::NotFound`] when the file is absent or not the caller's.
pub async fn record_asset(
    client: &Client,
    file_id: &str,
    owner: &Owner,
    name: &str,
    content_type: &str,
    byte_size: u64,
) -> Result<(Asset, bool)> {
    let size = i64::try_from(byte_size).unwrap_or(i64::MAX);
    let row = client
        .query_typed_opt(
            &format!(
                r#"INSERT INTO asset (name, "workspaceId", "ownerId", "contentType", "byteSize")
                   SELECT $1, f."workspaceId", f."ownerId", $5, $6
                     FROM file f
                    WHERE f.id = $2 AND f."deletedAt" IS NULL
                      AND ($3::text IS NULL OR f."workspaceId" = $3)
                      AND ($4::text IS NULL OR f."ownerId" = $4)
               ON CONFLICT DO NOTHING
                   RETURNING {COLUMNS}"#
            ),
            &[
                text(&name),
                text(&file_id),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
                text(&content_type),
                int8(&size),
            ],
        )
        .await?;

    // Nothing back means either the row already exists (the dedupe path) or
    // the file check failed. Read back to tell them apart, the same shape
    // `create_file` uses on its conflict path.
    match row {
        Some(row) => Ok((map(&row), true)),
        None => get_asset(client, file_id, owner, name)
            .await
            .map(|asset| (asset, false)),
    }
}

/// One asset, authorized through the file it is being read under.
///
/// The join says three things in one statement: the file exists and is the
/// caller's, the asset exists, and the two share an owner. Any of them false
/// is the same [`StoreError::NotFound`], deliberately, so a guessed name
/// cannot confirm what another workspace has uploaded.
///
/// # Errors
/// [`StoreError::NotFound`].
pub async fn get_asset(client: &Client, file_id: &str, owner: &Owner, name: &str) -> Result<Asset> {
    let row = client
        .query_typed_opt(
            r#"SELECT a.name, a."workspaceId", a."ownerId", a."contentType", a."byteSize"
                 FROM asset a
                 JOIN file f
                   ON a."workspaceId" IS NOT DISTINCT FROM f."workspaceId"
                  AND a."ownerId" IS NOT DISTINCT FROM f."ownerId"
                WHERE f.id = $1 AND f."deletedAt" IS NULL
                  AND ($3::text IS NULL OR f."workspaceId" = $3)
                  AND ($4::text IS NULL OR f."ownerId" = $4)
                  AND a.name = $2"#,
            &[
                text(&file_id),
                text(&name),
                text(&owner.workspace_id()),
                text(&owner.owner_id()),
            ],
        )
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(map(&row))
}
