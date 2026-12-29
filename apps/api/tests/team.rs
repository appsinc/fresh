//! Inviting somebody, over HTTP, against the real `apps/auth` (D-096).
//!
//! The unit suite in `apps/auth/tests/team.test.ts` calls `invite()` directly
//! with a stub sender. That proves the rows and the refusals and says nothing
//! about the route around it: the env, the real email sender, the fan-out
//! call that follows a successful write.
//!
//! It had to say something about them, because the gap is exactly where the
//! bug was. Inviting from the app answered **500** while creating the
//! invitation anyway — the row appeared the moment you navigated away and
//! back — so everything after the insert was failing, unseen, and the email
//! was never sent.

mod support;

use support::{AUTH, Call, account};

/// A workspace the account owns, by whatever route it has one.
///
/// A fresh sign-up may already have a workspace (`/start` makes one) or may
/// not; both are real states and the test does not care which.
fn workspace_of(person: &support::Account) -> String {
    let listed = Call::get(AUTH, "/workspaces").bearer(&person.token).send();
    assert_eq!(listed.status, 200, "{}", listed.body);
    if let Some(first) = listed.json()["workspaces"]
        .as_array()
        .and_then(|w| w.first())
    {
        return first["id"].as_str().expect("an id").to_owned();
    }

    let made = Call::post(AUTH, "/workspaces")
        .bearer(&person.token)
        .json(&serde_json::json!({ "name": format!("Team {}", support::unique()) }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    made.json()["workspace"]["id"]
        .as_str()
        .expect("an id")
        .to_owned()
}

/// A token minted after the workspace exists, so it carries the claim.
fn member_token(person: &support::Account) -> String {
    support::token_for(&person.cookie)
}

/// **The bug, as a test.** Inviting answered 500 and created the invitation
/// anyway: the insert succeeded and something after it threw. A route that
/// half-works is worse than one that fails, because the caller retries and
/// gets "they already have an invitation waiting".
#[test]
fn inviting_answers_success_rather_than_500() {
    let person = account("teaminvite");
    let workspace = workspace_of(&person);
    let token = member_token(&person);

    let reply = Call::post(AUTH, format!("/workspaces/{workspace}/invitations"))
        .bearer(&token)
        .json(&serde_json::json!({
            "email": format!("invitee-{}@example.test", support::unique()),
            "role": "member",
        }))
        .send();

    assert_eq!(reply.status, 201, "invite failed: {}", reply.body);
    assert!(
        reply.json()["invitation"]["id"].is_string(),
        "the reply must describe the invitation: {}",
        reply.body,
    );
}

/// The invitation it created is the one it listed. A 500 that still writes
/// leaves these two disagreeing, which is how the bug announced itself.
#[test]
fn the_invitation_it_reports_is_the_one_that_exists() {
    let person = account("teamlist");
    let workspace = workspace_of(&person);
    let token = member_token(&person);
    let email = format!("listed-{}@example.test", support::unique());

    let made = Call::post(AUTH, format!("/workspaces/{workspace}/invitations"))
        .bearer(&token)
        .json(&serde_json::json!({ "email": email, "role": "member" }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.json()["invitation"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let listed = Call::get(AUTH, format!("/workspaces/{workspace}/invitations"))
        .bearer(&token)
        .send();
    assert_eq!(listed.status, 200, "{}", listed.body);
    let found = listed.json()["invitations"]
        .as_array()
        .expect("an array")
        .iter()
        .any(|i| i["id"] == serde_json::json!(id));
    assert!(
        found,
        "the invitation is missing from the list: {}",
        listed.body
    );
}

/// Withdrawing works over the route too, so the control in the app is not
/// the only thing that has ever exercised it.
#[test]
fn an_invitation_can_be_withdrawn() {
    let person = account("teamwithdraw");
    let workspace = workspace_of(&person);
    let token = member_token(&person);

    let made = Call::post(AUTH, format!("/workspaces/{workspace}/invitations"))
        .bearer(&token)
        .json(&serde_json::json!({
            "email": format!("gone-{}@example.test", support::unique()),
            "role": "viewer",
        }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.json()["invitation"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let gone = Call::delete(AUTH, format!("/workspaces/{workspace}/invitations/{id}"))
        .bearer(&token)
        .send();
    assert_eq!(gone.status, 200, "{}", gone.body);

    let listed = Call::get(AUTH, format!("/workspaces/{workspace}/invitations"))
        .bearer(&token)
        .send();
    assert!(
        !listed.body.contains(&id),
        "a withdrawn invitation must not be listed: {}",
        listed.body,
    );
}
