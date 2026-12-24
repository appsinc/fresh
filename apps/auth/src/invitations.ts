/**
 * Invitations that outlive the account they were sent to.
 *
 * An invitation is addressed to an **email**, not to a user, so it is already
 * durable: inviting somebody who has never heard of us writes a row keyed by
 * their address, and that row is still there when they sign up. The failure
 * this guards against is not losing the row — it is nobody ever looking at it
 * again, which is the most common way team onboarding quietly breaks (D-046).
 *
 * Deliberately **not** auto-joining on sign-up. Someone who happens to sign up
 * with an address that has a pending invitation has not agreed to anything,
 * and silently placing a person inside somebody else's workspace is a
 * surprise in the wrong direction. The invitation is surfaced; accepting it
 * stays an act.
 */

import type { Pool } from "pg";
import { roleLabel } from "./seats";

export type PendingInvitation = {
  id: string;
  workspaceId: string;
  workspaceName: string;
  /** The product label — "Can edit", never "admin" (D-048). */
  role: string;
  invitedBy: string;
  expiresAt: Date;
};

/**
 * Every live invitation for an address.
 *
 * Case-insensitive, because an address typed into an invite box rarely matches
 * the casing of the one used to sign up, and an invitation that does not match
 * is an invitation that was lost.
 */
export async function pendingFor(pool: Pool, email: string): Promise<PendingInvitation[]> {
  const { rows } = await pool.query<{
    id: string;
    organizationId: string;
    name: string;
    role: string | null;
    inviter: string;
    expiresAt: Date;
  }>(
    `SELECT i.id,
            i."organizationId",
            o.name,
            i.role,
            COALESCE(u.name, u.email) AS inviter,
            i."expiresAt"
       FROM invitation i
       JOIN organization o ON o.id = i."organizationId"
       JOIN "user" u ON u.id = i."inviterId"
      WHERE lower(i.email) = lower($1)
        AND i.status = 'pending'
        AND i."expiresAt" > now()
      ORDER BY i."expiresAt" ASC`,
    [email],
  );

  return rows.map((r) => ({
    id: r.id,
    workspaceId: r.organizationId,
    workspaceName: r.name,
    role: roleLabel(r.role ?? "member"),
    invitedBy: r.inviter,
    expiresAt: r.expiresAt,
  }));
}

/** Whether an address has anything waiting, for the sign-in redirect to check. */
export async function hasPending(pool: Pool, email: string): Promise<boolean> {
  return (await pendingFor(pool, email)).length > 0;
}
