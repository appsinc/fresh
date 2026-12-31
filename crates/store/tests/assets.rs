//! The asset table, against real Postgres (0045).
//!
//! Dedupe is the thing under test: the same content-addressed name recorded
//! twice must be one row, reported as "already there" rather than as an
//! error, because the route above this turns that into "same bytes, same R2
//! object, nothing to write".

mod support;

use store::{Owner, StoreError, create_file, delete_file, get_asset, record_asset};
use support::{TestDb, uuid};

/// A workspace with one file in it, which every asset needs to hang from.
async fn seeded(db: &TestDb) -> (Owner, String) {
    let (org, user) = db.seed_workspace().await;
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Checkout flow",
        None,
    )
    .await
    .expect("create file");
    (Owner::Workspace(org), file)
}

const NAME: &str = "0123456789abcdef0123456789abcdef.png";

#[tokio::test]
async fn the_same_bytes_twice_are_one_row() {
    let db = TestDb::new("asset_dedupe").await;
    let (owner, file) = seeded(&db).await;

    let (first, created) = record_asset(&db.client, &file, &owner, NAME, "image/png", 8)
        .await
        .expect("record");
    assert!(created, "the first upload makes the row");
    assert_eq!(first.name, NAME);
    assert_eq!(first.owner, owner);
    assert_eq!(first.content_type, "image/png");
    assert_eq!(first.byte_size, 8);

    let (second, created) = record_asset(&db.client, &file, &owner, NAME, "image/png", 8)
        .await
        .expect("record again");
    assert!(!created, "the second upload is a no-op, not an error");
    assert_eq!(second, first, "and it reads back as the same row");

    let fetched = get_asset(&db.client, &file, &owner, NAME)
        .await
        .expect("get");
    assert_eq!(fetched, first);

    db.drop().await;
}

#[tokio::test]
async fn a_file_that_is_not_yours_records_nothing() {
    let db = TestDb::new("asset_foreign").await;
    let (_, their_file) = seeded(&db).await;
    let (mine, _) = seeded(&db).await;

    // Their file, my token: the predicate inside the insert refuses, and the
    // answer is the same NotFound every other read gives.
    let refused = record_asset(&db.client, &their_file, &mine, NAME, "image/png", 8).await;
    assert!(matches!(refused, Err(StoreError::NotFound)), "{refused:?}");

    // A file that does not exist at all is the same answer.
    let absent = record_asset(&db.client, "no-such-file", &mine, NAME, "image/png", 8).await;
    assert!(matches!(absent, Err(StoreError::NotFound)), "{absent:?}");

    db.drop().await;
}

#[tokio::test]
async fn serving_is_scoped_to_the_owner_and_the_live_file() {
    let db = TestDb::new("asset_scope").await;
    let (owner, file) = seeded(&db).await;
    let (stranger, strangers_file) = seeded(&db).await;

    record_asset(&db.client, &file, &owner, NAME, "image/png", 8)
        .await
        .expect("record");

    // A name the owner never uploaded.
    let missing = get_asset(
        &db.client,
        &file,
        &owner,
        "ffffffffffffffffffffffffffffffff.png",
    )
    .await;
    assert!(matches!(missing, Err(StoreError::NotFound)), "{missing:?}");

    // Another workspace cannot read it through its own file: the join
    // requires the asset and the file to share an owner.
    let foreign = get_asset(&db.client, &strangers_file, &stranger, NAME).await;
    assert!(matches!(foreign, Err(StoreError::NotFound)), "{foreign:?}");

    // A trashed file stops authorizing reads under its id.
    delete_file(&db.client, &file, &owner).await.expect("trash");
    let trashed = get_asset(&db.client, &file, &owner, NAME).await;
    assert!(matches!(trashed, Err(StoreError::NotFound)), "{trashed:?}");

    db.drop().await;
}

#[tokio::test]
async fn a_personal_space_records_and_reads_its_own() {
    let db = TestDb::new("asset_personal").await;
    let (_, user) = db.seed_workspace().await;
    let owner = Owner::Personal(user.clone());
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &owner,
        &user,
        "Personal file",
        None,
    )
    .await
    .expect("create file");

    let (asset, created) = record_asset(&db.client, &file, &owner, NAME, "image/png", 3)
        .await
        .expect("record");
    assert!(created);
    assert_eq!(asset.owner, owner);

    let fetched = get_asset(&db.client, &file, &owner, NAME)
        .await
        .expect("get");
    assert_eq!(fetched, asset);

    db.drop().await;
}
