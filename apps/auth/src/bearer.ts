/**
 * Who is calling, when the caller is holding an access token rather than a
 * cookie (D-089).
 *
 * The desktop app has no cookie jar. It completes the same OAuth 2.1 flow an
 * agent harness does and then calls with `Authorization: Bearer <jwt>` — so the
 * workspace endpoints need a way to turn that header into a user, and the
 * switch needs to know **which client** is asking.
 *
 * # Why the signature and not a stored row
 *
 * The first version of this file looked the token up in `oauthAccessToken` by
 * its hash, on the reasoning that the row carries what a signature cannot:
 * revocation, the client, the session. **There is no row.** The provider
 * persists *opaque* access tokens and signs *JWT* ones
 * (`createJwtAccessToken` vs `createOpaqueAccessToken`), and ours are JWTs —
 * which is the entire point of D-045, because it is what lets `apps/api` verify
 * without a database. So every lookup returned nothing and every endpoint
 * answered 401. Caught by a test that drove the real flow; nothing about the
 * code read as wrong.
 *
 * So this verifies the signature, from the public keys in our own `jwks` table,
 * and then reads the two things the token cannot carry truthfully — whether the
 * client is one we shipped, and whether the subject has been revoked — out of
 * the database beside it.
 *
 * # What it checks
 *
 * Signature, issuer, expiry, and revocation. Deliberately **not** the audience:
 * the audience of this token is `apps/api`, which is the resource server, and
 * refusing it here because it is not addressed to the authorization server
 * would refuse every token the desktop holds. What stops this being a hole is
 * that these endpoints read and write *this* app's own tables for the token's
 * own subject, and grant nothing to anybody else.
 */

import type { Pool } from "pg";
import { createLocalJWKSet, jwtVerify, type JSONWebKeySet } from "jose";
import type { Env } from "./env";

/** The caller behind an access token. */
export interface TokenCaller {
  userId: string;
  /** The OAuth client the token was issued to. */
  clientId: string;
  /** Whether that client is one we shipped, rather than one that registered. */
  firstParty: boolean;
}

/** The token out of an `Authorization` header, or `null`. */
export function bearerToken(header: string | null | undefined): string | null {
  if (!header) return null;
  const [scheme, ...rest] = header.trim().split(/\s+/);
  if (!scheme || scheme.toLowerCase() !== "bearer") return null;
  const token = rest.join(" ").trim();
  return token.length > 0 ? token : null;
}

/**
 * The public half of every signing key, as a JWKS.
 *
 * Read per call rather than cached: these endpoints are reached a handful of
 * times per sign-in, and a cached key set is how a rotated key becomes an
 * outage nobody can reproduce. `db()` is deliberately not memoised for the
 * same reason (see its comment, and the bug it records).
 */
async function keySet(pool: Pool): Promise<JSONWebKeySet> {
  const { rows } = await pool.query<{ id: string; publicKey: string }>(
    `SELECT id, "publicKey" FROM jwks ORDER BY "createdAt" DESC`,
  );
  return {
    keys: rows.flatMap((row) => {
      try {
        // better-auth stores the public JWK as JSON and the `kid` as the row
        // id; the header names the latter, so they have to be stitched here.
        return [{ ...(JSON.parse(row.publicKey) as Record<string, unknown>), kid: row.id }];
      } catch {
        // One unreadable row must not make every token unverifiable.
        return [];
      }
    }),
  };
}

/**
 * Resolve an `Authorization` header to the caller, or `null`.
 *
 * `null` for every reason: no header, the wrong scheme, a bad signature, an
 * expired token, a revoked subject, a disabled client. They are deliberately
 * one outcome — the caller answers `401` and says nothing about which, because
 * telling an attacker that a token *was* real is telling them something.
 */
export async function callerFor(
  pool: Pool,
  env: Env,
  header: string | null | undefined,
): Promise<TokenCaller | null> {
  const token = bearerToken(header);
  if (!token) return null;

  let payload: Record<string, unknown>;
  try {
    const verified = await jwtVerify(token, createLocalJWKSet(await keySet(pool)), {
      issuer: env.BETTER_AUTH_URL,
    });
    payload = verified.payload as Record<string, unknown>;
  } catch {
    // Bad signature, unknown key, expired, wrong issuer — `jose` checks all
    // four and they are all the same answer here.
    return null;
  }

  const userId = typeof payload.sub === "string" ? payload.sub : null;
  // `client_id` is the RFC 9068 claim; `azp` is what OIDC calls the same thing,
  // and the provider emits both. Reading either means a change to one of them
  // upstream does not silently make every caller anonymous.
  const clientId =
    typeof payload.client_id === "string"
      ? payload.client_id
      : typeof payload.azp === "string"
        ? payload.azp
        : null;
  if (!userId || !clientId) return null;

  // Issued-at, for the revocation window. A token with no `iat` cannot be
  // placed relative to a revocation, so it fails closed.
  const issuedAt = typeof payload.iat === "number" ? payload.iat : null;
  if (issuedAt === null) return null;

  const { rows } = await pool.query<{ firstParty: boolean | null; revoked: boolean }>(
    `SELECT (c.metadata->>'firstParty')::boolean AS "firstParty",
            EXISTS (
              SELECT 1 FROM revocation r
               WHERE r.subject_id IN ($2, COALESCE($3, ''))
                 AND r.revoked_at >= to_timestamp($4)
            ) AS revoked
       FROM "oauthClient" c
      WHERE c."clientId" = $1 AND c.disabled IS NOT TRUE`,
    [clientId, userId, typeof payload.org === "string" ? payload.org : null, issuedAt],
  );

  const row = rows[0];
  // No row: a client that was deleted or disabled since the token was minted.
  if (!row) return null;
  // The case a signature check cannot catch, and the reason this talks to the
  // database at all: a valid signature on a token whose subject was revoked.
  if (row.revoked) return null;

  return { userId, clientId, firstParty: row.firstParty === true };
}
