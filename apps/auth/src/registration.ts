/**
 * Making dynamic client registration accept the clients that actually exist.
 *
 * An agent harness is handed a URL and registers itself (RFC 7591) before any
 * human is involved. It then needs somewhere to receive the authorization
 * code, and a program with no domain has exactly one option: a loopback
 * listener on a port it just bound — `http://127.0.0.1:51734/callback`. RFC
 * 8252 §7.3 is explicit that this is *the* redirect for a native app.
 *
 * The problem is a default. OIDC Registration §2 says `application_type`
 * defaults to `"web"` when omitted, and a web client is required to use
 * https — so a loopback redirect from a client that did not declare itself
 * native is refused:
 *
 *     400 invalid_redirect_uri
 *     web clients require https redirect URIs on non-loopback hosts
 *
 * Measured against better-auth's provider on 2026-12-25: a registration with a
 * loopback redirect and no `application_type` is rejected; the identical body
 * with `application_type: "native"` is accepted. Harnesses overwhelmingly send
 * the former, because the field is optional and loopback is their only choice.
 *
 * So we infer it. When a registration declares no application type and *every*
 * redirect it asks for is one only a native client could use, it is a native
 * client, and we say so before the provider applies a default that contradicts
 * the request. This is reading the spec's own definition rather than relaxing
 * it: nothing here accepts a redirect that would otherwise be invalid, and a
 * client that names its type keeps the type it named.
 *
 * The alternative — telling every harness author to send one more field — is
 * what "we implemented something near the profile" looks like.
 */

/** Hosts RFC 8252 §7.3 reserves for a native app's loopback redirect. */
const LOOPBACK_HOSTS = new Set(["127.0.0.1", "::1", "[::1]", "localhost"]);

/**
 * Whether a redirect URI is one only a native client can use.
 *
 * Two shapes qualify: an http loopback listener, and a private-use scheme
 * (`com.example.app:/cb`). Both are native-only by RFC 8252 — a web client
 * cannot bind a port on the user's machine or register a URL scheme.
 */
function nativeOnlyRedirect(uri: string): boolean {
  let url: URL;
  try {
    url = new URL(uri);
  } catch {
    // Unparseable: not our call to make. Let the provider reject it with its
    // own error rather than inferring a type from something we cannot read.
    return false;
  }

  if (url.protocol === "http:") return LOOPBACK_HOSTS.has(url.hostname);
  // https is the web shape; everything else is a private-use scheme.
  return url.protocol !== "https:";
}

/**
 * Add `application_type: "native"` to a registration that omitted it and asks
 * only for redirects a native client would use. Returns the body unchanged in
 * every other case.
 *
 * Pure, so the rule is testable without a server: the middleware below is a
 * thin wrapper, and a test that drives `auth.handler()` directly would never
 * see the middleware at all.
 */
export function inferApplicationType<T>(body: T): T {
  if (typeof body !== "object" || body === null) return body;
  const record = stripFirstPartyClaim(body as Record<string, unknown>);

  // A client that named its type keeps it. We are filling a gap, not voting.
  if (record.application_type !== undefined) return record as T;

  const redirects = record.redirect_uris;
  if (!Array.isArray(redirects) || redirects.length === 0) return record as T;
  if (!redirects.every((uri) => typeof uri === "string" && nativeOnlyRedirect(uri))) {
    return record as T;
  }

  return { ...record, application_type: "native" } as T;
}

/**
 * Remove anything a registration might use to call itself first-party (D-089).
 *
 * `metadata` is not an RFC 7591 field and is where
 * `0003_first_party_client.sql` records that a client is one we shipped — the
 * marker the token exchange refuses to switch workspaces without. A
 * registration body that sets it would be a harness asserting its own
 * privilege, so the field never survives this function.
 *
 * Stripped rather than rejected: a client sending an unknown field has not
 * done anything wrong, and a 400 here would be a confusing answer to a
 * registration that is otherwise fine.
 */
function stripFirstPartyClaim(record: Record<string, unknown>): Record<string, unknown> {
  if (!("metadata" in record) && !("skip_consent" in record) && !("skipConsent" in record)) {
    return record;
  }
  const {
    metadata: _discarded,
    skip_consent: _discardedSkipConsentSnake,
    skipConsent: _discardedSkipConsentCamel,
    ...rest
  } = record;
  return rest;
}

/**
 * The registration endpoint, as a path suffix. Kept beside the rule so the
 * middleware and its test agree on what they are matching.
 */
export const REGISTRATION_PATH = "/api/auth/oauth2/register";

/**
 * Rewrite a registration request body in flight.
 *
 * Returns the original request when there is nothing to change, so the common
 * path does not pay for a clone or re-serialise. A body we cannot parse is
 * passed through untouched: the provider's error message is better than
 * anything we would invent, and a malformed registration is its business.
 */
export async function normalizeRegistration(request: Request): Promise<Request> {
  if (request.method !== "POST") return request;
  if (new URL(request.url).pathname !== REGISTRATION_PATH) return request;
  if (!(request.headers.get("content-type") ?? "").includes("application/json")) return request;

  const text = await request.clone().text();
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return request;
  }

  const inferred = inferApplicationType(parsed);
  if (inferred === parsed) return request;

  return new Request(request, { body: JSON.stringify(inferred) });
}
