//! A paged, filtered file list — the one read MCP makes (D-094).
//!
//! # Why not [`list_files`](crate::list_files)
//!
//! That one answers the dashboard, which holds a whole workspace in memory
//! and wants it in one go. This one answers an agent, where every row is
//! spent out of a context window, so it pages, caps, and reports how many
//! rows it did not return. Two callers with genuinely different costs; one
//! function serving both would be a compromise that suits neither.
//!
//! # The cursor is a keyset, not an offset
//!
//! `OFFSET 50` re-reads the first fifty rows on every page and, worse, skips
//! a row when one is created while an agent is paging — which is exactly what
//! an agent paging through a workspace it is also writing to would do to
//! itself. The cursor carries the last row's sort key instead, so the next
//! page starts where the previous one stopped regardless of what changed.

use crate::file::{COLUMNS, File, Owner, escape_like, map};
use crate::sql::{flag, text};
use crate::{Result, StoreError};
use tokio_postgres::Client;

/// What an agent asked for.
#[derive(Debug, Clone, Default)]
pub struct FilePage<'a> {
    /// Restrict to one project. `Some(None)` means files in no project at
    /// all — a filter in its own right, and the reason this is not
    /// `Option<&str>`.
    pub folder: Option<Option<&'a str>>,
    /// A name search, matched case-insensitively anywhere in the name, as
    /// the dashboard's own search matches.
    pub search: Option<&'a str>,
    /// Include files in the trash. The trash is a state, not a delete (D-12).
    pub archived: bool,
    pub limit: usize,
    /// From a previous page's `next`.
    pub cursor: Option<&'a str>,
}

/// One page of files, plus how many there are in total.
#[derive(Debug, Clone, Default)]
pub struct Paged {
    pub rows: Vec<File>,
    /// Matching rows ignoring the page. What lets a caller tell a complete
    /// answer from a truncated one.
    pub total: u64,
    /// Pass back as `cursor`. `None` when this page is the last.
    pub next: Option<String>,
}

/// Most recently edited first, which is what the dashboard shows.
///
/// Ordered by `updatedAt` rather than `createdAt` so an agent and a person
/// looking at the same workspace see it in the same order — parity with the
/// screen is the point of the surface (D-094). `id` breaks ties so the order
/// is total, which a keyset cursor requires.
///
/// # Errors
/// [`StoreError::Database`] when the query fails.
pub async fn page_files(client: &Client, owner: &Owner, page: &FilePage<'_>) -> Result<Paged> {
    let limit = page.limit.clamp(1, 200);
    let (cursor_at, cursor_id) = split_cursor(page.cursor)?;

    // `folder` is tri-state and SQL has no such parameter, so it becomes two:
    // "filter at all", and "to what". Written out rather than built by string
    // concatenation, because a predicate assembled from flags is a predicate
    // nobody can read back from the logs.
    let filter_folder = page.folder.is_some();
    let folder = page.folder.flatten();
    let search = page.search.map(|s| format!("%{}%", escape_like(s)));
    let workspace = owner.workspace_id();
    let person = owner.owner_id();

    const PREDICATE: &str = r#"
        WHERE ($1::text IS NULL OR "workspaceId" = $1)
          AND ($2::text IS NULL OR "ownerId" = $2)
          AND ($3::bool OR "deletedAt" IS NULL)
          AND (NOT $4::bool OR "folderId" IS NOT DISTINCT FROM $5::text)
          AND ($6::text IS NULL OR name ILIKE $6)
    "#;

    let total: u64 = {
        let rows = client
            .query_typed(
                &format!("SELECT count(*) FROM file {PREDICATE}"),
                &[
                    text(&workspace),
                    text(&person),
                    flag(&page.archived),
                    flag(&filter_folder),
                    text(&folder),
                    text(&search),
                ],
            )
            .await?;
        rows.first()
            .map_or(0, |r| r.get::<_, i64>(0))
            .try_into()
            .unwrap_or(0)
    };

    // The keyset: strictly after the cursor in the same order the rows come
    // back in. `$7` null means the first page, which this predicate lets
    // through untouched.
    let rows = client
        .query_typed(
            &format!(
                r#"SELECT {COLUMNS} FROM file {PREDICATE}
                     AND ($7::text IS NULL
                          OR (COALESCE("updatedAt", to_timestamp(0)), id)
                             < ($7::timestamptz, $8::text))
                   ORDER BY COALESCE("updatedAt", to_timestamp(0)) DESC, id DESC
                   LIMIT $9::bigint"#
            ),
            &[
                text(&workspace),
                text(&person),
                flag(&page.archived),
                flag(&filter_folder),
                text(&folder),
                text(&search),
                text(&cursor_at),
                text(&cursor_id),
                (&(limit as i64 + 1), tokio_postgres::types::Type::INT8),
            ],
        )
        .await?;

    // One more than asked for, so "is there another page" is a fact rather
    // than an inference from a full page — a page that happens to be exactly
    // `limit` long would otherwise always claim there is more.
    let mut files: Vec<File> = rows.iter().map(map).collect();
    let more = files.len() > limit;
    files.truncate(limit);

    let next = if more {
        files.last().map(|f| format!("{}|{}", f.updated_at, f.id))
    } else {
        None
    };

    Ok(Paged {
        rows: files,
        total,
        next,
    })
}

/// A cursor back into its two halves.
///
/// Refused rather than ignored when malformed: an unreadable cursor silently
/// treated as "start again" would make an agent page forever through the same
/// first fifty rows, which looks like a working loop.
fn split_cursor(cursor: Option<&str>) -> Result<(Option<String>, Option<String>)> {
    let Some(cursor) = cursor else {
        return Ok((None, None));
    };
    let Some((at, id)) = cursor.split_once('|') else {
        return Err(StoreError::Invalid("cursor"));
    };
    let seconds: i64 = at.parse().map_err(|_| StoreError::Invalid("cursor"))?;
    // Postgres reads this as a `timestamptz`; the column is stored in UTC.
    Ok((Some(epoch(seconds)), Some(id.to_owned())))
}

/// Unix seconds as a timestamp literal Postgres will cast.
fn epoch(seconds: i64) -> String {
    // `to_timestamp` would be cleaner, but the parameter is bound as text and
    // cast once in the predicate; formatting here keeps that cast simple.
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
    )
}

/// Days since the epoch to a civil date. Howard Hinnant's algorithm, which is
/// the standard one and is exact for every date Postgres can hold.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::{epoch, split_cursor};

    /// A cursor round-trips through the format the page emits.
    #[test]
    fn a_cursor_splits_into_a_time_and_an_id() {
        let (at, id) = split_cursor(Some("1700000000|file_01")).expect("valid");
        assert_eq!(id.as_deref(), Some("file_01"));
        assert_eq!(at.as_deref(), Some("2023-11-14T22:13:20Z"));
    }

    /// **A malformed cursor is refused, not ignored.** Treated as "start
    /// again" it would send an agent round the same first page forever, which
    /// presents as a working loop rather than as an error.
    #[test]
    fn a_malformed_cursor_is_an_error() {
        assert!(split_cursor(Some("nonsense")).is_err());
        assert!(split_cursor(Some("notanumber|file_01")).is_err());
        assert!(split_cursor(None).expect("absent is fine") == (None, None));
    }

    /// The epoch conversion is exact, including a leap year.
    #[test]
    fn seconds_become_a_timestamp_postgres_can_cast() {
        assert_eq!(epoch(0), "1970-01-01T00:00:00Z");
        assert_eq!(epoch(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(epoch(1_700_000_000), "2023-11-14T22:13:20Z");
    }
}
