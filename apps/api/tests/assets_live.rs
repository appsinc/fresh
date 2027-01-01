//! The asset pipeline against the real stack (0045).
//!
//! Real Postgres holds the rows, `wrangler dev` simulates a real R2 bucket,
//! and the tokens come from the real `apps/auth`. The round trip is the
//! point: the bytes that go up are byte-compared with the bytes that come
//! back, because a lossy path through the pipeline draws as a broken image
//! and fails no JSON assertion.

mod support;

use serde_json::json;
use support::{API, Call, account};

/// Bytes that are unmistakably binary: a PNG signature, a zero, a 0xFF, and
/// a tail that counts, so truncation or re-encoding cannot slip through.
fn image_bytes(seed: u8) -> Vec<u8> {
    let mut bytes = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0xFF, seed,
    ];
    bytes.extend((0..64u16).map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed)));
    bytes
}

/// A signed-in person with one file to hang assets from.
fn person_with_file(label: &str) -> (support::Account, String) {
    let person = account(label);
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Asset fixture" }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.json()["id"].as_str().expect("an id").to_owned();
    (person, id)
}

#[test]
fn an_upload_round_trips_byte_for_byte() {
    let (person, file) = person_with_file("asset-roundtrip");
    let bytes = image_bytes(1);

    let uploaded = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", bytes.clone())
        .send();
    assert_eq!(uploaded.status, 201, "{}", uploaded.body);
    let name = uploaded.json()["name"].as_str().expect("a name").to_owned();
    assert_eq!(
        uploaded.json()["size"],
        json!(bytes.len()),
        "{}",
        uploaded.body
    );
    // The name is the contract the document carries: 32 hex, dot, extension.
    let (hash, ext) = name.split_once('.').expect("hash.ext");
    assert_eq!(hash.len(), 32, "{name}");
    assert_eq!(ext, "png", "{name}");

    let served = Call::get(API, format!("/files/{file}/assets/{name}"))
        .bearer(&person.token)
        .send();
    assert_eq!(served.status, 200, "{}", served.body);
    assert_eq!(served.bytes, bytes, "the bytes must come back unchanged");
    assert_eq!(served.header("content-type"), Some("image/png"));
    // Content-addressed, so the client may cache it forever.
    assert!(
        served
            .header("cache-control")
            .is_some_and(|c| c.contains("immutable")),
        "{:?}",
        served.header("cache-control"),
    );
}

#[test]
fn the_same_bytes_twice_are_one_name_and_one_object() {
    let (person, file) = person_with_file("asset-dedupe");
    let bytes = image_bytes(2);

    let first = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", bytes.clone())
        .send();
    assert_eq!(first.status, 201, "{}", first.body);

    // 200, not 201: the server recognised the bytes and wrote nothing new.
    // Same key, so by construction the bucket holds one object.
    let second = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", bytes.clone())
        .send();
    assert_eq!(second.status, 200, "{}", second.body);
    assert_eq!(first.json()["name"], second.json()["name"]);
    assert_eq!(first.json()["size"], second.json()["size"]);
}

#[test]
fn an_upload_without_a_token_or_against_anothers_file_is_refused() {
    let (_, file) = person_with_file("asset-victim");
    let stranger = account("asset-stranger");

    let anonymous = Call::post(API, format!("/files/{file}/assets"))
        .raw("image/png", image_bytes(3))
        .send();
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);

    // A valid token for a different person: the same 404 every file route
    // gives, so the file's existence is not confirmed.
    let foreign = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&stranger.token)
        .raw("image/png", image_bytes(3))
        .send();
    assert_eq!(foreign.status, 404, "{}", foreign.body);
}

#[test]
fn serving_is_scoped_to_the_owner_and_to_real_names() {
    let (person, file) = person_with_file("asset-serve-scope");
    let stranger = account("asset-reader");
    let bytes = image_bytes(4);

    let uploaded = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", bytes)
        .send();
    let name = uploaded.json()["name"].as_str().expect("a name").to_owned();

    let anonymous = Call::get(API, format!("/files/{file}/assets/{name}")).send();
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);

    let foreign = Call::get(API, format!("/files/{file}/assets/{name}"))
        .bearer(&stranger.token)
        .send();
    assert_eq!(foreign.status, 404, "{}", foreign.body);

    // A name the pipeline could not have minted is refused before any lookup.
    let probe = Call::get(API, format!("/files/{file}/assets/payload.exe"))
        .bearer(&person.token)
        .send();
    assert_eq!(probe.status, 404, "{}", probe.body);
}

/// D-020's other transport: an agent uploads over remote MCP, and the same
/// serve route hands the bytes back. This is the Worker's `store_asset`
/// carry-out running against real Postgres and the simulated R2 bucket.
#[test]
fn an_agent_uploads_over_mcp_and_the_route_serves_it_back() {
    let (person, file) = person_with_file("asset-mcp");
    let bytes = image_bytes(6);
    let payload = base64(&bytes);

    let reply = Call::post(API, "/mcp")
        .bearer(&person.token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "upload_asset",
                "arguments": { "file": file, "data": payload, "contentType": "image/png" },
            },
        }))
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    let result = &reply.json()["result"]["structuredContent"];
    let name = result["name"].as_str().expect("a name").to_owned();
    assert_eq!(result["size"], json!(bytes.len()), "{}", reply.body);

    let served = Call::get(API, format!("/files/{file}/assets/{name}"))
        .bearer(&person.token)
        .send();
    assert_eq!(served.status, 200, "{}", served.body);
    assert_eq!(served.bytes, bytes, "the agent's bytes, back byte for byte");

    // And the HTTP route recognises them as already uploaded: one object.
    let again = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", bytes)
        .send();
    assert_eq!(again.status, 200, "{}", again.body);
    assert_eq!(again.json()["name"], json!(name));
}

/// Standard base64 with padding, by hand: the test client has no dependency
/// tree, and twelve lines keep it that way.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn the_cap_and_the_type_gate_refuse_with_the_rule() {
    let (person, file) = person_with_file("asset-caps");

    // One byte over 10 MiB. The refusal names the cap, so the caller learns
    // the rule rather than the symptom.
    let oversized = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", vec![0u8; 10 * 1024 * 1024 + 1])
        .send();
    assert_eq!(oversized.status, 413, "{}", oversized.body);
    assert!(oversized.body.contains("10 MB"), "{}", oversized.body);

    // A type off the list is refused before the body matters.
    let wrong_type = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("video/mp4", image_bytes(5))
        .send();
    assert_eq!(wrong_type.status, 415, "{}", wrong_type.body);
    assert!(wrong_type.body.contains("image/png"), "{}", wrong_type.body);

    // And an empty body is not an image.
    let empty = Call::post(API, format!("/files/{file}/assets"))
        .bearer(&person.token)
        .raw("image/png", Vec::new())
        .send();
    assert_eq!(empty.status, 400, "{}", empty.body);
}
