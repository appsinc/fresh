/**
 * Revocation that does not wait for a token to expire (D-045).
 *
 * `apps/api` verifies tokens locally and never calls here per request, which
 * is what keeps an MCP tool call to a signature check. The cost is that a role
 * change takes up to the token's fifteen minutes to apply — fine for a
 * demotion, not fine for *removing somebody*.
 *
 * So the cases that cannot wait write a row here, and `apps/api` reads the set
 * alongside the signing keys. The short TTL is then a performance
 * optimisation rather than the only thing standing between a removed
 * colleague and the files.
 */

import type { Pool } from "pg";

export type Revocation = { subject: string; revokedAt: number };

/**
 * Refuse every token for `subject` issued at or before now.
 *
 * Upserts, because being removed twice is not an error and the second removal
 * is the one that should stand.
 */
export async function revoke(
  pool: Pool,
  subjectType: "user" | "organization",
  subjectId: string,
  reason: string,
): Promise<void> {
  await pool.query(
    `INSERT INTO revocation (id, subject_type, subject_id, revoked_at, reason)
     VALUES ($1, $2, $3, now(), $4)
     ON CONFLICT (subject_type, subject_id)
     DO UPDATE SET revoked_at = now(), reason = EXCLUDED.reason`,
    [crypto.randomUUID(), subjectType, subjectId, reason],
  );
}

/**
 * Clear a revocation, so a re-invited person works immediately.
 *
 * Without this, somebody removed and added back would be locked out until
 * their old revocation aged past their new token — which is not a wait anybody
 * could explain to them.
 */
export async function unrevoke(
  pool: Pool,
  subjectType: "user" | "organization",
  subjectId: string,
): Promise<void> {
  await pool.query(`DELETE FROM revocation WHERE subject_type = $1 AND subject_id = $2`, [
    subjectType,
    subjectId,
  ]);
}

/**
 * Every live revocation, for `apps/api` to cache.
 *
 * Bounded by how long a token lives: a revocation older than the longest
 * possible token is dead weight, because every token it could refuse has
 * expired on its own. Without this the list grows forever and the cache with
 * it.
 */
export async function liveRevocations(pool: Pool, maxTokenAgeSecs = 900): Promise<Revocation[]> {
  const { rows } = await pool.query<{ subject_id: string; revoked_at: Date }>(
    `SELECT subject_id, revoked_at
       FROM revocation
      WHERE revoked_at > now() - ($1 || ' seconds')::interval
      ORDER BY revoked_at DESC`,
    [String(maxTokenAgeSecs)],
  );
  return rows.map((r) => ({
    subject: r.subject_id,
    revokedAt: Math.floor(r.revoked_at.getTime() / 1000),
  }));
}
