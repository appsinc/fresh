//! Turning a request into a caller, once, in one place.
//!
//! Every endpoint takes `(user, workspace, role)` as an argument rather than
//! reaching for a token. An endpoint that authorizes itself is an endpoint
//! that will eventually authorize itself wrongly, and the wrong version will
//! look exactly like the right one.
//!
//! The decision logic lives in `crates/apiauth`, which has no platform
//! dependencies, so it is tested without a network or a Worker. This file is
//! the part that cannot be: fetching the JWKS over a service binding, caching
//! it, and knowing when to try again.

use apiauth::{AuthError, Caller, Jwks, Plan, Revocations, Verifier};
use std::cell::RefCell;
use worker::{Env, Request};

/// How long a fetched key set is trusted before being refetched.
///
/// Bounded so key rotation cannot wedge the API: even if every cached key is
/// retired at once and no token names an unknown `kid` for some reason, the
/// cache ages out on its own. Short enough to recover, long enough that it is
/// not a fetch per request.
const JWKS_TTL_MS: i64 = 5 * 60 * 1000;

thread_local! {
    /// Per-isolate, which is the right scope: a Worker isolate handles many
    /// requests, and this is exactly the state worth keeping between them.
    static CACHE: RefCell<Option<CachedJwks>> = const { RefCell::new(None) };
}

struct CachedJwks {
    jwks: Jwks,
    fetched_at_ms: i64,
}

/// What the request turned out to be.
pub(crate) struct Authenticated {
    pub(crate) caller: Caller,
    pub(crate) plan: Plan,
    /// What the plan is *called*, for the rail's chip. [`Plan`] deliberately
    /// folds "free and solo" and "paid and current" into `Active`, because the
    /// gate treats them the same — but a chip that said `PRO` over a free
    /// workspace would be the same lie as a shortcut that does nothing.
    pub(crate) plan_label: &'static str,
}

/// Read the bearer token, verify it, and resolve the workspace's plan.
///
/// Refetches the key set **at most once** per request, when the token names a
/// `kid` we do not have — the ordinary cause is a rotation. Once, not per
/// attempt: a token signed by a key that will never exist would otherwise be a
/// refetch per call, which is a self-inflicted denial of service on the auth
/// path.
///
/// # Errors
/// Any [`AuthError`], unchanged, so the caller can map it to a status.
pub(crate) async fn authenticate(req: &Request, env: &Env) -> Result<Authenticated, AuthError> {
    let bearer = match req.headers().get("authorization").ok().flatten() {
        Some(h) => h,
        None => websocket_query_bearer(req).ok_or(AuthError::Missing)?,
    };

    // Comma-separated, because one Worker answers to two resource
    // identifiers: its REST origin and its MCP endpoint. Both name this
    // server; a token for anybody else's is still refused.
    let configured = env
        .var("API_RESOURCE")
        .map(|v| v.to_string())
        .map_err(|_| AuthError::BadClaims("API_RESOURCE is not configured"))?;
    let audiences: Vec<&str> = configured
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if audiences.is_empty() {
        return Err(AuthError::BadClaims("API_RESOURCE is empty"));
    }

    let revocations = fetch_revocations(env).await;
    let now_secs = (worker::Date::now().as_millis() / 1000) as i64;

    let first = with_jwks(env, false, |jwks| {
        Verifier {
            jwks,
            revocations: &revocations,
            audiences: &audiences,
            now_secs,
        }
        .verify(&bearer)
    })
    .await;

    let caller = match first {
        // A rotation. Refetch once and try again.
        Err(AuthError::UnknownKey { .. }) => {
            with_jwks(env, true, |jwks| {
                Verifier {
                    jwks,
                    revocations: &revocations,
                    audiences: &audiences,
                    now_secs,
                }
                .verify(&bearer)
            })
            .await?
        }
        other => other?,
    };

    let (plan, plan_label) = match &caller.workspace_id {
        Some(id) => fetch_plan(env, id).await,
        // No workspace means personal files, which are never gated by a plan:
        // local and personal use is free and unlimited.
        None => (Plan::Active, FREE),
    };

    Ok(Authenticated {
        caller,
        plan,
        plan_label,
    })
}

/// Run `f` against the cached key set, fetching first if stale or forced.
async fn with_jwks<T>(env: &Env, force: bool, f: impl FnOnce(&Jwks) -> T) -> T {
    let now = worker::Date::now().as_millis() as i64;

    let fresh = CACHE.with_borrow(|cache| {
        cache
            .as_ref()
            .is_some_and(|c| !force && now - c.fetched_at_ms < JWKS_TTL_MS)
    });

    if !fresh && let Some(jwks) = load_jwks(env).await {
        CACHE.with_borrow_mut(|cache| {
            *cache = Some(CachedJwks {
                jwks,
                fetched_at_ms: now,
            });
        });
    }

    CACHE.with_borrow(|cache| match cache.as_ref() {
        Some(c) => f(&c.jwks),
        // A fetch that failed with nothing cached: every token becomes
        // UnknownKey, which fails closed. Refusing is right — serving requests
        // we cannot authenticate would be the alternative.
        None => f(&Jwks::new()),
    })
}

/// Fetch the key set from `apps/auth` **over a service binding** (D-031).
///
/// Never public HTTPS: nothing we control reaches anything else we control
/// over the internet.
async fn load_jwks(env: &Env) -> Option<Jwks> {
    let auth = env.service("FRESH_AUTH").ok()?;
    let request = Request::new("https://auth/api/auth/jwks", worker::Method::Get).ok()?;
    let mut response = auth.fetch_request(request).await.ok()?;
    let body = response.text().await.ok()?;
    Jwks::from_json(&body).ok()
}

/// Subjects revoked since their tokens were issued (D-045).
///
/// Fetched alongside the keys rather than queried per request. An empty list
/// on failure is deliberate and is the one place here that fails *open*: the
/// signature, expiry and audience checks have already run, so the exposure is
/// bounded by the token's remaining fifteen minutes — where failing closed
/// would mean an outage in `apps/auth` takes the whole API down with it.
async fn fetch_revocations(env: &Env) -> Revocations {
    let mut out = Revocations::new();
    let Ok(auth) = env.service("FRESH_AUTH") else {
        return out;
    };
    let Ok(request) = Request::new("https://auth/internal/revocations", worker::Method::Get) else {
        return out;
    };
    let Ok(mut response) = auth.fetch_request(request).await else {
        return out;
    };
    let Ok(body) = response.text().await else {
        return out;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
        return out;
    };

    if let Some(items) = parsed.get("revocations").and_then(|v| v.as_array()) {
        for item in items {
            let (Some(subject), Some(at)) = (
                item.get("subject").and_then(serde_json::Value::as_str),
                item.get("revokedAt").and_then(serde_json::Value::as_i64),
            ) else {
                continue;
            };
            out.revoke(subject, at);
        }
    }
    out
}

/// The workspace's plan, from `apps/auth` over the service binding.
///
/// Never from Stripe: a permission check that calls a third party is a
/// permission check that fails when that third party does (D-049).
///
/// Defaults to [`Plan::Active`] when `apps/auth` cannot be reached. Writes
/// continuing briefly for a workspace that has lapsed is a smaller harm than
/// an entire paying team going read-only because of an unrelated outage.
async fn fetch_plan(env: &Env, workspace_id: &str) -> (Plan, &'static str) {
    let Ok(auth) = env.service("FRESH_AUTH") else {
        return (Plan::Active, FREE);
    };
    let url = format!("https://auth/internal/workspace/{workspace_id}/plan");
    let Ok(request) = Request::new(&url, worker::Method::Get) else {
        return (Plan::Active, FREE);
    };
    let Ok(mut response) = auth.fetch_request(request).await else {
        return (Plan::Active, FREE);
    };
    let Ok(body) = response.text().await else {
        return (Plan::Active, FREE);
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
        return (Plan::Active, FREE);
    };

    match parsed.get("status").and_then(serde_json::Value::as_str) {
        // `none` is a workspace with no subscription: free, and writable.
        Some("none") => (Plan::Active, FREE),
        Some("active" | "trialing" | "incomplete") => (Plan::Active, "Pro"),
        Some("past_due") => (Plan::PastDue, "Past due"),
        Some("canceled" | "unpaid" | "incomplete_expired") => (Plan::ReadOnly, FREE),
        // An unrecognised status is new, not broken. Treating it as read-only
        // would lock out a paying team over a string we have not seen before.
        _ => (Plan::Active, FREE),
    }
}

/// What a workspace with no subscription is called.
const FREE: &str = "Free";

/// The status and body for a refusal.
///
/// `401` means *you are not who you say*; `403` means *you are, and may not*.
/// A client that cannot tell them apart cannot know whether refreshing its
/// token would help.
#[must_use]
pub(crate) fn refusal(error: &AuthError) -> (u16, String) {
    let (status, message) = match error {
        AuthError::Missing => (401, "a bearer token is required"),
        AuthError::Malformed | AuthError::BadClaims(_) => (401, "the token could not be read"),
        AuthError::UnknownKey { .. } | AuthError::BadSignature => (401, "the token is not valid"),
        AuthError::Expired => (401, "the token has expired"),
        AuthError::WrongAudience => (403, "this token was issued for a different service"),
        AuthError::Revoked => (401, "access was revoked"),
        AuthError::UnknownRole => (403, "the token carries a role this service does not know"),
    };
    (status, message.to_owned())
}

/// The display names behind a token's ids, from `apps/auth` over the service
/// binding (D-086).
///
/// A token carries `sub` and `org` and no names, deliberately: a name in a
/// token goes stale the moment somebody renames a workspace. But the
/// dashboard's rail says *Puru's workspace*, and `user` and `organization`
/// are `apps/auth`'s tables — this Worker never reads them directly (D-027,
/// D-028). So it asks.
///
/// Every failure is [`Identity::default`]: a sidebar missing a name is a
/// smaller harm than a 500 on the endpoint a client calls to find out whether
/// its token works at all.
#[derive(Default)]
pub(crate) struct Identity {
    pub(crate) user_name: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) workspace_name: Option<String>,
}

pub(crate) async fn fetch_identity(
    env: &Env,
    user_id: &str,
    workspace_id: Option<&str>,
) -> Identity {
    let Ok(auth) = env.service("FRESH_AUTH") else {
        return Identity::default();
    };
    let mut url = format!("https://auth/internal/identity?user={user_id}");
    if let Some(workspace) = workspace_id {
        url.push_str("&workspace=");
        url.push_str(workspace);
    }
    let Ok(request) = Request::new(&url, worker::Method::Get) else {
        return Identity::default();
    };
    let Ok(mut response) = auth.fetch_request(request).await else {
        return Identity::default();
    };
    let Ok(body) = response.text().await else {
        return Identity::default();
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Identity::default();
    };

    let string = |value: &serde_json::Value| value.as_str().map(std::string::ToString::to_string);
    Identity {
        user_name: parsed
            .get("user")
            .and_then(|u| u.get("name"))
            .and_then(string),
        email: parsed
            .get("user")
            .and_then(|u| u.get("email"))
            .and_then(string),
        workspace_name: parsed
            .get("workspace")
            .and_then(|w| w.get("name"))
            .and_then(string),
    }
}

/// Extract `Bearer <token>` from `?access_token=` on browser WebSocket
/// upgrades (`Upgrade: websocket`). Browser `new WebSocket(url)` cannot set
/// an `Authorization` header; ordinary REST HTTP requests still require the
/// header so tokens never appear in standard HTTP URLs.
fn websocket_query_bearer(req: &Request) -> Option<String> {
    let is_ws = req
        .headers()
        .get("upgrade")
        .ok()
        .flatten()
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let url = req.url().ok()?;
    query_bearer_for_upgrade(is_ws, url.query())
}

fn query_bearer_for_upgrade(is_ws_upgrade: bool, query: Option<&str>) -> Option<String> {
    if !is_ws_upgrade {
        return None;
    }
    let query = query?;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == "access_token" && !v.is_empty() {
            let decoded = percent_decode(v);
            if !decoded.is_empty() {
                return Some(format!("Bearer {decoded}"));
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websocket_upgrade_reads_access_token_query_param() {
        assert_eq!(
            query_bearer_for_upgrade(true, Some("foo=1&access_token=eyJ.abc.def")).as_deref(),
            Some("Bearer eyJ.abc.def")
        );
        assert_eq!(
            query_bearer_for_upgrade(true, Some("access_token=a%2Bb%2Fc%3D")).as_deref(),
            Some("Bearer a+b/c=")
        );
    }

    #[test]
    fn plain_http_requests_never_accept_query_tokens() {
        assert_eq!(
            query_bearer_for_upgrade(false, Some("access_token=eyJ.abc.def")),
            None
        );
    }

    #[test]
    fn empty_or_missing_access_token_is_rejected() {
        assert_eq!(query_bearer_for_upgrade(true, Some("access_token=")), None);
        assert_eq!(query_bearer_for_upgrade(true, None), None);
    }
}
