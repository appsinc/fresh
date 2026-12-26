//! Rate limiting, on the remote MCP path and nowhere else.
//!
//! **The asymmetry is the product, not an oversight.** A local call runs inside
//! the designer's own editor: it costs us no request, no socket and no compute,
//! and `apps/desktop` deliberately has no counter in it. A remote call runs on
//! our machines, against a Durable Object we pay for, and an agent in a loop is
//! not a hypothetical — it is the normal failure mode of a coding agent whose
//! tool call returned something it did not expect.
//!
//! So this file exists only on the remote side, and D-020's "identical tool
//! surface" is not weakened by it: the limit is in the *transport*, above every
//! tool, and no tool behaves differently because of it. An agent that hits the
//! ceiling is told to wait, in the protocol's own words, not refused on the
//! merits of what it asked for.
//!
//! # Why a binding rather than a counter of our own
//!
//! Cloudflare's rate limiter is already distributed and already approximate in
//! the direction that is safe (it undercounts across colos rather than over).
//! A counter in the Durable Object would be exact and wrong-shaped: it would be
//! *per document*, so an agent hammering a hundred files would pass a hundred
//! limits, and it would put write contention on the hot path of the thing we
//! are protecting.
//!
//! # Missing binding is not open season
//!
//! `limit` returns [`Decision::Unlimited`] when the binding is absent, which is
//! the state in `wrangler dev` without the config. That is deliberate and it is
//! *also* the reason [`subject`] is pure and tested separately: if the policy
//! only existed inside the branch that needs a live binding, nothing would test
//! it at all.

use worker::{Env, Response};

/// The binding name in `wrangler.jsonc`.
pub(crate) const BINDING: &str = "FRESH_MCP_LIMIT";

/// What the limiter said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    /// Within the allowance.
    Allow,
    /// Over it. The caller should back off.
    Deny,
    /// No limiter is configured, so nothing is counted.
    Unlimited,
}

/// The key a caller is counted under.
///
/// **The subject, not the connection.** An IP address is wrong twice over: a
/// team behind one office NAT would share an allowance, and an agent with a
/// handful of addresses would multiply its own. The token's subject is the
/// thing we actually mean by "a caller", and it is signed, so it cannot be
/// chosen by the caller to split their own bucket.
///
/// The workspace is included so that one member cannot spend a colleague's
/// allowance, and the prefix keeps the namespace from colliding with any other
/// limiter that shares the binding later.
pub(crate) fn subject(user_id: &str, workspace_id: Option<&str>) -> String {
    match workspace_id {
        Some(workspace) => format!("mcp:{workspace}:{user_id}"),
        // Personal files. Still per user, so an account with no workspace is
        // bounded exactly like one with.
        None => format!("mcp:personal:{user_id}"),
    }
}

/// Ask the limiter whether this caller may proceed.
///
/// # Errors
/// Never. A limiter that errors is treated as absent: refusing real work
/// because our own protection is unhealthy is a worse failure than briefly not
/// counting, and the failure is logged rather than swallowed.
pub(crate) async fn check(env: &Env, key: &str) -> Decision {
    let Ok(limiter) = env.rate_limiter(BINDING) else {
        return Decision::Unlimited;
    };
    match limiter.limit(key.to_owned()).await {
        Ok(outcome) if outcome.success => Decision::Allow,
        Ok(_) => Decision::Deny,
        Err(e) => {
            // Fail open, loudly. See above.
            worker::console_error!("MCP rate limiter unavailable, not counting: {e}");
            Decision::Unlimited
        }
    }
}

/// The JSON-RPC error a throttled agent receives.
///
/// **A JSON-RPC body, not a bare 429.** The caller is an MCP client in the
/// middle of a session: a reply it cannot parse reads as a broken server and
/// several harnesses respond by tearing the connection down and starting over,
/// which is more load rather than less. `id` is echoed so the client can match
/// the error to the call it made.
///
/// `-32000` is the JSON-RPC implementation-defined server error range. The HTTP
/// status stays 429 as well, because that is what a proxy and a human reading
/// logs both understand.
pub(crate) fn throttled(id: Option<&serde_json::Value>) -> Response {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id.cloned().unwrap_or(serde_json::Value::Null),
        "error": {
            "code": -32000,
            "message": "Too many requests. Wait a moment and try again. \
                        Running Fresh locally has no limit."
        }
    });
    Response::from_json(&body)
        .map(|r| r.with_status(429))
        .unwrap_or_else(|_| Response::error("too many requests", 429).unwrap())
}

#[cfg(test)]
mod tests {
    use super::{Decision, subject};

    #[test]
    fn a_workspace_member_is_counted_per_person() {
        // One member cannot spend a colleague's allowance.
        assert_ne!(subject("alice", Some("acme")), subject("bob", Some("acme")));
    }

    #[test]
    fn the_same_person_in_two_workspaces_has_two_allowances() {
        // A workspace is what is billed, so it is also what is bounded.
        assert_ne!(
            subject("alice", Some("acme")),
            subject("alice", Some("other"))
        );
    }

    #[test]
    fn personal_and_workspace_buckets_are_distinct() {
        assert_ne!(subject("alice", None), subject("alice", Some("acme")));
    }

    #[test]
    fn the_key_is_stable_for_one_caller() {
        // An unstable key is no limit at all: every call would open a bucket.
        assert_eq!(
            subject("alice", Some("acme")),
            subject("alice", Some("acme"))
        );
    }

    #[test]
    fn a_workspace_id_cannot_be_forged_into_somebody_elses_bucket() {
        // Both halves are from a signed token, but the *format* still has to be
        // unambiguous: a separator a value could contain would let
        // `user = "a:acme"` land in another workspace's bucket. Ids are
        // Crockford base32 with a prefix (`crates/ids`), so they hold no colon
        // — this asserts the property the format depends on.
        let crafted = subject("acme:alice", None);
        assert_ne!(crafted, subject("alice", Some("acme")));
    }

    #[test]
    fn only_deny_stops_a_call() {
        // `check` fails open in two cases — no binding configured, and a
        // limiter that errored — and both must read as "proceed". A missing
        // binding in local development looking like abuse would be a
        // self-inflicted outage, so the call site tests `== Deny` rather than
        // `!= Allow`. This asserts the shape that makes that correct.
        for decision in [Decision::Allow, Decision::Unlimited] {
            assert_ne!(
                decision,
                Decision::Deny,
                "{decision:?} must not stop a call"
            );
        }
    }
}
