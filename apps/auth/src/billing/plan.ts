/**
 * What a workspace's plan lets it do.
 *
 * Read from our own Postgres, written by the webhook. **Never read from Stripe
 * on a request path** (D-049) — a permission check that calls a third party is
 * a permission check that fails when that third party does.
 */

import type { Pool } from "pg";

/** Stripe's own status strings, stored verbatim so there is nothing to map wrongly. */
export type PlanStatus =
  | "none"
  | "active"
  | "trialing"
  | "past_due"
  | "unpaid"
  | "canceled"
  | "incomplete"
  | "incomplete_expired";

export type PlanState = {
  status: PlanStatus;
  /** False once dunning is exhausted: editing and inviting stop (D-050). */
  canWrite: boolean;
  /** Always true. Export never lapses (D-050, D-040). */
  canExport: true;
};

/**
 * Statuses that still allow writing.
 *
 * `past_due` deliberately does allow it: Stripe is still retrying the card,
 * and locking somebody out on the first failed charge — which is usually an
 * expired card nobody has noticed — is how a billing system loses a customer
 * it was about to keep.
 */
const WRITABLE: ReadonlySet<PlanStatus> = new Set<PlanStatus>([
  "active",
  "trialing",
  "past_due",
  "incomplete",
]);

export async function planFor(pool: Pool, organizationId: string): Promise<PlanState> {
  const { rows } = await pool.query<{ status: PlanStatus; member_count: string }>(
    `SELECT COALESCE(s.status, 'none') AS status,
            (SELECT count(*)::text FROM member m WHERE m."organizationId" = $1) AS member_count
       FROM organization o
       LEFT JOIN subscription s ON s."referenceId" = o.id
      WHERE o.id = $1`,
    [organizationId],
  );
  const row = rows[0];
  if (!row) return { status: "none", canWrite: false, canExport: true };

  // A workspace of one is free and fully writable: it never needed a
  // subscription, so the absence of one is not a lapse (D-046).
  const solo = Number(row.member_count) <= 1;
  return {
    status: row.status,
    canWrite: solo || WRITABLE.has(row.status),
    canExport: true,
  };
}

/** The reason to show when a write is refused, in the product's words. */
export function readOnlyReason(state: PlanState): string | null {
  if (state.canWrite) return null;
  return "This workspace is read-only until its payment goes through. Every file is still here, still readable, and still exportable.";
}
