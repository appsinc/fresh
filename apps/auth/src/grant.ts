/**
 * Which workspace, and which role, an agent is being given.
 *
 * Two things need this answer and they must not be able to disagree: the
 * consent screen, which tells a person what they are about to allow, and the
 * access token, which decides what the agent can actually do. A screen that
 * names one workspace while the token carries another is not a consent screen,
 * it is a decoration. So both read from here.
 *
 * `apps/api` takes `(user, workspace, role)` straight from the token claims and
 * authorizes against the same role table a browser request uses (D-044) — the
 * token is not a second permission system, it is the same one with the subject
 * named in it. An access token minted without `org` and `role` reaches
 * `Caller { role: None }`, which `crates/apiauth` reads as *personal context,
 * no workspace to have a role in* and permits unconditionally. That is correct
 * for a personal file and wrong for a workspace, so these claims are not
 * decoration either.
 */

import type { Pool } from "pg";

/** The workspace an agent acts in, and the role it inherits from its user. */
export type Grant = {
  /** Workspace id, the token's `org` claim. */
  workspaceId: string;
  /** Workspace display name. For the consent screen; never in a token. */
  workspaceName: string;
  /** The user's stored role in that workspace, the token's `role` claim. */
  role: string;
};

/**
 * The workspace this grant applies to.
 *
 * The session's active workspace when there is one, because that is the
 * workspace the person was last looking at and the one they will assume they
 * are granting. Otherwise their earliest membership, which is the personal
 * workspace created at sign-up (D-046).
 *
 * The active workspace is **re-checked against `member`** rather than trusted:
 * a session can outlive a membership, and a stale `activeOrganizationId` would
 * otherwise mint a token naming a workspace the user was removed from.
 *
 * Returns `null` when the user is a member of nothing at all. No workspace
 * means no grant to make, and a caller must treat that as a refusal rather
 * than as a personal context — an agent asking for a workspace it cannot name
 * is not the same as a user opening their own file.
 */
export async function grantFor(
  pool: Pool,
  userId: string,
  sessionId?: string,
): Promise<Grant | null> {
  if (sessionId) {
    const { rows } = await pool.query<Grant>(
      `SELECT m."organizationId" AS "workspaceId", o.name AS "workspaceName", m.role
         FROM session s
         JOIN member m
           ON m."organizationId" = s."activeOrganizationId" AND m."userId" = s."userId"
         JOIN organization o ON o.id = m."organizationId"
        WHERE s.id = $1 AND s."userId" = $2`,
      [sessionId, userId],
    );
    if (rows[0]) return rows[0];
  }

  // Earliest membership. `id` breaks a tie so the answer is stable: two
  // memberships created in the same transaction share a timestamp, and a
  // grant that picks a different workspace on each call would make the
  // consent screen unreproducible.
  const { rows } = await pool.query<Grant>(
    `SELECT m."organizationId" AS "workspaceId", o.name AS "workspaceName", m.role
       FROM member m
       JOIN organization o ON o.id = m."organizationId"
      WHERE m."userId" = $1
      ORDER BY m."createdAt" ASC, m.id ASC
      LIMIT 1`,
    [userId],
  );
  return rows[0] ?? null;
}

/**
 * What the consent screen calls a role.
 *
 * The screen is read by a designer deciding whether to let a coding agent into
 * their work, not by somebody who knows our role table, so it says what the
 * role lets the agent *do*. D-022's rule for the editor — our words, not the
 * implementation's — is the same rule here.
 */
export function roleSentence(role: string): string {
  switch (role) {
    case "owner":
      return "full access, including billing and members";
    case "admin":
      return "edit files and manage members";
    case "member":
      return "edit files";
    case "viewer":
      return "read files, without editing them";
    default:
      // An unknown role is not a reason to show nothing, but it is a reason
      // not to guess what it permits.
      return role;
  }
}
