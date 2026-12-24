/**
 * The four roles, as capabilities rather than as names.
 *
 * Owner, Can edit, Can comment, Can view (D-043) — exactly what D-14 and D-51
 * draw. Written as an access-control matrix so that "may a viewer do this"
 * is answered by a table rather than by an `if` somewhere, and so that
 * `apps/api` can be handed the same table instead of reimplementing it.
 *
 * Stored names are better-auth's (`owner`, `admin`, `member`) plus our
 * `viewer`. The product labels live in `seats.ts`; neither reaches a user
 * (D-048).
 */

import { createAccessControl } from "better-auth/plugins/access";

export const statement = {
  /** The workspace itself. */
  workspace: ["update", "delete"],
  /** Members and invitations. */
  member: ["invite", "update", "remove"],
  /** Billing: the card, the plan, the portal. */
  billing: ["read", "manage"],
  /** Design files. `export` is deliberately separate from `read`. */
  file: ["create", "read", "update", "delete", "export"],
  /** Comments on a file. */
  comment: ["create", "read", "resolve"],
} as const;

export const ac = createAccessControl(statement);

/** Everything, including billing and deleting the workspace. A paid seat. */
export const owner = ac.newRole({
  workspace: ["update", "delete"],
  member: ["invite", "update", "remove"],
  billing: ["read", "manage"],
  file: ["create", "read", "update", "delete", "export"],
  comment: ["create", "read", "resolve"],
});

/**
 * **Can edit.** Creates and changes files, and may invite people who cannot
 * edit. A paid seat.
 *
 * Deliberately cannot invite another editor: an editor who can add editors can
 * raise the bill without the owner, who is the one paying, seeing it.
 */
export const admin = ac.newRole({
  member: ["invite"],
  billing: ["read"],
  file: ["create", "read", "update", "delete", "export"],
  comment: ["create", "read", "resolve"],
});

/** **Can comment.** Reads everything, writes comments. Free (D-047). */
export const member = ac.newRole({
  file: ["read", "export"],
  comment: ["create", "read", "resolve"],
});

/** **Can view.** Reads everything. Free (D-047). */
export const viewer = ac.newRole({
  file: ["read", "export"],
  comment: ["read"],
});

export const roles = { owner, admin, member, viewer } as const;

/**
 * What a `can edit` member may hand out.
 *
 * Only roles that are not seats, so adding people cannot add cost without the
 * owner. The owner is unrestricted and is checked separately.
 */
export const INVITABLE_BY_EDITOR: readonly string[] = ["member", "viewer"];
