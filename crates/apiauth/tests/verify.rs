//! Verification against **real signed tokens**, not fixtures.
//!
//! Every token here is minted with a real Ed25519 key and verified through the
//! same path a request takes. A hand-written fixture would prove the parser
//! reads a string; this proves the signature check is load-bearing, which is
//! the only part that stops somebody forging a role claim.

use apiauth::{AuthError, Caller, Jwks, Revocations, Verifier};
use authz::{Capability, Role};
use chrono::{TimeZone, Utc};
use ed25519_dalek::{SigningKey, VerifyingKey};
use jwt_compact::alg::Ed25519;
use jwt_compact::{AlgorithmExt, Claims as JwtClaims, Header};
use serde::Serialize;

const AUDIENCE: &str = "https://api.canvas.design/mcp";
const NOW: i64 = 1_767_000_000;

#[derive(Debug, Serialize)]
struct Custom {
    sub: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    org: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aud: Option<String>,
}

struct Issuer {
    signing: SigningKey,
    kid: String,
}

impl Issuer {
    fn new(kid: &str, seed: u8) -> Self {
        Self {
            signing: SigningKey::from_bytes(&[seed; 32]),
            kid: kid.to_owned(),
        }
    }

    fn public(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    /// Mint a token the way `apps/auth` does.
    fn token(&self, minted: Minted) -> String {
        let mut claims = JwtClaims::new(minted.custom);
        claims.issued_at = Some(Utc.timestamp_opt(minted.issued_at, 0).unwrap());
        claims.expiration = Some(Utc.timestamp_opt(minted.expires_at, 0).unwrap());
        let header = Header::empty().with_key_id(&self.kid);
        Ed25519
            .token(&header, &claims, &self.signing)
            .expect("signing must succeed")
    }
}

/// The payload, plus the standard times jwt-compact owns.
struct Minted {
    custom: Custom,
    issued_at: i64,
    expires_at: i64,
}

fn custom(sub: &str, org: Option<&str>, role: Option<&str>) -> Minted {
    Minted {
        custom: Custom {
            sub: sub.to_owned(),
            org: org.map(str::to_owned),
            role: role.map(str::to_owned),
            aud: Some(AUDIENCE.to_owned()),
        },
        issued_at: NOW - 10,
        // 15 minutes, as D-045 specifies.
        expires_at: NOW + 890,
    }
}

fn jwks_with(issuer: &Issuer) -> Jwks {
    let mut jwks = Jwks::new();
    jwks.insert(issuer.kid.clone(), issuer.public().to_bytes());
    jwks
}

fn verify_with(jwks: &Jwks, revocations: &Revocations, token: &str) -> Result<Caller, AuthError> {
    Verifier {
        jwks,
        revocations,
        audiences: &[AUDIENCE],
        now_secs: NOW,
    }
    .verify(token)
}

#[test]
fn a_valid_token_becomes_a_caller() {
    let issuer = Issuer::new("key-1", 7);
    let token = issuer.token(custom("user_1", Some("ws_1"), Some("admin")));

    let caller = verify_with(&jwks_with(&issuer), &Revocations::new(), &token).expect("valid");

    assert_eq!(caller.user_id, "user_1");
    assert_eq!(caller.workspace_id.as_deref(), Some("ws_1"));
    assert_eq!(caller.role, Some(Role::Editor));
    assert!(caller.may(Capability::FileUpdate));
}

#[test]
fn the_bearer_prefix_is_optional_but_an_empty_token_is_not() {
    let issuer = Issuer::new("key-1", 7);
    let jwks = jwks_with(&issuer);
    let revocations = Revocations::new();
    let token = issuer.token(custom("u", Some("w"), Some("owner")));

    assert!(verify_with(&jwks, &revocations, &format!("Bearer {token}")).is_ok());
    assert!(verify_with(&jwks, &revocations, &token).is_ok());
    assert_eq!(
        verify_with(&jwks, &revocations, "Bearer "),
        Err(AuthError::Missing)
    );
    assert_eq!(
        verify_with(&jwks, &revocations, ""),
        Err(AuthError::Missing)
    );
}

#[test]
fn a_token_signed_by_another_key_is_refused() {
    let real = Issuer::new("key-1", 7);
    // Same `kid`, different key: the forger knows which key id to claim.
    let forger = Issuer::new("key-1", 9);
    let token = forger.token(custom("attacker", Some("ws_1"), Some("owner")));

    assert_eq!(
        verify_with(&jwks_with(&real), &Revocations::new(), &token),
        Err(AuthError::BadSignature),
        "a claimed role must be worth nothing without the signature",
    );
}

#[test]
fn an_unknown_key_id_asks_for_a_refetch_rather_than_failing_outright() {
    let issuer = Issuer::new("key-2", 7);
    let token = issuer.token(custom("u", Some("w"), Some("viewer")));

    // A rotated key is the ordinary cause, so this is distinguishable from a
    // bad signature: the caller refetches the JWKS once and retries.
    match verify_with(&Jwks::new(), &Revocations::new(), &token) {
        Err(AuthError::UnknownKey { kid }) => assert_eq!(kid, "key-2"),
        other => panic!("expected UnknownKey, got {other:?}"),
    }
}

#[test]
fn key_rotation_keeps_serving() {
    let old = Issuer::new("key-old", 1);
    let new = Issuer::new("key-new", 2);

    // Both keys published during rotation, which is what makes it seamless.
    let mut jwks = jwks_with(&old);
    jwks.insert(new.kid.clone(), new.public().to_bytes());

    let revocations = Revocations::new();
    for issuer in [&old, &new] {
        let token = issuer.token(custom("u", Some("w"), Some("admin")));
        assert!(
            verify_with(&jwks, &revocations, &token).is_ok(),
            "tokens from {} must still verify during rotation",
            issuer.kid,
        );
    }
}

#[test]
fn an_expired_token_is_refused() {
    let issuer = Issuer::new("key-1", 7);
    let mut claims = custom("u", Some("w"), Some("owner"));
    claims.expires_at = NOW - 1;
    let token = issuer.token(claims);

    assert_eq!(
        verify_with(&jwks_with(&issuer), &Revocations::new(), &token),
        Err(AuthError::Expired),
    );
}

#[test]
fn a_token_for_another_resource_is_refused() {
    let issuer = Issuer::new("key-1", 7);
    let mut claims = custom("u", Some("w"), Some("owner"));
    claims.custom.aud = Some("https://someone-elses-mcp.example/".to_owned());
    let token = issuer.token(claims);

    // RFC 8707. Without this check, a token minted for any other MCP server
    // that trusts the same issuer would work here.
    assert_eq!(
        verify_with(&jwks_with(&issuer), &Revocations::new(), &token),
        Err(AuthError::WrongAudience),
    );
}

#[test]
fn a_token_with_no_audience_is_refused() {
    let issuer = Issuer::new("key-1", 7);
    let mut claims = custom("u", Some("w"), Some("owner"));
    claims.custom.aud = None;
    let token = issuer.token(claims);

    assert_eq!(
        verify_with(&jwks_with(&issuer), &Revocations::new(), &token),
        Err(AuthError::WrongAudience),
        "absent must fail closed, not pass",
    );
}

#[test]
fn a_revoked_user_stops_working_immediately() {
    let issuer = Issuer::new("key-1", 7);
    let token = issuer.token(custom("user_1", Some("ws_1"), Some("admin")));
    let jwks = jwks_with(&issuer);

    assert!(verify_with(&jwks, &Revocations::new(), &token).is_ok());

    // Removed from the workspace. The token has 890 seconds left on it, and
    // waiting those out is the gap D-045 exists to close.
    let mut revocations = Revocations::new();
    revocations.revoke("user_1", NOW);
    assert_eq!(
        verify_with(&jwks, &revocations, &token),
        Err(AuthError::Revoked)
    );
}

#[test]
fn revoking_a_workspace_stops_every_token_for_it() {
    let issuer = Issuer::new("key-1", 7);
    let jwks = jwks_with(&issuer);
    let mut revocations = Revocations::new();
    revocations.revoke("ws_doomed", NOW);

    for (user, role) in [("a", "owner"), ("b", "admin"), ("c", "viewer")] {
        let token = issuer.token(custom(user, Some("ws_doomed"), Some(role)));
        assert_eq!(
            verify_with(&jwks, &revocations, &token),
            Err(AuthError::Revoked)
        );
    }
}

#[test]
fn a_revocation_does_not_block_a_token_issued_afterwards() {
    let issuer = Issuer::new("key-1", 7);
    let jwks = jwks_with(&issuer);

    let mut revocations = Revocations::new();
    revocations.revoke("user_1", NOW - 100);

    // Re-invited, and signed in again. Being removed once must not lock
    // somebody out until their old revocation ages away.
    let mut claims = custom("user_1", Some("ws_1"), Some("admin"));
    claims.issued_at = NOW - 50;
    let token = issuer.token(claims);

    assert!(verify_with(&jwks, &revocations, &token).is_ok());
}

#[test]
fn an_unknown_role_is_refused_rather_than_downgraded() {
    let issuer = Issuer::new("key-1", 7);
    let token = issuer.token(custom("u", Some("w"), Some("superuser")));

    // Defaulting to the least privilege would be a permission bug that
    // presents as a data bug, and it would hide a real problem upstream.
    assert_eq!(
        verify_with(&jwks_with(&issuer), &Revocations::new(), &token),
        Err(AuthError::UnknownRole),
    );
}

#[test]
fn a_workspace_without_a_role_is_malformed_not_personal() {
    let issuer = Issuer::new("key-1", 7);
    let token = issuer.token(custom("u", Some("w"), None));

    // Treating it as a personal context would hand the caller a bypass: no
    // role means every role check is skipped.
    assert_eq!(
        verify_with(&jwks_with(&issuer), &Revocations::new(), &token),
        Err(AuthError::BadClaims("role")),
    );
}

#[test]
fn a_personal_token_has_no_workspace_and_no_role() {
    let issuer = Issuer::new("key-1", 7);
    let token = issuer.token(custom("solo_user", None, None));

    let caller = verify_with(&jwks_with(&issuer), &Revocations::new(), &token).expect("valid");
    assert_eq!(caller.workspace_id, None);
    assert_eq!(caller.role, None);
}

#[test]
fn garbage_is_refused_without_panicking() {
    let issuer = Issuer::new("key-1", 7);
    let jwks = jwks_with(&issuer);
    let revocations = Revocations::new();

    for junk in [
        "not-a-token",
        "a.b.c",
        "...",
        "Bearer ...",
        "eyJhbGciOiJub25lIn0..",
        "\u{0}\u{1}\u{2}",
    ] {
        // A parser in the auth path must refuse, never panic: a panic in a
        // Worker is a 500 on every request that shares the isolate.
        let result = verify_with(&jwks, &revocations, junk);
        assert!(result.is_err(), "{junk:?} must be refused");
    }
}

#[test]
fn an_alg_none_token_is_not_believed() {
    // The classic JWT forgery: swap the algorithm for `none` and drop the
    // signature. jwt-compact rejects it, and this pins that it stays rejected.
    let unsigned = "eyJhbGciOiJub25lIiwia2lkIjoia2V5LTEifQ.\
                    eyJzdWIiOiJhdHRhY2tlciIsIm9yZyI6IndzXzEiLCJyb2xlIjoib3duZXIifQ.";
    let issuer = Issuer::new("key-1", 7);

    assert!(verify_with(&jwks_with(&issuer), &Revocations::new(), unsigned).is_err());
}

#[test]
fn jwks_parses_what_better_auth_publishes_and_skips_what_it_cannot_use() {
    // Shape taken from better-auth's /jwks: an Ed25519 key, plus an ES256 one
    // we have no business failing over.
    let doc = r#"{
      "keys": [
        {"kid":"ed-1","kty":"OKP","crv":"Ed25519","alg":"EdDSA",
         "x":"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"},
        {"kid":"es-1","kty":"EC","crv":"P-256","alg":"ES256","x":"abc","y":"def"},
        {"kid":"broken","kty":"OKP","crv":"Ed25519","x":"not-base64!!"}
      ]
    }"#;

    let jwks = Jwks::from_json(doc).expect("parses");
    assert!(jwks.contains("ed-1"));
    assert!(
        !jwks.contains("es-1"),
        "a key we cannot use is skipped, not fatal"
    );
    assert!(!jwks.contains("broken"));
    assert_eq!(jwks.len(), 1);
}

#[test]
fn a_malformed_jwks_is_an_error_rather_than_an_empty_key_set() {
    // An empty key set would make every token an UnknownKey, which reads as a
    // rotation and triggers a refetch storm.
    assert!(Jwks::from_json("not json").is_err());
    assert!(Jwks::from_json(r#"{"no_keys": true}"#).is_err());
    assert!(Jwks::from_json(r#"{"keys": []}"#).is_ok());
}

/// One Worker answers to two resource identifiers: its REST origin, which a
/// browser's token names, and its MCP endpoint, which an agent harness
/// discovers and names. Both are this server; neither is anybody else's.
mod audiences {
    use super::{Issuer, NOW, custom, jwks_with};
    use apiauth::{AuthError, Revocations, Verifier};

    const REST: &str = "https://api.canvas.design";
    const MCP: &str = "https://api.canvas.design/mcp";

    fn verify(token: &str) -> Result<apiauth::Caller, AuthError> {
        Verifier {
            jwks: &jwks_with(&Issuer::new("key-1", 7)),
            revocations: &Revocations::new(),
            audiences: &[REST, MCP],
            now_secs: NOW,
        }
        .verify(token)
    }

    fn token_for(audience: &str) -> String {
        let issuer = Issuer::new("key-1", 7);
        let mut claims = custom("u", Some("w"), Some("admin"));
        claims.custom.aud = Some(audience.to_owned());
        issuer.token(claims)
    }

    #[test]
    fn a_browser_token_naming_the_rest_origin_is_accepted() {
        assert!(verify(&token_for(REST)).is_ok());
    }

    #[test]
    fn an_agent_token_naming_the_mcp_endpoint_is_accepted() {
        // D-044: accepting both does not widen anyone's access. A token
        // carries the user's role, and the tools authorize against the same
        // table a browser request does — there is no scope to escalate.
        assert!(verify(&token_for(MCP)).is_ok());
    }

    #[test]
    fn a_token_for_somebody_elses_server_is_still_refused() {
        // The property RFC 8707 exists to give us, and the reason the list is
        // an allow-list rather than "any audience we recognise".
        for foreign in [
            "https://api.someone-else.example",
            "https://api.canvas.design.evil.example",
            "https://auth.canvas.design",
            "",
        ] {
            assert_eq!(
                verify(&token_for(foreign)),
                Err(AuthError::WrongAudience),
                "{foreign:?} must be refused",
            );
        }
    }

    #[test]
    fn a_prefix_of_a_real_audience_is_not_a_real_audience() {
        // Matching is equality, never `starts_with`. `https://api.canvas.de`
        // is a different host somebody could own.
        assert_eq!(
            verify(&token_for("https://api.canvas.de")).unwrap_err(),
            AuthError::WrongAudience
        );
        assert_eq!(
            verify(&token_for("https://api.canvas.design/mc")).unwrap_err(),
            AuthError::WrongAudience
        );
    }
}
