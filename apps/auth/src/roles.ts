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
 *
 * **Only what this deployable enforces** (D-057). `file` and `comment` belong
 * to `apps/api` and are defined once, in `crates/authz`. They were declared
 * here first and could never have been enforced — files do not exist in this
 * Worker — which is exactly the drift D-057 exists to prevent, so
 * `cargo xtask check` now fails the build if they come back.
 */

import { createAccessControl } from "better-auth/plugins/access";

export const statement = {
  /** The workspace itself. */
  workspace: ["update", "delete"],
  /** Members and invitations. */
  member: ["invite", "update", "remove"],
  /** Billing: the card, the plan, the portal. */
  billing: ["read", "manage"],
} as const;

export const ac = createAccessControl(statement);

/** Everything, including billing and deleting the workspace. A paid seat. */
export const owner = ac.newRole({
  workspace: ["update", "delete"],
  member: ["invite", "update", "remove"],
  billing: ["read", "manage"],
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
});

/**
 * **Can comment.** Free (D-047).
 *
 * Empty here on purpose: everything a commenter may do is a `file` or
 * `comment` capability, and those are `apps/api`'s (D-057).
 */
export const member = ac.newRole({});

/** **Can view.** Free (D-047), and likewise empty here — see `member`. */
export const viewer = ac.newRole({});

export const roles = { owner, admin, member, viewer } as const;

/**
 * What a `can edit` member may hand out.
 *
 * Only roles that are not seats, so adding people cannot add cost without the
 * owner. The owner is unrestricted and is checked separately.
 */
export const INVITABLE_BY_EDITOR: readonly string[] = ["member", "viewer"];
