/**
 * Who is a paid seat, and how many a workspace has.
 *
 * $5 per editor per month (D-049). Owner and Can edit are seats; Can comment
 * and Can view are free and unlimited (D-047) — free viewers are the mechanism
 * by which a design tool spreads through a company, so charging for them taxes
 * the thing that sells the product.
 *
 * The count is **derived, never stored**. A stored count is a second source of
 * truth that drifts the first time a member is removed through a path nobody
 * considered, and here the drift is money in one direction or an angry
 * customer in the other.
 */

import type { Pool } from "pg";

/** The four roles (D-043). These strings are better-auth's; the interface never shows them. */
export const ROLES = ["owner", "admin", "member", "viewer"] as const;
export type Role = (typeof ROLES)[number];

/**
 * better-auth's organization plugin ships `owner`, `admin` and `member`. We map
 * the product's four roles onto them and add `viewer`:
 *
 * | Product     | Stored   | Seat |
 * |-------------|----------|------|
 * | Owner       | owner    | yes  |
 * | Can edit    | admin    | yes  |
 * | Can comment | member   | no   |
 * | Can view    | viewer   | no   |
 */
const BILLABLE: ReadonlySet<string> = new Set(["owner", "admin"]);

export function isSeat(role: string): boolean {
  return BILLABLE.has(role);
}

/** The product label for a stored role, for interfaces and emails (D-048). */
export function roleLabel(role: string): string {
  switch (role) {
    case "owner":
      return "Owner";
    case "admin":
      return "Can edit";
    case "member":
      return "Can comment";
    case "viewer":
      return "Can view";
    default:
      return role;
  }
}

/**
 * Seats in a workspace: the number of members whose role is billable.
 *
 * A workspace of one is free (D-046), and this returns 1 for it — charging is
 * gated on membership count, not on this, so that the moment a second person
 * joins the quantity is already correct.
 */
export async function countSeats(pool: Pool, organizationId: string): Promise<number> {
  const { rows } = await pool.query<{ n: string }>(
    `SELECT count(*)::text AS n
       FROM member
      WHERE "organizationId" = $1
        AND role = ANY($2::text[])`,
    [organizationId, [...BILLABLE]],
  );
  return Number(rows[0]?.n ?? 0);
}

/** Total members, billable or not. One member means the workspace is free. */
export async function countMembers(pool: Pool, organizationId: string): Promise<number> {
  const { rows } = await pool.query<{ n: string }>(
    `SELECT count(*)::text AS n FROM member WHERE "organizationId" = $1`,
    [organizationId],
  );
  return Number(rows[0]?.n ?? 0);
}

/**
 * Whether this workspace should be paying at all.
 *
 * "Free until a second person needs to be in the file with you"
 * (0002-business-model.md) — so one member is free whatever their role, and
 * the second member is what starts a subscription.
 */
export async function isBillable(pool: Pool, organizationId: string): Promise<boolean> {
  return (await countMembers(pool, organizationId)) > 1;
}
