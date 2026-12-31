//! The asset pipeline's two routes (0045): bytes in, bytes back.
//!
//! # The shape of an upload
//!
//! `POST /files/:id/assets` takes the **raw image body** with its
//! `content-type` header, not multipart. Every caller we have (the desktop's
//! `ureq`, an agent harness, `curl`) can send a body with a header, and a
//! multipart parser in a Worker would be code whose only job is undoing an
//! envelope nobody needed. The reply is `{ "name", "size" }`, where `name` is
//! the content-addressed string the document's `bg-[url(assets/<name>)]`
//! class carries: 201 when the bytes are new, 200 when they were already
//! here, which is dedupe working.
//!
//! # Where the bytes go
//!
//! R2 (`0007-cloudflare.md`), under `<owner id>/<name>`: the workspace id,
//! or the user id for a personal space. Namespacing by owner rather than by
//! file is what lets the same logo appear in fifty files and exist once; the
//! file id in the URL is the thing that *authorizes*, exactly as it does for
//! the document socket. The row in Postgres (`store::record_asset`) is what
//! says the owner has the bytes; it is written **before** the R2 put, so a
//! crash between the two leaves a row whose object the next identical upload
//! heals, rather than unaccounted bytes nobody owns.
//!
//! # Serving
//!
//! `GET /files/:id/assets/:name` authenticates exactly like every file route,
//! resolves the row (which is also the ownership check, one statement), and
//! streams the object back with its stored content type. The name is
//! content-addressed, so the body behind it can never change, which is what
//! makes the long immutable cache header true rather than optimistic.

use crate::access::Route;
use crate::routes::{error_response, owner_of, query, ready};
use worker::{Request, Response, Result, RouteContext};

/// The upload cap: 10 MiB.
///
/// Big enough for a 2x screenshot of a 5K display, small enough that a
/// misdirected video upload is refused instead of stored. Stated in the
/// refusal, so the caller learns the rule rather than the symptom.
pub(crate) const MAX_BYTES: usize = 10 * 1024 * 1024;

/// `POST /files/:id/assets`: hash, record, store.
pub(crate) async fn upload(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::UploadAsset).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    // The type gate runs before the body is read: refusing a 200 MB video
    // after buffering it would be paying for the thing being refused.
    let content_type = req
        .headers()
        .get("content-type")
        .ok()
        .flatten()
        .unwrap_or_default();
    if doc::assets::extension_for(&content_type).is_none() {
        return Ok(error_response(
            415,
            "send the image bytes with a content-type of image/png, image/jpeg, \
             image/gif, image/webp or image/svg+xml",
        ));
    }

    let bytes = req.bytes().await?;
    if bytes.is_empty() {
        return Ok(error_response(400, "an empty body is not an image"));
    }
    if bytes.len() > MAX_BYTES {
        return Ok(error_response(
            413,
            "images are capped at 10 MB; export something smaller",
        ));
    }

    // Checked against the subset's grammar by construction: the hash is hex
    // and the extension came off the accepted list.
    let name = doc::assets::name_for(&bytes, &content_type)
        .expect("the type gate above only passes types that mint a name");
    let size = bytes.len() as u64;

    // One statement: the file check is a predicate inside the insert, and a
    // repeat of the same bytes is a no-op that reads the row back (D-091).
    let owner = owner_of(&authed);
    let key = object_key(&owner, &name);
    let (target, stored_name, stored_type) = (id.clone(), name.clone(), content_type.clone());
    let recorded = query(&ctx, |client| async move {
        store::record_asset(&client, &target, &owner, &stored_name, &stored_type, size).await
    })
    .await;
    let created = match recorded {
        Ok((_, created)) => created,
        Err(response) => return Ok(response),
    };

    store_bytes(&ctx.env, &key, &content_type, bytes, created).await?;

    Response::from_json(&serde_json::json!({ "name": name, "size": size }))
        .map(|r| r.with_status(if created { 201 } else { 200 }))
}

/// Put the object unless it is already there.
///
/// Written when it is missing, not only when the row is new: a crash after
/// the row insert and before this put leaves a row whose object the next
/// identical upload fills in. Shared by the HTTP route and the MCP
/// transport, so the two cannot differ about what an upload stores.
pub(crate) async fn store_bytes(
    env: &worker::Env,
    key: &str,
    content_type: &str,
    bytes: Vec<u8>,
    created: bool,
) -> Result<()> {
    let bucket = env.bucket("FRESH_ASSETS")?;
    if created || bucket.head(key).await?.is_none() {
        bucket
            .put(key, bytes)
            .http_metadata(worker::HttpMetadata {
                content_type: Some(content_type.to_owned()),
                ..worker::HttpMetadata::default()
            })
            .execute()
            .await?;
    }
    Ok(())
}

/// `GET /files/:id/assets/:name`: the bytes back, with their stored type.
pub(crate) async fn serve(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::GetAsset).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let (Some(id), Some(name)) = (ctx.param("id"), ctx.param("name")) else {
        return Ok(error_response(400, "missing file id or asset name"));
    };

    // A name this pipeline could not have minted is refused before anything
    // is looked up. `is_name` admits only hex and a known extension, so a
    // traversal or a probe cannot even reach the bucket.
    if !doc::assets::is_name(name) {
        return Ok(error_response(404, "not found"));
    }

    // One statement: the join is the ownership check (D-091).
    let owner = owner_of(&authed);
    let (target, wanted) = (id.clone(), name.clone());
    let asset = match query(&ctx, |client| async move {
        store::get_asset(&client, &target, &owner, &wanted).await
    })
    .await
    {
        Ok(asset) => asset,
        Err(response) => return Ok(response),
    };

    let key = object_key(&asset.owner, &asset.name);
    let found = ctx.env.bucket("FRESH_ASSETS")?.get(&key).execute().await?;
    let Some(object) = found else {
        // A row without its object: the gap upload heals on retry, seen from
        // the read side. Named in the log because it should be rare.
        worker::console_error!("asset row without an object: {key}");
        return Ok(error_response(404, "not found"));
    };
    let Some(body) = object.body() else {
        return Ok(error_response(404, "not found"));
    };

    let bytes = body.bytes().await?;
    Response::from_bytes(bytes).map(|r| {
        let mut r = r;
        let headers = r.headers_mut();
        let _ = headers.set("content-type", &asset.content_type);
        // Content-addressed, so the body behind this URL can never change.
        // Private: the route is authenticated, and a shared cache must not
        // serve one caller's asset to another's request.
        let _ = headers.set("cache-control", "private, max-age=31536000, immutable");
        r
    })
}

/// Where an owner's asset lives in the bucket.
///
/// By owner, not by file: the same image placed in fifty files is one object.
/// The two id kinds cannot collide (one names an organization, the other a
/// user), so the key needs no shape prefix.
pub(crate) fn object_key(owner: &store::Owner, name: &str) -> String {
    let scope = owner
        .workspace_id()
        .or_else(|| owner.owner_id())
        .unwrap_or_default();
    format!("{scope}/{name}")
}
