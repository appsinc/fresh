/**
 * The names behind the ids in a token.
 *
 * A token carries `sub`, `org` and `role` — ids, because a name in a token is
 * a name that goes stale the moment somebody renames a workspace, and because
 * claims are forwarded further than we can see. But the dashboard's rail says
 * *Puru Dahal* and *Puru's workspace*, and `apps/api` cannot read `user` or
 * `organization` to find out: those are this app's tables (D-027, D-028).
 *
 * So it asks, over the service binding, and this is what answers (D-086).
 */

import type { Pool } from "pg";

export interface Identity {
  user: { id: string; name: string; email: string; image: string | null } | null;
  workspace: { id: string; name: string; slug: string } | null;
}

/**
 * The display name of a user, and of the workspace they are acting in.
 *
 * Both halves are independently nullable rather than throwing: a caller with
 * no workspace is a personal context, and an id that resolves to nothing is a
 * row that was deleted between the token being minted and this being asked.
 * Neither is a reason to fail a request whose actual job is drawing a sidebar.
 */
export async function identityFor(
  pool: Pool,
  userId: string,
  workspaceId?: string | null,
): Promise<Identity> {
  const [user, workspace] = await Promise.all([
    pool
      .query<{ id: string; name: string; email: string; image: string | null }>(
        `SELECT id, name, email, image FROM "user" WHERE id = $1`,
        [userId],
      )
      .then((r) => r.rows[0] ?? null),
    workspaceId
      ? pool
          .query<{ id: string; name: string; slug: string }>(
            `SELECT id, name, slug FROM organization WHERE id = $1`,
            [workspaceId],
          )
          .then((r) => r.rows[0] ?? null)
      : Promise.resolve(null),
  ]);

  return { user, workspace };
}

/**
 * Initials for an avatar, from whatever the provider gave us.
 *
 * Here rather than in the shell because both shells draw the same rail, and a
 * person whose GitHub name is one word should not become `PP` in one client
 * and `P` in the other.
 */
export function initials(name: string, email: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length >= 2) return (words[0]![0]! + words[1]![0]!).toUpperCase();
  if (words.length === 1) return words[0]!.slice(0, 2).toUpperCase();
  return (email.trim()[0] ?? "?").toUpperCase();
}
