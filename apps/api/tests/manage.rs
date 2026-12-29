//! What the dashboard does to a file and a project (D-088), against the real
//! stack.
//!
//! Split from `live.rs` at the 800-line cap. The seam is a real one: `live.rs`
//! is about landing and reading, and this is about changing.
//!
//! Every one of these routes returned 500 in production while the suite was
//! green, because a Hyperdrive connection serves exactly one query and each of
//! them read a row before writing it (D-091). **These tests cannot reproduce
//! that** — the local stack has no Hyperdrive, which is precisely why those
//! routes shipped broken behind a green suite, so `cargo xtask check` guards
//! it instead. What they cover is the half a guard cannot: that each route
//! does the right thing to the right rows, and refuses somebody else's.

mod support;

use serde_json::json;
use support::{API, Call, account, fresh_id};

#[test]
fn a_file_can_be_renamed_and_keeps_its_document() {
    let person = account("rename-file");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Before" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();
    let document = made.json()["documentId"].clone();

    let renamed = Call::patch(API, format!("/files/{id}"))
        .bearer(&person.token)
        .json(&json!({ "name": "After" }))
        .send();
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(renamed.json()["name"], json!("After"));
    // **The document id must not move.** It names the Durable Object; a rename
    // that changed it would strand every edit already in the file.
    assert_eq!(renamed.json()["documentId"], document);
}

#[test]
fn a_nameless_rename_is_refused_rather_than_stored() {
    let person = account("rename-empty");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Keeps its name" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();

    for body in [json!({}), json!({ "name": "" }), json!({ "name": "   " })] {
        let refused = Call::patch(API, format!("/files/{id}"))
            .bearer(&person.token)
            .json(&body)
            .send();
        assert_eq!(refused.status, 400, "{}", refused.body);
    }

    let still = Call::get(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(still.json()["name"], json!("Keeps its name"));
}

#[test]
fn a_file_moves_between_projects_and_back_out_of_all_of_them() {
    let person = account("move-file");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Product" }))
        .send();
    let project_id = project.json()["id"].as_str().expect("an id").to_owned();

    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Wanderer" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();
    assert_eq!(made.json()["folderId"], json!(null), "loose to begin with");

    let moved = Call::post(API, format!("/files/{id}/move"))
        .bearer(&person.token)
        .json(&json!({ "folderId": project_id }))
        .send();
    assert_eq!(moved.status, 200, "{}", moved.body);
    assert_eq!(moved.json()["folderId"], json!(project_id));

    // Out of every project is a real destination, not a missing argument.
    let out = Call::post(API, format!("/files/{id}/move"))
        .bearer(&person.token)
        .json(&json!({ "folderId": null }))
        .send();
    assert_eq!(out.status, 200, "{}", out.body);
    assert_eq!(out.json()["folderId"], json!(null));
}

#[test]
fn deleting_a_file_puts_it_in_the_archive_and_restoring_brings_it_back() {
    let person = account("archive-file");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Second thoughts" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();

    let deleted = Call::delete(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(deleted.status, 200, "{}", deleted.body);

    // Gone from the list, present in the trash — the two must agree.
    let listed = Call::get(API, "/files").bearer(&person.token).send();
    assert!(
        !listed.body.contains("Second thoughts"),
        "a deleted file is still in /files: {}",
        listed.body
    );
    let archived = Call::get(API, "/archive").bearer(&person.token).send();
    assert_eq!(archived.status, 200, "{}", archived.body);
    assert!(
        archived.body.contains("Second thoughts"),
        "{}",
        archived.body
    );

    let restored = Call::post(API, format!("/files/{id}/restore"))
        .bearer(&person.token)
        .send();
    assert_eq!(restored.status, 200, "{}", restored.body);
    let back = Call::get(API, "/files").bearer(&person.token).send();
    assert!(back.body.contains("Second thoughts"), "{}", back.body);
}

#[test]
fn search_matches_part_of_a_name_and_ignores_the_rest() {
    let person = account("search");
    for name in ["Inventive quartz", "Unique zenith", "Checkout flow"] {
        Call::post(API, "/files")
            .bearer(&person.token)
            .json(&json!({ "name": name }))
            .send();
    }

    let found = Call::get(API, "/files?q=quar").bearer(&person.token).send();
    assert_eq!(found.status, 200, "{}", found.body);
    let files = found.json()["files"].as_array().expect("files").clone();
    assert_eq!(files.len(), 1, "{}", found.body);
    assert_eq!(files[0]["name"], json!("Inventive quartz"));

    // A wildcard in the term is a character, not a wildcard.
    let literal = Call::get(API, "/files?q=%25").bearer(&person.token).send();
    assert_eq!(
        literal.json()["files"].as_array().expect("files").len(),
        0,
        "`%` matched everything: {}",
        literal.body
    );
}

#[test]
fn deleting_a_project_keeps_the_files_that_were_in_it() {
    // The surprising half, and the reason it is one statement: a person
    // tidying their sidebar has not asked to lose the work inside it.
    let person = account("delete-project");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Spring campaign" }))
        .send();
    let project_id = project.json()["id"].as_str().expect("an id").to_owned();

    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Survivor", "folderId": project_id }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    let file_id = made.json()["id"].as_str().expect("an id").to_owned();

    let deleted = Call::delete(API, format!("/folders/{project_id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(deleted.status, 200, "{}", deleted.body);
    assert_eq!(deleted.json()["filesKept"], json!(true));

    let file = Call::get(API, format!("/files/{file_id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(file.status, 200, "the file was destroyed with its project");
    assert_eq!(file.json()["folderId"], json!(null), "it should be unfiled");

    let projects = Call::get(API, "/folders").bearer(&person.token).send();
    assert!(
        !projects.body.contains("Spring campaign"),
        "the project is still listed: {}",
        projects.body
    );
}

#[test]
fn a_project_can_be_renamed() {
    let person = account("rename-project");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Untitled folder" }))
        .send();
    let id = project.json()["id"].as_str().expect("an id").to_owned();

    let renamed = Call::patch(API, format!("/folders/{id}"))
        .bearer(&person.token)
        .json(&json!({ "name": "Marketing" }))
        .send();
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(renamed.json()["name"], json!("Marketing"));
}

#[test]
fn none_of_it_reaches_somebody_else_s_workspace() {
    // The assertion that matters most. Every route above re-checks ownership,
    // and a 404 rather than a 403 is deliberate: telling an unauthorized
    // caller that a file *exists* turns an id guess into a confirmation.
    let alice = account("owner-alice");
    let bob = account("stranger-bob");

    let hers = Call::post(API, "/files")
        .bearer(&alice.token)
        .json(&json!({ "name": "Hers alone" }))
        .send();
    let file = hers.json()["id"].as_str().expect("an id").to_owned();
    let project = Call::post(API, "/folders")
        .bearer(&alice.token)
        .json(&json!({ "name": "Hers too" }))
        .send();
    let project = project.json()["id"].as_str().expect("an id").to_owned();

    let attempts = [
        Call::patch(API, format!("/files/{file}"))
            .bearer(&bob.token)
            .json(&json!({ "name": "Mine now" })),
        Call::post(API, format!("/files/{file}/move"))
            .bearer(&bob.token)
            .json(&json!({ "folderId": null })),
        Call::delete(API, format!("/files/{file}")).bearer(&bob.token),
        Call::post(API, format!("/files/{file}/restore")).bearer(&bob.token),
        Call::patch(API, format!("/folders/{project}"))
            .bearer(&bob.token)
            .json(&json!({ "name": "Mine now" })),
        Call::delete(API, format!("/folders/{project}")).bearer(&bob.token),
    ];
    for attempt in attempts {
        let refused = attempt.send();
        assert_eq!(
            refused.status, 404,
            "a stranger got through: {}",
            refused.body
        );
    }

    // And nothing moved.
    let still = Call::get(API, format!("/files/{file}"))
        .bearer(&alice.token)
        .send();
    assert_eq!(still.json()["name"], json!("Hers alone"));
}

/// **A create with the client's own id is idempotent** (D-093).
///
/// The desktop mints the id so a new file is on screen before the request is
/// sent. That only works if sending it twice — a retry, a flaky network, a
/// queue drained after a reconnect — gives back the same row rather than a
/// second file with the same name.
#[test]
fn creating_with_the_same_id_twice_makes_one_file() {
    let person = account("idempotent-file");
    let id = &fresh_id("file");
    let id = id.as_str();

    let first = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "id": id, "name": "Only once" }))
        .send();
    assert_eq!(first.status, 201);
    assert_eq!(
        first.json()["id"].as_str(),
        Some(id),
        "our id, not a new one"
    );
    let document = first.json()["documentId"].clone();

    let again = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "id": id, "name": "Only once" }))
        .send();
    assert_eq!(again.json()["id"].as_str(), Some(id));
    assert_eq!(
        again.json()["documentId"],
        document,
        "the same row, so the document it opens is the same one"
    );

    let listed = Call::get(API, "/files").bearer(&person.token).send();
    let body = listed.json();
    let mine = body["files"]
        .as_array()
        .expect("files")
        .iter()
        .filter(|f| f["id"].as_str() == Some(id))
        .count();
    assert_eq!(mine, 1, "one row, not two");
}

/// The same for a project.
#[test]
fn creating_a_project_with_the_same_id_twice_makes_one_project() {
    let person = account("idempotent-folder");
    let id = &fresh_id("fold");
    let id = id.as_str();

    for _ in 0..2 {
        let made = Call::post(API, "/folders")
            .bearer(&person.token)
            .json(&json!({ "id": id, "name": "Only once" }))
            .send();
        assert_eq!(made.json()["id"].as_str(), Some(id));
    }

    let listed = Call::get(API, "/folders").bearer(&person.token).send();
    let body = listed.json();
    let mine = body["folders"]
        .as_array()
        .expect("folders")
        .iter()
        .filter(|f| f["id"].as_str() == Some(id))
        .count();
    assert_eq!(mine, 1, "one row, not two");
}

/// **Somebody else's id is not yours to take.** A client that minted an id
/// which happens to exist in another workspace must not be handed that row —
/// it is the same 404 every other cross-workspace read gives.
#[test]
fn a_clients_id_cannot_reach_another_workspace_s_row() {
    let owner = account("id-owner");
    let stranger = account("id-stranger");
    let id = &fresh_id("file");
    let id = id.as_str();

    let made = Call::post(API, "/files")
        .bearer(&owner.token)
        .json(&json!({ "id": id, "name": "Mine" }))
        .send();
    assert_eq!(made.status, 201);

    let stolen = Call::post(API, "/files")
        .bearer(&stranger.token)
        .json(&json!({ "id": id, "name": "Not yours" }))
        .send();
    assert_eq!(stolen.status, 404, "not the owner's row, and not a new one");
}
