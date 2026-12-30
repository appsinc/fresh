//! The product tables, against real Postgres.
//!
//! Nothing here is mocked. The constraints are half of what is being tested —
//! a file that belongs to both a workspace and a person, or to neither, is a
//! file nobody can authorize, and the database is where that is made
//! impossible rather than merely unlikely.

mod support;

use store::{
    Owner, StoreError, create_comment, create_file, create_folder, create_share_link, delete_file,
    folder_belongs_to, get_file, list_comments, list_files, list_folders, move_file, rename_file,
    resolve_comment, resolve_share_link, restore_file, revoke_share_link,
};
use support::{TestDb, uuid};

#[tokio::test]
async fn a_file_round_trips_through_the_workspace_it_belongs_to() {
    let db = TestDb::new("roundtrip").await;
    let (org, user) = db.seed_workspace().await;

    let id = uuid();
    let doc = uuid();
    let created = create_file(
        &db.client,
        &id,
        &doc,
        &Owner::Workspace(org.clone()),
        &user,
        "Checkout flow",
        None,
    )
    .await
    .expect("create");

    assert_eq!(created.name, "Checkout flow");
    assert_eq!(created.owner, Owner::Workspace(org.clone()));
    assert_eq!(created.document_id, doc);
    assert!(!created.deleted);

    let fetched = get_file(&db.client, &id).await.expect("get");
    assert_eq!(fetched, created);

    db.drop().await;
}

#[tokio::test]
async fn a_file_cannot_belong_to_both_a_workspace_and_a_person() {
    let db = TestDb::new("oneowner").await;
    let (org, user) = db.seed_workspace().await;

    // The type makes this unrepresentable, so reach past it: the constraint is
    // the thing under test, and it is what protects every path that does not
    // go through `Owner`.
    let both = db
        .client
        .execute(
            r#"INSERT INTO file (id, "workspaceId", "ownerId", name, "documentId", "createdBy")
               VALUES ($1, $2, $3, 'Impossible', $4, $3)"#,
            &[&uuid(), &org, &user, &uuid()],
        )
        .await;
    assert!(both.is_err(), "a file with two owners must be rejected");

    let neither = db
        .client
        .execute(
            r#"INSERT INTO file (id, name, "documentId", "createdBy")
               VALUES ($1, 'Orphan', $2, $3)"#,
            &[&uuid(), &uuid(), &user],
        )
        .await;
    assert!(neither.is_err(), "a file with no owner must be rejected");

    db.drop().await;
}

#[tokio::test]
async fn a_file_cannot_reference_a_workspace_that_does_not_exist() {
    let db = TestDb::new("fk").await;
    let (_org, user) = db.seed_workspace().await;

    let result = create_file(
        &db.client,
        &uuid(),
        &uuid(),
        &Owner::Workspace("ws_that_never_existed".to_owned()),
        &user,
        "Nowhere",
        None,
    )
    .await;

    // The foreign key is the point: authorization asks "what is your role in
    // this workspace", and a file pointing at a workspace nobody is a member
    // of has no answer.
    assert!(matches!(result, Err(StoreError::Database(_))));

    db.drop().await;
}

#[tokio::test]
async fn deleting_is_a_trip_to_the_trash_and_back() {
    let db = TestDb::new("trash").await;
    let (org, user) = db.seed_workspace().await;
    let id = uuid();
    create_file(
        &db.client,
        &id,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Draft",
        None,
    )
    .await
    .expect("create");

    delete_file(&db.client, &id, &Owner::Workspace(org.clone()))
        .await
        .expect("delete");

    // Gone from every list and every read...
    assert!(matches!(
        get_file(&db.client, &id).await,
        Err(StoreError::NotFound)
    ));
    assert!(
        list_files(&db.client, &Owner::Workspace(org.clone()), None)
            .await
            .expect("list")
            .is_empty()
    );

    // ...but still there. A design tool that destroys work on a misclick is
    // one nobody trusts twice.
    let restored = restore_file(&db.client, &id, &Owner::Workspace(org.clone()))
        .await
        .expect("restore");
    assert_eq!(restored.name, "Draft");
    assert!(!restored.deleted);
    assert!(get_file(&db.client, &id).await.is_ok());

    db.drop().await;
}

#[tokio::test]
async fn deleting_twice_is_refused_rather_than_silently_fine() {
    let db = TestDb::new("doubledelete").await;
    let (org, user) = db.seed_workspace().await;
    let id = uuid();
    create_file(
        &db.client,
        &id,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Once",
        None,
    )
    .await
    .expect("create");

    delete_file(&db.client, &id, &Owner::Workspace(org.clone()))
        .await
        .expect("first");
    // Otherwise a second call looks like it did something.
    assert!(matches!(
        delete_file(&db.client, &id, &Owner::Workspace(org.clone())).await,
        Err(StoreError::NotFound)
    ));

    db.drop().await;
}

#[tokio::test]
async fn moving_between_owners_is_a_column_write_and_keeps_the_document() {
    let db = TestDb::new("move").await;
    let (org, user) = db.seed_workspace().await;

    let id = uuid();
    let doc = uuid();
    create_file(
        &db.client,
        &id,
        &doc,
        &Owner::Personal(user.clone()),
        &user,
        "Mine",
        None,
    )
    .await
    .expect("create");

    // Personal → workspace: `from` is where it is, `to` is where it lands.
    // That asymmetry is the conversion D-046 exists to make a column write.
    let moved = move_file(
        &db.client,
        &id,
        &Owner::Personal(user.clone()),
        &Owner::Workspace(org.clone()),
        None,
    )
    .await
    .expect("move");

    assert_eq!(moved.owner, Owner::Workspace(org.clone()));
    // The whole point of D-046: the document id is untouched, so nothing is
    // stranded and no share link breaks.
    assert_eq!(moved.document_id, doc);
    assert_eq!(moved.id, id);

    db.drop().await;
}

#[tokio::test]
async fn renaming_keeps_the_document_id() {
    let db = TestDb::new("rename").await;
    let (org, user) = db.seed_workspace().await;
    let id = uuid();
    let doc = uuid();
    create_file(
        &db.client,
        &id,
        &doc,
        &Owner::Workspace(org.clone()),
        &user,
        "Before",
        None,
    )
    .await
    .expect("create");

    let renamed = rename_file(&db.client, &id, &Owner::Workspace(org.clone()), "After")
        .await
        .expect("rename");
    assert_eq!(renamed.name, "After");
    assert_eq!(renamed.document_id, doc);

    db.drop().await;
}

#[tokio::test]
async fn a_folder_from_another_owner_is_refused() {
    let db = TestDb::new("folderowner").await;
    let (org_a, user) = db.seed_workspace().await;
    let (org_b, _) = db.seed_workspace().await;

    let folder = uuid();
    create_folder(
        &db.client,
        &folder,
        &Owner::Workspace(org_b),
        "Theirs",
        None,
    )
    .await
    .expect("create folder");

    // Every role check above this one has already passed; this is the check
    // that stops a legitimate caller putting a file somewhere it does not
    // belong.
    assert!(matches!(
        folder_belongs_to(&db.client, &folder, &Owner::Workspace(org_a.clone())).await,
        Err(StoreError::Forbidden)
    ));

    let ours = uuid();
    create_folder(
        &db.client,
        &ours,
        &Owner::Workspace(org_a.clone()),
        "Ours",
        None,
    )
    .await
    .expect("create folder");
    assert!(
        folder_belongs_to(&db.client, &ours, &Owner::Workspace(org_a))
            .await
            .is_ok()
    );
    let _ = user;

    db.drop().await;
}

#[tokio::test]
async fn folders_list_by_parent_including_the_root() {
    let db = TestDb::new("folderlist").await;
    let (org, _user) = db.seed_workspace().await;
    let owner = Owner::Workspace(org.clone());

    let root = uuid();
    create_folder(&db.client, &root, &owner, "Design system", None)
        .await
        .expect("root");
    create_folder(&db.client, &uuid(), &owner, "Components", Some(&root))
        .await
        .expect("child");

    let top = list_folders(&db.client, &owner, None)
        .await
        .expect("list root");
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].name, "Design system");

    let children = list_folders(&db.client, &owner, Some(&root))
        .await
        .expect("list child");
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].name, "Components");

    db.drop().await;
}

#[tokio::test]
async fn a_revoked_share_link_looks_exactly_like_one_that_never_existed() {
    let db = TestDb::new("share").await;
    let (org, user) = db.seed_workspace().await;
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Shared",
        None,
    )
    .await
    .expect("create");

    let link_id = uuid();
    let token = uuid();
    let link = create_share_link(
        &db.client,
        &link_id,
        &file,
        &token,
        &user,
        &Owner::Workspace(org.clone()),
    )
    .await
    .expect("create link");
    assert!(!link.has_password);
    assert!(!link.revoked);

    assert_eq!(
        resolve_share_link(&db.client, &token)
            .await
            .expect("resolve")
            .id,
        link_id
    );

    // A stranger's workspace cannot turn the link off (D-091)...
    assert!(matches!(
        revoke_share_link(&db.client, &link_id, &Owner::Workspace(uuid())).await,
        Err(StoreError::NotFound)
    ));
    // ...and the owner can.
    revoke_share_link(&db.client, &link_id, &Owner::Workspace(org.clone()))
        .await
        .expect("revoke");

    // Same error as a token that was never issued. Telling them apart tells a
    // stranger that a file exists behind the link they have.
    assert!(matches!(
        resolve_share_link(&db.client, &token).await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        resolve_share_link(&db.client, "never-issued").await,
        Err(StoreError::NotFound)
    ));

    db.drop().await;
}

#[tokio::test]
async fn an_expired_link_stops_resolving() {
    let db = TestDb::new("shareexpiry").await;
    let (org, user) = db.seed_workspace().await;
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Shared",
        None,
    )
    .await
    .expect("create");

    let id = uuid();
    let token = uuid();
    create_share_link(
        &db.client,
        &id,
        &file,
        &token,
        &user,
        &Owner::Workspace(org.clone()),
    )
    .await
    .expect("link");
    db.client
        .execute(
            r#"UPDATE share_link SET "expiresAt" = now() - interval '1 hour' WHERE id = $1"#,
            &[&id],
        )
        .await
        .expect("expire");

    assert!(matches!(
        resolve_share_link(&db.client, &token).await,
        Err(StoreError::NotFound)
    ));

    db.drop().await;
}

#[tokio::test]
async fn an_agent_comment_is_attributed_and_a_reply_is_a_comment() {
    let db = TestDb::new("comments").await;
    let (org, user) = db.seed_workspace().await;
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Reviewed",
        None,
    )
    .await
    .expect("create");

    let ours = Owner::Workspace(org.clone());
    let root = uuid();
    create_comment(
        &db.client,
        &root,
        &file,
        &user,
        "Tighten this",
        Some("node_7"),
        None,
        false,
        &ours,
    )
    .await
    .expect("comment");

    let reply = uuid();
    let written = create_comment(
        &db.client,
        &reply,
        &file,
        &user,
        "Done: padding is 16 now",
        None,
        Some(&root),
        true,
        &ours,
    )
    .await
    .expect("reply");

    // D-49: an agent's reply is attributed, never passed off as the person's.
    assert!(written.via_agent);
    assert_eq!(written.parent_id.as_deref(), Some(root.as_str()));
    assert!(
        !written.author.is_empty(),
        "the author's name rides the row",
    );

    // A stranger's workspace can neither write nor read nor resolve (D-091).
    let theirs = Owner::Workspace(uuid());
    assert!(matches!(
        create_comment(
            &db.client,
            &uuid(),
            &file,
            &user,
            "Not mine",
            None,
            None,
            false,
            &theirs,
        )
        .await,
        Err(StoreError::NotFound)
    ));
    assert!(
        list_comments(&db.client, &file, &theirs)
            .await
            .expect("list is filtered, not refused")
            .is_empty()
    );
    assert!(matches!(
        resolve_comment(&db.client, &root, &user, &theirs).await,
        Err(StoreError::NotFound)
    ));

    let all = list_comments(&db.client, &file, &ours).await.expect("list");
    assert_eq!(all.len(), 2, "a reply is a comment, not a separate thing");
    assert!(!all[0].resolved);

    let resolved = resolve_comment(&db.client, &root, &user, &ours)
        .await
        .expect("resolve");
    assert!(resolved.resolved);

    db.drop().await;
}

#[tokio::test]
async fn deleting_a_file_takes_its_comments_and_links_with_it() {
    let db = TestDb::new("cascade").await;
    let (org, user) = db.seed_workspace().await;
    let file = uuid();
    create_file(
        &db.client,
        &file,
        &uuid(),
        &Owner::Workspace(org.clone()),
        &user,
        "Doomed",
        None,
    )
    .await
    .expect("create");
    create_comment(
        &db.client,
        &uuid(),
        &file,
        &user,
        "Hello",
        None,
        None,
        false,
        &Owner::Workspace(org.clone()),
    )
    .await
    .expect("comment");
    create_share_link(
        &db.client,
        &uuid(),
        &file,
        &uuid(),
        &user,
        &Owner::Workspace(org.clone()),
    )
    .await
    .expect("link");

    // The soft delete leaves everything in place, which is what makes restore
    // whole rather than partial.
    delete_file(&db.client, &file, &Owner::Workspace(org.clone()))
        .await
        .expect("delete");
    // The trash hides the comments from every caller, but the rows stay :
    // which is what makes restore whole rather than partial. Raw SQL,
    // because the API's own list rightly refuses a trashed file.
    assert!(
        list_comments(&db.client, &file, &Owner::Workspace(org.clone()))
            .await
            .expect("list")
            .is_empty(),
        "a trashed file's comments are not listable",
    );
    let kept: i64 = db
        .client
        .query_one(
            r#"SELECT count(*) FROM comment WHERE "fileId" = $1"#,
            &[&file],
        )
        .await
        .expect("count")
        .get(0);
    assert_eq!(kept, 1, "the rows survive the trash");

    // A hard delete is the only thing that cascades, and only happens when a
    // workspace is removed.
    db.client
        .execute("DELETE FROM file WHERE id = $1", &[&file])
        .await
        .expect("hard delete");
    let gone: i64 = db
        .client
        .query_one(
            r#"SELECT count(*) FROM comment WHERE "fileId" = $1"#,
            &[&file],
        )
        .await
        .expect("count")
        .get(0);
    assert_eq!(gone, 0, "a hard delete cascades");

    db.drop().await;
}
