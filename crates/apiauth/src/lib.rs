//! Verifying what `apps/auth` issued, without calling it.
//!
//! **Auth issues; Rust verifies** (D-045). An agent makes many small MCP calls
//! where a human makes few large ones, so a membership lookup per call is a
//! round trip on the thing we sell as fast. Everything here is a signature
//! check and four comparisons against claims already in the token.
//!
//! The cost of that choice is that a role change takes up to the token's
//! lifetime to apply. [`Revocations`] closes the gap for the cases that cannot
//! wait — a removed member, a deleted workspace — so the short TTL is a
//! performance optimisation rather than the only thing standing between a
//! removed colleague and the files.
//!
//! Platform-free on purpose: no `worker`, no HTTP client, no clock. The caller
//! supplies the JWKS, the time and the revocation list, which is what lets the
//! whole auth path be tested without a network or a Worker.

#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use authz::{Capability, Role};
use ed25519_dalek::VerifyingKey;
use jwt_compact::alg::Ed25519;
use jwt_compact::{AlgorithmExt, Token, UntrustedToken};
use serde::Deserialize;

/// Why a token was refused.
///
/// Distinct variants because they are operationally different: `Expired` is a
/// client that should refresh, `WrongAudience` is a token meant for somebody
/// else, and `Revoked` is a person who was removed. Collapsing them into one
/// "unauthorized" makes the first unlogged and the third undetectable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    /// No bearer token at all.
    Missing,
    /// Not a JWT, or not one we can read.
    Malformed,
    /// Signed by a key we do not have. The caller should refetch the JWKS
    /// **once** — see [`Verifier::verify`].
    UnknownKey { kid: alloc::string::String },
    /// The signature does not check out against the key it names.
    BadSignature,
    /// Past `exp`.
    Expired,
    /// Minted for a different resource (RFC 8707). A token for somebody else's
    /// MCP server is refused here rather than honoured.
    WrongAudience,
    /// A claim we require is absent or the wrong shape.
    BadClaims(&'static str),
    /// The subject was revoked after the token was issued (D-045).
    Revoked,
    /// A role string the matrix does not know. Refused rather than defaulted:
    /// a typo silently becoming `viewer` is a permission bug wearing a data
    /// bug's clothes.
    UnknownRole,
}

/// The claims `apps/auth` puts in an access token.
#[derive(Debug, Deserialize)]
struct Claims {
    /// User id.
    sub: alloc::string::String,
    /// Active workspace id. Absent for a personal context with no workspace.
    #[serde(default)]
    org: Option<alloc::string::String>,
    /// Stored role within `org`.
    #[serde(default)]
    role: Option<alloc::string::String>,
    /// Resource indicator (RFC 8707).
    #[serde(default)]
    aud: Option<Audience>,
}

// `exp`, `iat` and `nbf` are deliberately absent above. `jwt_compact::Claims`
// owns those three, parsing them into `DateTime<Utc>` before the rest of the
// payload is flattened into this struct — declaring them here a second time
// means they are consumed by the outer struct and arrive as `None`, which is
// how the first version of this file managed to reject every valid token.

/// `aud` is a string or an array of strings, per RFC 7519. Accepting only one
/// shape means refusing valid tokens from a compliant issuer.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(alloc::string::String),
    Many(alloc::vec::Vec<alloc::string::String>),
}

impl Audience {
    fn contains(&self, want: &str) -> bool {
        match self {
            Self::One(a) => a == want,
            Self::Many(all) => all.iter().any(|a| a == want),
        }
    }
}

/// Who the caller is, once the token has been believed.
///
/// The only thing an endpoint ever receives. No endpoint re-parses a token or
/// invents its own check: one that authorizes itself is one that will
/// eventually authorize itself wrongly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub user_id: alloc::string::String,
    /// `None` in a personal context — the user is acting outside any workspace.
    pub workspace_id: Option<alloc::string::String>,
    /// `None` when there is no workspace to have a role in.
    pub role: Option<Role>,
    pub issued_at: i64,
}

impl Caller {
    /// Whether the caller's role permits this capability.
    ///
    /// **The role gate only.** Plan state is a second, independent gate — see
    /// `plan` in `apps/api`. Collapsing them is how an expired card starts
    /// reading as a permission error.
    #[must_use]
    pub fn may(&self, capability: Capability) -> bool {
        match self.role {
            Some(role) => authz::allows(role, capability),
            // No workspace means personal files, which only their owner can
            // reach; the route proves ownership and there is no role to check.
            None => true,
        }
    }
}

/// Subjects whose tokens are refused regardless of `exp`.
///
/// A map rather than a set because the question is not *was this revoked* but
/// *was this revoked after the token was minted*: re-adding somebody must not
/// require waiting out their old revocation.
#[derive(Debug, Default, Clone)]
pub struct Revocations {
    /// `subject id -> revoked-at, in seconds`.
    entries: BTreeMap<alloc::string::String, i64>,
}

impl Revocations {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revoke(&mut self, subject: impl Into<alloc::string::String>, at_secs: i64) {
        self.entries.insert(subject.into(), at_secs);
    }

    /// True when `subject` was revoked at or after the token was issued.
    #[must_use]
    pub fn blocks(&self, subject: &str, issued_at: i64) -> bool {
        self.entries.get(subject).is_some_and(|&at| at >= issued_at)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The public keys `apps/auth` is currently signing with, by `kid`.
#[derive(Debug, Default, Clone)]
pub struct Jwks {
    keys: BTreeMap<alloc::string::String, [u8; 32]>,
}

impl Jwks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an Ed25519 public key. better-auth's JWT plugin defaults to EdDSA
    /// with Ed25519 (`keyPairConfig: { alg: 'EdDSA', crv: 'Ed25519' }`), so
    /// that is what we verify.
    pub fn insert(&mut self, kid: impl Into<alloc::string::String>, public_key: [u8; 32]) {
        self.keys.insert(kid.into(), public_key);
    }

    /// Parse a JWKS document, ignoring keys we cannot use.
    ///
    /// Ignoring rather than failing is deliberate: `apps/auth` may publish an
    /// ES256 key alongside the Ed25519 one, and refusing the whole document
    /// over a key we were never going to use would take the API down for a
    /// change that does not concern it.
    ///
    /// # Errors
    /// When the document is not JSON, or has no `keys` array.
    pub fn from_json(doc: &str) -> Result<Self, &'static str> {
        let parsed: serde_json::Value =
            serde_json::from_str(doc).map_err(|_| "jwks is not json")?;
        let keys = parsed
            .get("keys")
            .and_then(|k| k.as_array())
            .ok_or("jwks has no keys array")?;

        let mut out = Self::new();
        for key in keys {
            let (Some(kid), Some(x)) = (
                key.get("kid").and_then(serde_json::Value::as_str),
                key.get("x").and_then(serde_json::Value::as_str),
            ) else {
                continue;
            };
            if key.get("crv").and_then(serde_json::Value::as_str) != Some("Ed25519") {
                continue;
            }
            if let Some(bytes) = decode_b64url_32(x) {
                out.insert(kid, bytes);
            }
        }
        Ok(out)
    }

    #[must_use]
    pub fn contains(&self, kid: &str) -> bool {
        self.keys.contains_key(kid)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Base64url without padding, to exactly 32 bytes. Anything else is not an
/// Ed25519 public key and is skipped rather than guessed at.
fn decode_b64url_32(s: &str) -> Option<[u8; 32]> {
    use base64ct::{Base64UrlUnpadded, Encoding};
    let mut buf = [0u8; 32];
    match Base64UrlUnpadded::decode(s, &mut buf) {
        Ok(decoded) if decoded.len() == 32 => Some(buf),
        _ => None,
    }
}

/// Checks a bearer token against a key set.
#[derive(Debug)]
pub struct Verifier<'a> {
    pub jwks: &'a Jwks,
    pub revocations: &'a Revocations,
    /// The RFC 8707 resource indicators this server answers to. A token for
    /// anything else is refused.
    ///
    /// **A set rather than one string**, because one Worker is two resources:
    /// the REST API is identified by its origin and the MCP server by its
    /// endpoint URL, which is the canonical identifier an agent harness
    /// discovers. Both name this server, so both are accepted here — what is
    /// refused is a token minted for somebody *else's* server, which is the
    /// property RFC 8707 exists to give us.
    ///
    /// Accepting both does not widen anyone's access: a token carries the
    /// user's organisation and role, and the tools authorize against the same
    /// table a browser request does (D-044). There is no scope to escalate.
    pub audiences: &'a [&'a str],
    /// Seconds since the epoch. Passed in rather than read, so that expiry is
    /// testable and the crate stays free of a clock.
    pub now_secs: i64,
}

impl Verifier<'_> {
    /// Turn a bearer token into a [`Caller`], or say why not.
    ///
    /// On [`AuthError::UnknownKey`] the caller should refetch the JWKS **once**
    /// and retry. Once, not per request: a token signed by a key that will
    /// never exist would otherwise be a refetch per call, which is a
    /// self-inflicted denial of service on the auth path.
    ///
    /// # Errors
    /// See [`AuthError`].
    pub fn verify(&self, bearer: &str) -> Result<Caller, AuthError> {
        let raw = bearer.strip_prefix("Bearer ").unwrap_or(bearer).trim();
        if raw.is_empty() {
            return Err(AuthError::Missing);
        }

        let untrusted = UntrustedToken::new(raw).map_err(|_| AuthError::Malformed)?;
        let kid = untrusted
            .header()
            .key_id
            .as_deref()
            .ok_or(AuthError::BadClaims("kid"))?;

        let key_bytes = self
            .jwks
            .keys
            .get(kid)
            .ok_or_else(|| AuthError::UnknownKey {
                kid: alloc::string::String::from(kid),
            })?;
        let key = VerifyingKey::try_from(&key_bytes[..]).map_err(|_| AuthError::BadSignature)?;

        let token: Token<Claims> = Ed25519
            .validator::<Claims>(&key)
            .validate(&untrusted)
            .map_err(|_| AuthError::BadSignature)?;

        let standard = token.claims();
        let claims = &standard.custom;

        // Order matters only for the error you get, but the error you get is
        // what somebody reads at 3am.
        let exp = standard
            .expiration
            .ok_or(AuthError::BadClaims("exp"))?
            .timestamp();
        if exp <= self.now_secs {
            return Err(AuthError::Expired);
        }

        match &claims.aud {
            Some(aud) if self.audiences.iter().any(|want| aud.contains(want)) => {}
            // Absent fails closed: a token with no audience could be presented
            // anywhere that trusts the issuer.
            _ => return Err(AuthError::WrongAudience),
        }

        let issued_at = standard.issued_at.map_or(0, |t| t.timestamp());
        if self.revocations.blocks(&claims.sub, issued_at) {
            return Err(AuthError::Revoked);
        }
        if let Some(org) = &claims.org
            && self.revocations.blocks(org, issued_at)
        {
            return Err(AuthError::Revoked);
        }

        let role = match (&claims.org, &claims.role) {
            (Some(_), Some(r)) => Some(Role::from_stored(r).ok_or(AuthError::UnknownRole)?),
            // A workspace with no role is not a personal context, it is a
            // malformed token — and treating it as personal would hand the
            // caller a bypass.
            (Some(_), None) => return Err(AuthError::BadClaims("role")),
            (None, _) => None,
        };

        Ok(Caller {
            user_id: claims.sub.clone(),
            workspace_id: claims.org.clone(),
            role,
            issued_at,
        })
    }
}

/// What a workspace's subscription currently permits.
///
/// **The second gate, and deliberately a separate one.** The first asks *may
/// this role do it*; this asks *may this workspace do anything at all*.
/// Collapsing them is how an expired card starts reading as a permission
/// error, which sends the wrong person to the wrong page.
///
/// Mirrors `apps/auth`'s plan state, which is read over a service binding and
/// cached briefly. `apps/api` never calls Stripe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Free and solo, or paid and current. Writing is allowed.
    Active,
    /// Payment failed and Stripe is still retrying. **Still writable** — a team
    /// locked out on the first failed charge is usually a team locked out over
    /// an expired card nobody has noticed yet (D-050).
    PastDue,
    /// Dunning exhausted, or cancelled. Read-only: files stay readable and
    /// exportable, editing and inviting stop. Never locked, never deleted.
    ReadOnly,
}

impl Plan {
    /// Whether this plan permits `capability`.
    ///
    /// Export is permitted in **every** state, cancelled included (D-050,
    /// D-040). `0002-business-model.md` sells "your work is not locked in" as
    /// a reason to switch to us; a promise that lapses with a subscription was
    /// never a promise, and it would be discovered at the worst moment.
    #[must_use]
    pub const fn allows(self, capability: Capability) -> bool {
        if matches!(capability, Capability::FileExport) {
            return true;
        }
        match self {
            Self::Active | Self::PastDue => true,
            // Reads survive; writes do not.
            Self::ReadOnly => !capability.is_write(),
        }
    }

    /// What to tell somebody who was refused, in the product's words.
    #[must_use]
    pub const fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Active | Self::PastDue => None,
            Self::ReadOnly => Some(
                "This workspace is read-only until its payment goes through. \
                 Every file is still here, still readable, and still exportable.",
            ),
        }
    }
}

/// Both gates, in order: role, then plan.
///
/// The order is the error message. A viewer who cannot edit should be told
/// that, not told the workspace is unpaid; and an editor in a lapsed workspace
/// should be told about the payment, not told they lack permission.
///
/// # Errors
/// [`Denied::Role`] or [`Denied::Plan`].
pub fn authorize(caller: &Caller, plan: Plan, capability: Capability) -> Result<(), Denied> {
    if !caller.may(capability) {
        return Err(Denied::Role);
    }
    if !plan.allows(capability) {
        return Err(Denied::Plan(plan));
    }
    Ok(())
}

/// Which gate refused, because they need different things said about them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// This role may not, in any plan.
    Role,
    /// This role may, but the workspace currently may not.
    Plan(Plan),
}

#[cfg(test)]
mod gate_tests {
    use super::{Caller, Denied, Plan, authorize};
    use authz::{Capability as C, Role};

    fn caller(role: Role) -> Caller {
        Caller {
            user_id: alloc::string::String::from("u"),
            workspace_id: Some(alloc::string::String::from("w")),
            role: Some(role),
            issued_at: 0,
        }
    }

    #[test]
    fn export_is_never_refused_by_either_gate() {
        // The promise in D-040, asserted across the whole product of roles and
        // plan states. Both halves have to hold for it to be true.
        for role in Role::ALL {
            for plan in [Plan::Active, Plan::PastDue, Plan::ReadOnly] {
                assert_eq!(
                    authorize(&caller(role), plan, C::FileExport),
                    Ok(()),
                    "{role:?} in {plan:?} must be able to export",
                );
            }
        }
    }

    #[test]
    fn reads_survive_a_lapsed_subscription() {
        for cap in [C::FileRead, C::CommentRead] {
            assert_eq!(
                authorize(&caller(Role::Viewer), Plan::ReadOnly, cap),
                Ok(())
            );
        }
    }

    #[test]
    fn writes_stop_when_the_plan_lapses_but_not_while_stripe_retries() {
        let editor = caller(Role::Editor);
        assert_eq!(authorize(&editor, Plan::Active, C::FileUpdate), Ok(()));
        // Still retrying the card: locking out here loses a customer who was
        // about to keep paying.
        assert_eq!(authorize(&editor, Plan::PastDue, C::FileUpdate), Ok(()));
        assert_eq!(
            authorize(&editor, Plan::ReadOnly, C::FileUpdate),
            Err(Denied::Plan(Plan::ReadOnly)),
        );
    }

    #[test]
    fn the_role_gate_answers_first() {
        // A viewer in a lapsed workspace is refused for being a viewer. Telling
        // them about the payment would send the wrong person to the billing
        // page, and leak that the workspace is unpaid to somebody who cannot
        // act on it.
        assert_eq!(
            authorize(&caller(Role::Viewer), Plan::ReadOnly, C::FileUpdate),
            Err(Denied::Role),
        );
    }

    #[test]
    fn the_refusal_says_nothing_is_lost() {
        let message = Plan::ReadOnly.refusal().expect("read-only explains itself");
        assert!(message.contains("read-only"));
        assert!(message.contains("exportable"));
        assert!(Plan::Active.refusal().is_none());
        assert!(Plan::PastDue.refusal().is_none());
    }
}
