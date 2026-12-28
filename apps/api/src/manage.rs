//! Renaming, deleting, restoring — what the dashboard does to a file and a
//! project (D-088).
//!
//! Split from [`crate::routes`] at the 800-line cap, and the seam is a real
//! one: everything here changes or removes something that already exists,
//! where `routes` is mostly about creating and reading. Every handler takes
//! the same three steps through [`crate::routes::ready`] and re-checks that
//! the row belongs to the caller's workspace before touching it — the role
//! check says "this caller may rename files", never "may rename *this* file".
//!
//! **A wrong owner is a 404, never a 403.** Telling an unauthorized caller
//! that a file exists turns an id guess into a confirmation, so the two
//! outcomes are deliberately indistinguishable from outside.

use crate::access::Route;
use crate::routes::{conn, error_response, file_json, owner_of, ready, store_error};
use store::StoreError;
use worker::{Request, Response, Result, RouteContext};

/// The longest a name may be.
///
/// Not a schema constraint — `TEXT` has no length — but a rail is 240px wide
/// and a person pasting a paragraph into a rename field has made a mistake we
/// can decline politely rather than store.
const NAME_LIMIT: usize = 120;

/// A name from a request body, or the words to refuse it with.
///
/// **Returns a message, not a `Response`.** Building a `worker::Response` calls
/// into web-sys, which panics on a non-wasm target — so a version of this that
/// returned one could not be unit-tested at all, and the two tests that cover
/// the refusals would fail on the test runner rather than on a bug. The caller
/// turns the message into a 400.
///
/// Trimmed, because trailing whitespace in a filename is invisible and makes
/// two files look identical in a list.
fn clean_name(body: &serde_json::Value) -> std::result::Result<String, &'static str> {
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if name.is_empty() {
        return Err("a name is required");
    }
    if name.chars().count() > NAME_LIMIT {
        return Err("that name is too long to show anywhere it would need to fit");
    }
    Ok(name.to_owned())
}

fn folder_json(folder: &store::Folder) -> serde_json::Value {
    serde_json::json!({
        "id": folder.id,
        "name": folder.name,
        "parentId": folder.parent_id,
        "workspace": folder.owner.workspace_id(),
        "owner": folder.owner.owner_id(),
    })
}

/// `PATCH /files/:id` — rename.
///
/// The document id does not change, so nothing that is open is stranded and
/// no socket has to reconnect.
pub(crate) async fn rename_file(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::RenameFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };
    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let name = match clean_name(&body) {
        Ok(name) => name,
        Err(message) => return Ok(error_response(400, message)),
    };

    match store::get_file(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => {
            // A second query needs a second connection (D-090).
            let client = match conn(&ctx).await {
                Ok(c) => c,
                Err(response) => return Ok(response),
            };
            match store::rename_file(&client, id, &name).await {
                Ok(file) => Response::from_json(&file_json(&file)),
                Err(e) => Ok(store_error(&e)),
            }
        }
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            Ok(error_response(404, "not found"))
        }
        Err(e) => Ok(store_error(&e)),
    }
}

/// `POST /files/:id/restore` — out of the trash.
///
/// Reads the row **including deleted** to check the owner, which `get_file`
/// deliberately will not do: the one caller allowed to look at a deleted row
/// is the one about to bring it back, and it still has to own it.
pub(crate) async fn restore_file(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::RestoreFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    match store::get_file_including_deleted(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => {
            let client = match conn(&ctx).await {
                Ok(c) => c,
                Err(response) => return Ok(response),
            };
            match store::restore_file(&client, id).await {
                Ok(file) => Response::from_json(&file_json(&file)),
                // Already restored: not an error worth a 404, because the
                // caller's intent — "this file should be in my workspace" —
                // is satisfied. Idempotent on purpose; two clicks on a slow
                // network is the common case, not a bug report.
                Err(StoreError::NotFound) => Response::from_json(&file_json(&file)),
                Err(e) => Ok(store_error(&e)),
            }
        }
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            Ok(error_response(404, "not found"))
        }
        Err(e) => Ok(store_error(&e)),
    }
}

/// `GET /archive` — what is in the trash.
///
/// Its own path rather than `GET /files?deleted=true`: a flag that flips a
/// list between two disjoint sets is a second endpoint wearing the first
/// one's name, and `/files/:id` would have swallowed `/files/deleted`.
pub(crate) async fn archive(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::ListArchive).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };

    match store::list_deleted_files(&client, &owner_of(&authed)).await {
        Ok(files) => Response::from_json(&serde_json::json!({
            "files": files.iter().map(file_json).collect::<Vec<_>>(),
        })),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `PATCH /folders/:id` — rename a project.
pub(crate) async fn rename_folder(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::RenameFolder).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing project id"));
    };
    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let name = match clean_name(&body) {
        Ok(name) => name,
        Err(message) => return Ok(error_response(400, message)),
    };

    // `folder_belongs_to` is the same check `POST /files` makes before filing
    // a new file, so a project from another workspace is a 404 here for the
    // same reason it is there.
    if let Err(e) = store::folder_belongs_to(&client, id, &owner_of(&authed)).await {
        return Ok(store_error(&e));
    }
    let client = match conn(&ctx).await {
        Ok(c) => c,
        Err(response) => return Ok(response),
    };
    match store::rename_folder(&client, id, &name).await {
        Ok(folder) => Response::from_json(&folder_json(&folder)),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `DELETE /folders/:id` — delete a project. **The files in it survive.**
///
/// They land in *All files* with no project. A person tidying their sidebar
/// has not asked to lose the work inside it, and reading that click as
/// "delete six files" is how a tool loses trust it does not get back.
pub(crate) async fn delete_folder(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::DeleteFolder).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing project id"));
    };

    // No ownership query before this one: the check lives inside the statement
    // (D-090), which is both the only way to stay on one connection and the
    // only way the check and the write cannot be separated.
    match store::delete_folder(&client, id, &owner_of(&authed)).await {
        Ok(()) => Response::from_json(&serde_json::json!({
            "deleted": id,
            // Said out loud because it is the surprising half, and a client
            // that redraws on this answer should not have to guess.
            "filesKept": true,
        })),
        Err(e) => Ok(store_error(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::clean_name;

    fn body(name: &str) -> serde_json::Value {
        serde_json::json!({ "name": name })
    }

    /// Trailing whitespace is invisible in a list, so two files named
    /// `Home` and `Home ` would be indistinguishable on screen.
    #[test]
    fn a_name_is_trimmed() {
        assert_eq!(clean_name(&body("  Home  ")).ok(), Some("Home".to_owned()));
    }

    /// Empty, whitespace-only, and absent are the same mistake.
    #[test]
    fn a_name_that_is_not_there_is_refused() {
        assert!(clean_name(&body("")).is_err());
        assert!(clean_name(&body("   ")).is_err());
        assert!(clean_name(&serde_json::Value::Null).is_err());
        assert!(clean_name(&serde_json::json!({})).is_err());
    }

    /// Counted in characters, not bytes: 120 emoji is a long name and 120
    /// bytes of emoji is 30 characters, which is not.
    #[test]
    fn a_name_too_long_to_draw_is_refused_by_characters() {
        assert!(clean_name(&body(&"a".repeat(120))).is_ok());
        assert!(clean_name(&body(&"a".repeat(121))).is_err());
        assert!(clean_name(&body(&"é".repeat(120))).is_ok());
    }
}
