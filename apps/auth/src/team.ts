/**
 * Members and invitations, for a caller holding an access token.
 *
 * # Why these are not better-auth's own routes
 *
 * The organization plugin already serves `/api/auth/organization/invite-member`
 * and the rest, and they resolve the caller from a **session cookie**. The
 * desktop app has no cookie jar — it holds an OAuth JWT (D-089) — so those
 * routes answer 401 for the one client that needs them most. These are the
 * same operations behind `bearer.ts`, exactly as `/workspaces` and
 * `/workspaces/:id/members` already are.
 *
 * # What is shared with the plugin, and what is not
 *
 * **Accepting** an invitation stays the plugin's. That is the path with the
 * seat-sync hooks and the revocation handling on it (`auth.ts`), it happens
 * in a browser where a session exists, and duplicating it would mean two
 * implementations of the only step that changes who can read what.
 *
 * Creating, listing and cancelling are rows plus an email, and they are here.
 * The email is the same template and the same sender the plugin uses, so an
 * invitation from the app and one from the web are the same invitation.
 *
 * # Who may do what
 *
 * Owners and admins manage the team. A member or a viewer may read it and
 * nothing else — `roles.ts` is the source for that, not a list here. An owner
 * cannot be removed or demoted through this surface at all: losing the last
 * owner is how a workspace becomes unadministrable, and the check for "is
 * this the last one" is a race we decline to run.
 */

import type { Pool } from "pg";
import type { Sender } from "./email/send";
import { sendQuietly } from "./email/send";
import { workspaceInvitationEmail } from "./email/mail";
import { roleLabel, ROLES, type Role } from "./seats";

/** A pending invitation, as the app lists one. */
export type Invitation = {
  id: string;
  email: string;
  role: string;
  roleLabel: string;
  /** Unix seconds, like every other time this app hands the desktop. */
  expiresAt: number;
  invitedBy: string;
};

/** What a caller may do with the team, given their role in it. */
export type TeamPermission = {
  manage: boolean;
  /**
   * Roles this caller may hand out, **with the words for them**. Never
   * `owner`.
   *
   * The label travels with the id because the client must not own a second
   * copy of the mapping. It did, briefly, and disagreed: the app offered
   * "Can edit" for `member`, which this app calls "Can comment", so picking
   * it granted a role other than the one the person read (D-048).
   */
  grantable: { id: Role; label: string }[];
};

/**
 * **Owners and admins manage; everyone else reads.**
 *
 * `owner` is absent from `grantable` on purpose. Transferring ownership is a
 * different operation from inviting a colleague — it should be deliberate,
 * confirmed, and is not part of this surface.
 */
export function permissionFor(role: string | null): TeamPermission {
  const manage = role === "owner" || role === "admin";
  const grantable: Role[] = manage ? ["admin", "member", "viewer"] : [];
  return { manage, grantable: grantable.map((id) => ({ id, label: roleLabel(id) })) };
}

/** Pending invitations, newest first. */
export async function listInvitations(pool: Pool, organizationId: string): Promise<Invitation[]> {
  const { rows } = await pool.query<{
    id: string;
    email: string;
    role: string | null;
    expiresAt: Date;
    inviterName: string | null;
    inviterEmail: string;
  }>(
    `SELECT i.id,
            i.email,
            i.role,
            i."expiresAt",
            u.name  AS "inviterName",
            u.email AS "inviterEmail"
       FROM invitation i
       JOIN "user" u ON u.id = i."inviterId"
      WHERE i."organizationId" = $1
        AND i.status = 'pending'
        AND i."expiresAt" > now()
      ORDER BY i."createdAt" DESC`,
    [organizationId],
  );
  return rows.map((r) => ({
    id: r.id,
    email: r.email,
    role: r.role ?? "member",
    roleLabel: roleLabel(r.role ?? "member"),
    expiresAt: Math.floor(r.expiresAt.getTime() / 1000),
    invitedBy: r.inviterName || r.inviterEmail,
  }));
}

export type InviteOutcome =
  // `emailed` is false when the row was written and the mail was not sent.
  // Surfaced rather than hidden: the person who invited somebody is the only
  // one who can tell them another way, and they can only do that if we say so.
  | { ok: true; emailed: boolean; invitation: Invitation }
  | { ok: false; status: 400 | 403 | 409; error: string };

/**
 * Invite somebody, or report why not.
 *
 * Refuses, in this order: a role the caller may not grant, an address that is
 * already a member, and an address that already has an invitation open.
 * **Each is a different sentence**, because "could not invite" sends a person
 * to support and "they are already in this workspace" does not.
 */
export async function invite(
  pool: Pool,
  send: Sender,
  appUrl: string,
  args: {
    organizationId: string;
    workspaceName: string;
    inviterId: string;
    inviterName: string;
    callerRole: string | null;
    email: string;
    role: string;
    expiresInSeconds: number;
  },
): Promise<InviteOutcome> {
  const email = args.email.trim().toLowerCase();
  // **More than an `@`.** `puru+test@dahal` has one and is not deliverable;
  // it reached production because the first version of this check was
  // `includes("@")`. A local part, a domain with a dot in it, and no spaces
  // — short of sending the mail, that is as far as validation honestly goes.
  if (!/^[^\s@]+@[^\s@.]+(\.[^\s@.]+)+$/.test(email) || email.length > 320) {
    return { ok: false, status: 400, error: "that does not look like an email address" };
  }
  const permission = permissionFor(args.callerRole);
  if (!permission.manage) {
    return { ok: false, status: 403, error: "only an owner or an admin can invite people" };
  }
  if (!permission.grantable.some((r) => r.id === args.role)) {
    return { ok: false, status: 400, error: `\`${args.role}\` is not a role you can grant` };
  }

  const already = await pool.query(
    `SELECT 1 FROM member m
       JOIN "user" u ON u.id = m."userId"
      WHERE m."organizationId" = $1 AND lower(u.email) = $2`,
    [args.organizationId, email],
  );
  if (already.rowCount) {
    return { ok: false, status: 409, error: "they are already in this workspace" };
  }

  const open = await pool.query(
    `SELECT 1 FROM invitation
      WHERE "organizationId" = $1 AND lower(email) = $2
        AND status = 'pending' AND "expiresAt" > now()`,
    [args.organizationId, email],
  );
  if (open.rowCount) {
    return { ok: false, status: 409, error: "they already have an invitation waiting" };
  }

  const id = crypto.randomUUID();
  const expiresAt = new Date(Date.now() + args.expiresInSeconds * 1000);
  await pool.query(
    `INSERT INTO invitation (id, "organizationId", email, role, status, "expiresAt", "inviterId")
     VALUES ($1, $2, $3, $4, 'pending', $5, $6)`,
    [id, args.organizationId, email, args.role, expiresAt, args.inviterId],
  );

  // **The same template and sender the plugin uses.** An invitation from the
  // app and one from the web have to be the same invitation, down to the
  // link, or accepting one of them works and the other does not.
  //
  // **The row is already committed, so nothing here may fail the request.**
  // `sendQuietly` swallows a *send* failure, but rendering the template is a
  // separate step and it was outside the net: it threw in the Workers
  // runtime, the route answered 500, and the invitation existed anyway. The
  // caller then retried and was told the person already had one. An
  // invitation that exists and was not announced is a resend; an invitation
  // that exists behind an error is a bug nobody can act on.
  let emailed = false;
  try {
    const result = await sendQuietly(
      send,
      await workspaceInvitationEmail(email, {
        url: `${appUrl}/invite/${id}`,
        workspaceName: args.workspaceName,
        inviterName: args.inviterName,
        roleLabel: roleLabel(args.role),
      }),
      "workspace-invitation",
    );
    emailed = result.ok;
  } catch (error) {
    console.error(`invitation email could not be built: ${String(error)}`);
  }

  return {
    ok: true,
    emailed,
    invitation: {
      id,
      email,
      role: args.role,
      roleLabel: roleLabel(args.role),
      expiresAt: Math.floor(expiresAt.getTime() / 1000),
      invitedBy: args.inviterName,
    },
  };
}

/**
 * Withdraw an invitation.
 *
 * Scoped to the workspace in the same statement, so naming an id from
 * somebody else's workspace cancels nothing and reports not-found — the id
 * is a UUID the caller should never have seen, and confirming it exists
 * would be the one bit of information to withhold.
 */
export async function cancelInvitation(
  pool: Pool,
  organizationId: string,
  invitationId: string,
): Promise<boolean> {
  const { rowCount } = await pool.query(
    `UPDATE invitation SET status = 'canceled'
      WHERE id = $1 AND "organizationId" = $2 AND status = 'pending'`,
    [invitationId, organizationId],
  );
  return (rowCount ?? 0) > 0;
}

export type MemberChange =
  | { ok: true }
  | { ok: false; status: 400 | 403 | 404; error: string };

/**
 * Change somebody's role.
 *
 * **An owner's role is not changeable here**, in either direction: promoting
 * to owner is a transfer and demoting the last one strands the workspace.
 * Both belong in a deliberate flow of their own.
 */
export async function setMemberRole(
  pool: Pool,
  args: { organizationId: string; userId: string; role: string; callerRole: string | null },
): Promise<MemberChange> {
  const permission = permissionFor(args.callerRole);
  if (!permission.manage) {
    return { ok: false, status: 403, error: "only an owner or an admin can change roles" };
  }
  if (!permission.grantable.some((r) => r.id === args.role)) {
    return { ok: false, status: 400, error: `\`${args.role}\` is not a role you can grant` };
  }
  // **Keyed by the user, not the member row.** That is the id the client
  // already holds from `membersOf`, and one identifier for a person beats two.
  const { rowCount } = await pool.query(
    `UPDATE member SET role = $3
      WHERE "userId" = $1 AND "organizationId" = $2 AND role <> 'owner'`,
    [args.userId, args.organizationId, args.role],
  );
  return (rowCount ?? 0) > 0
    ? { ok: true }
    : { ok: false, status: 404, error: "no such member, or they own this workspace" };
}

/**
 * Remove somebody from the workspace.
 *
 * Their files stay — `file."workspaceId"` is the owner, not the person — which
 * is the behaviour a team expects and the reason removing somebody is not a
 * destructive act. An owner cannot be removed through this surface.
 */
export async function removeMember(
  pool: Pool,
  args: { organizationId: string; userId: string; callerRole: string | null; callerUserId: string },
): Promise<MemberChange> {
  if (!permissionFor(args.callerRole).manage) {
    return { ok: false, status: 403, error: "only an owner or an admin can remove people" };
  }
  const { rows } = await pool.query<{ userId: string; role: string }>(
    `SELECT "userId", role FROM member WHERE "userId" = $1 AND "organizationId" = $2`,
    [args.userId, args.organizationId],
  );
  const target = rows[0];
  if (!target) return { ok: false, status: 404, error: "no such member" };
  if (target.role === "owner") {
    return { ok: false, status: 403, error: "a workspace keeps its owner" };
  }
  // Leaving is a different operation with a different confirmation, and this
  // one is reached from a list of *other* people.
  if (target.userId === args.callerUserId) {
    return { ok: false, status: 400, error: "use Leave workspace to remove yourself" };
  }

  await pool.query(`DELETE FROM member WHERE "userId" = $1 AND "organizationId" = $2`, [
    args.userId,
    args.organizationId,
  ]);
  return { ok: true };
}

/** Whether a string is a role this product knows. */
export function isRole(value: unknown): value is Role {
  return typeof value === "string" && (ROLES as readonly string[]).includes(value);
}
