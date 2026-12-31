//! The product tables: files, folders, share links, comments.
//!
//! `apps/api` owns every table here and its own migrations. It reads the
//! membership tables to authorize and **writes none of them** — two writers to
//! one database collide the first time nobody is watching, and the collision
//! is silent. `cargo xtask check` fails the build if a write against an auth
//! table appears in this crate.
//!
//! Deliberately free of `worker`, so the SQL is tested against real Postgres
//! natively rather than through a Worker. The caller supplies a connected
//! client; this crate never opens one.

#![forbid(unsafe_code)]

mod asset;
mod comment;
mod file;
mod folder;
mod page;
mod share;
mod sql;

pub use asset::{Asset, get_asset, record_asset};
pub use comment::{Comment, create_comment, list_comments, resolve_comment};
pub use file::{
    File, Owner, create_file, delete_file, get_file, get_file_including_deleted,
    list_deleted_files, list_files, move_file, rename_file, restore_file, search_files,
    start_workspace,
};
pub use folder::{
    Folder, create_folder, delete_folder, folder_belongs_to, get_folder, list_folders,
    rename_folder,
};
pub use page::{FilePage, Paged, page_files};
pub use share::{
    ShareLink, create_share_link, resolve_share_link, resolve_share_target, revoke_share_link,
    update_share_link,
};

/// Anything that can go wrong talking to the database, plus the two product
/// outcomes that are not errors in Postgres's eyes but are in ours.
#[derive(Debug)]
pub enum StoreError {
    /// No row, or a row the caller may not see. **Deliberately one variant**:
    /// distinguishing them tells an unauthorized caller that a file exists,
    /// which is the one bit of information they should not get.
    NotFound,
    /// The move or the write would place a row somewhere its owner forbids.
    Forbidden,
    /// An argument the caller supplied cannot be read — today only a page
    /// cursor. **Refused rather than ignored**: a cursor silently treated as
    /// "start again" sends a caller round the same first page forever, which
    /// presents as a working loop rather than as an error.
    Invalid(&'static str),
    Database(tokio_postgres::Error),
}

impl From<tokio_postgres::Error> for StoreError {
    fn from(err: tokio_postgres::Error) -> Self {
        Self::Database(err)
    }
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotFound => write!(f, "not found"),
            Self::Forbidden => write!(f, "not allowed"),
            Self::Invalid(what) => write!(f, "`{what}` cannot be read"),
            Self::Database(e) => write!(f, "database: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

pub type Result<T> = core::result::Result<T, StoreError>;
