/**
 * The desktop app as a **named, first-party** OAuth client (D-089).
 *
 * # Why this exists
 *
 * Switching workspaces re-mints an access token with a different `org` claim,
 * and that has to be refused for an agent's token: its consent screen named one
 * workspace, and `grant.ts` says plainly that a screen naming one workspace
 * while the token carries another is not a consent screen.
 *
 * The exchange cannot tell them apart by inspection. Both register dynamically
 * (RFC 7591), both ask for a loopback redirect, and a harness can claim any
 * `client_name` it likes — `Fresh for macOS` included. **Anything a
 * registration body can assert is something an attacker can assert.**
 *
 * So the marker is a row only this file writes. `metadata` is not a
 * registration field, and `registration.ts` strips it from any body that tries,
 * which makes `metadata->>'firstParty'` true for exactly the client we ship and
 * for nothing that registered itself.
 *
 * A fixed client id is also why `oauthClient` stops growing a row per launch:
 * production had nine rows for one application before this.
 *
 * # Why at runtime rather than in a migration
 *
 * A client is useless until it is linked to the resource its tokens are for —
 * without the row in `oauthClientResource`, `authorize` answers
 * `invalid_target: client … is not linked to resource(s) …` and the flow ends
 * at the first redirect. That link is keyed by the resource *identifier*, which
 * is `${API_URL}/mcp` — an environment value a migration cannot know, and the
 * reason the resource row itself is created at boot by the provider rather than
 * by SQL. So this runs where the environment is in hand, and is idempotent so
 * that running it often costs nothing but is always correct.
 *
 * # Why the id is public
 *
 * This is a public client: it holds no secret, `tokenEndpointAuthMethod` is
 * `none`, and PKCE is what makes the flow safe (RFC 8252). Shipping the id in
 * the binary is the documented shape for a native app, not a leak. **Being
 * first-party buys no authority beyond switching workspaces** — every route is
 * still authorized by the user's own role.
 */

import type { Pool } from "pg";
import type { Env } from "./env";

/**
 * The client id `apps/desktop` is built with.
 *
 * Changing it orphans every installed copy of the app, so it is a constant in
 * two places on purpose — here and `apps/desktop/src/auth.rs` — with a test on
 * each side asserting the literal.
 */
export const FIRST_PARTY_CLIENT_ID = "FreshDesktopFirstPartyClient0001";

/**
 * The client id `apps/web` is built with.
 *
 * Kept as a fixed constant so the browser editor shares the same first-party
 * workspace switching privileges as desktop without registering a new client
 * per session.
 */
export const FIRST_PARTY_WEB_CLIENT_ID = "FreshWebFirstPartyClient00000001";

/** The row ids. Fixed, so the upserts below have something to conflict on. */
const ROW_ID = "frsh1stpartydesktop0000000000000";
const WEB_ROW_ID = "frsh1stpartyweb00000000000000000";

/**
 * One registered redirect, and **any loopback port authorizes against it**.
 *
 * Measured, and `apps/desktop/src/auth.rs` depends on it: registering `:51734`
 * and authorizing `:51735` both reach the sign-in page with the redirect
 * carried through (RFC 8252 §7.3). So one row covers every ephemeral port the
 * app binds, and the app never has to hold a port open or register again.
 */
const REDIRECT = "http://127.0.0.1:51734/callback";

/**
 * Make sure the first-party client exists and can reach the API.
 *
 * Idempotent in both halves, because it runs on a request path: the client row
 * is an upsert, and each resource link is `ON CONFLICT DO NOTHING`.
 *
 * Resources are linked for both identifiers `apps/api` accepts — the REST
 * origin and the MCP endpoint (RFC 8707) — but only where the provider has
 * actually created the resource row, which is why this selects from
 * `oauthResource` rather than inserting identifiers of its own. A link to a
 * resource that does not exist is a foreign key away from being a 500 at
 * sign-in.
 */
export async function ensureFirstPartyClient(pool: Pool, env: Env): Promise<void> {
  await pool.query(
    `INSERT INTO "oauthClient" (
       id, "clientId", disabled, "skipConsent", scopes, "clientCredentialsScopes",
       "createdAt", "updatedAt", name, "redirectUris",
       "tokenEndpointAuthMethod", "applicationType", "grantTypes", "responseTypes",
       "dpopBoundAccessTokens", metadata
     ) VALUES (
       $1, $2, FALSE, TRUE,
       '["openid", "profile", "email", "offline_access"]'::jsonb, '[]'::jsonb,
       now(), now(), 'Fresh for macOS', $3::jsonb,
       'none', 'native',
       '["authorization_code", "refresh_token"]'::jsonb, '["code"]'::jsonb,
       FALSE, '{"firstParty": true}'::jsonb
     )
     ON CONFLICT (id) DO UPDATE
       SET metadata = EXCLUDED.metadata,
           disabled = FALSE,
           "skipConsent" = TRUE,
           "redirectUris" = EXCLUDED."redirectUris",
           "updatedAt" = now()`,
    [ROW_ID, FIRST_PARTY_CLIENT_ID, JSON.stringify([REDIRECT])],
  );

  // `resourceId` holds the resource **identifier**, not the resource row's id
  // (easy to get wrong because the column is named like a foreign key and the
  // two are different strings).
  const resources = [env.API_URL, `${env.API_URL}/mcp`];
  await pool.query(
    `INSERT INTO "oauthClientResource" (id, "clientId", "resourceId", "createdAt")
     SELECT substr(md5($1 || r.identifier), 1, 32), $1, r.identifier, now()
       FROM "oauthResource" r
      WHERE r.identifier = ANY($2::text[]) AND r.disabled IS NOT TRUE
     ON CONFLICT (id) DO NOTHING`,
    [FIRST_PARTY_CLIENT_ID, resources],
  );

  // First-party public PKCE client for the browser editor (`apps/web`).
  // `@better-auth/oauth-provider` accepts only `"web"` or `"native"` for
  // `applicationType`, and rejects `http:` loopback redirects when
  // `applicationType` is `"web"`. Using `"native"` allows exact-match HTTPS
  // redirects (`env.APP_URL`) alongside local dev loopback redirects on `:8800`
  // while still enforcing PKCE because `tokenEndpointAuthMethod` is `"none"`.
  const appBase = env.APP_URL?.replace(/\/+$/, "");
  const webRedirects = Array.from(
    new Set(
      [
        appBase,
        appBase ? `${appBase}/` : "",
        "http://127.0.0.1:8800/",
        "http://localhost:8800/",
      ].filter(Boolean),
    ),
  );

  await pool.query(
    `INSERT INTO "oauthClient" (
       id, "clientId", disabled, "skipConsent", scopes, "clientCredentialsScopes",
       "createdAt", "updatedAt", name, "redirectUris",
       "tokenEndpointAuthMethod", "applicationType", "grantTypes", "responseTypes",
       "dpopBoundAccessTokens", metadata
     ) VALUES (
       $1, $2, FALSE, TRUE,
       '["openid", "profile", "email", "offline_access"]'::jsonb, '[]'::jsonb,
       now(), now(), 'Fresh for Web', $3::jsonb,
       'none', 'native',
       '["authorization_code", "refresh_token"]'::jsonb, '["code"]'::jsonb,
       FALSE, '{"firstParty": true}'::jsonb
     )
     ON CONFLICT (id) DO UPDATE
       SET metadata = EXCLUDED.metadata,
           disabled = FALSE,
           "skipConsent" = TRUE,
           name = EXCLUDED.name,
           "redirectUris" = EXCLUDED."redirectUris",
           "tokenEndpointAuthMethod" = EXCLUDED."tokenEndpointAuthMethod",
           "applicationType" = EXCLUDED."applicationType",
           "updatedAt" = now()`,
    [WEB_ROW_ID, FIRST_PARTY_WEB_CLIENT_ID, JSON.stringify(webRedirects)],
  );

  await pool.query(
    `INSERT INTO "oauthClientResource" (id, "clientId", "resourceId", "createdAt")
     SELECT substr(md5($1 || r.identifier), 1, 32), $1, r.identifier, now()
       FROM "oauthResource" r
      WHERE r.identifier = ANY($2::text[]) AND r.disabled IS NOT TRUE
     ON CONFLICT (id) DO NOTHING`,
    [FIRST_PARTY_WEB_CLIENT_ID, resources],
  );
}
