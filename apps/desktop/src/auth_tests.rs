//! The auth flow's own tests.
//!
//! Split from `auth.rs` at the 800-line cap. Nothing changed in the move.

use super::*;

/// Two instances race `resume`: both read one refresh token, the first
/// rotates it, the loser's refresh is refused. The refusal must read as
/// the race while the store holds a different token, and as a dead
/// session only when it holds the failed one — deleting on every
/// refusal is how the first version destroyed the winner's token.
#[test]
fn a_refusal_is_the_race_unless_the_store_agrees() {
    assert_eq!(
        after_refusal("r1", Some("r2".to_owned())),
        Refusal::RetryWith("r2".to_owned()),
    );
    assert_eq!(after_refusal("r1", Some("r1".to_owned())), Refusal::Dead);
    assert_eq!(after_refusal("r1", None), Refusal::Dead);
}

#[test]
fn a_verifier_and_its_challenge_are_not_the_same_value() {
    let (verifier, challenge) = pkce();
    assert_ne!(
        verifier, challenge,
        "sending the verifier would defeat PKCE"
    );
    // RFC 7636: 43..=128 characters for the verifier.
    assert!(
        (43..=128).contains(&verifier.len()),
        "len {}",
        verifier.len()
    );
    // S256 of 32 bytes, base64url unpadded.
    assert_eq!(challenge.len(), 43);
    assert!(!challenge.contains('='), "unpadded");
    assert!(
        !challenge.contains('+') && !challenge.contains('/'),
        "url alphabet"
    );
}

#[test]
fn two_sign_ins_never_share_a_verifier() {
    assert_ne!(pkce().0, pkce().0);
}

#[test]
fn the_challenge_is_the_sha256_of_the_verifier() {
    let (verifier, challenge) = pkce();
    let expected = Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_bytes()));
    assert_eq!(challenge, expected);
}

#[test]
fn a_callback_yields_its_code() {
    let line = "GET /callback?code=abc123&state=st-1 HTTP/1.1";
    assert_eq!(parse_callback(line, "st-1"), Ok("abc123".to_owned()));
}

#[test]
fn a_reply_for_a_different_request_is_refused() {
    // Somebody else's redirect arriving at our listener. Spending this
    // code is the confused-deputy bug `state` exists to prevent.
    let line = "GET /callback?code=abc123&state=somebody-else HTTP/1.1";
    assert_eq!(parse_callback(line, "st-1"), Err(AuthError::StateMismatch));
}

#[test]
fn a_missing_state_is_refused_rather_than_trusted() {
    let line = "GET /callback?code=abc123 HTTP/1.1";
    assert_eq!(parse_callback(line, "st-1"), Err(AuthError::StateMismatch));
}

#[test]
fn the_servers_error_survives_to_the_caller() {
    let line = "GET /callback?error=access_denied&state=st-1 HTTP/1.1";
    assert_eq!(
        parse_callback(line, "st-1"),
        Err(AuthError::Server("access_denied".to_owned()))
    );
}

fn probe(provider: Provider) -> String {
    authorize_url(
        "https://auth.freshdesign.ai",
        "cid",
        "http://127.0.0.1:51734/callback",
        "chal",
        "st",
        provider,
    )
}

#[test]
fn an_authorize_url_carries_pkce_and_the_loopback_redirect() {
    let url = probe(Provider::Any);
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("code_challenge=chal"));
    assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A51734%2Fcallback"));
    assert!(
        url.contains("offline_access"),
        "no refresh token without it"
    );
    assert!(!url.contains("client_secret"), "public client");
}

#[test]
fn a_named_provider_rides_the_authorize_request() {
    // The button the person pressed on *this* screen is what decides the
    // page the browser opens on. Asking again in the browser is the seam
    // that makes one product feel like two.
    assert!(probe(Provider::GitHub).contains("fresh_provider=github"));
    assert!(probe(Provider::Google).contains("fresh_provider=google"));
}

#[test]
fn no_provider_means_no_parameter_at_all() {
    // Not `fresh_provider=`, which is a value the server would have to
    // know to ignore. The absent case has to be genuinely absent.
    assert!(!probe(Provider::Any).contains("fresh_provider"));
}

#[test]
fn production_is_the_default_target() {
    // D-080. Only an explicit override leaves production.
    if std::env::var_os("FRESH_AUTH_URL").is_none() {
        assert_eq!(base_url(), "https://auth.freshdesign.ai");
    }
}
