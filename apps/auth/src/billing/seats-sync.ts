/**
 * Keeping Stripe's subscription quantity equal to the seat count.
 *
 * Called whenever membership changes: a member added, removed, or moved across
 * the seat boundary — including `can edit` → `can view`, which must *decrease*
 * the quantity. A role change that only lowers the bill is exactly the one
 * nobody tests and everybody notices.
 *
 * Stripe prorates. We do not compute money anywhere in this file, which is the
 * entire reason the quantity is the seat count rather than a tier.
 */

import type Stripe from "stripe";
import type { Pool } from "pg";
import { countMembers, countSeats } from "../seats";

export type SeatSync =
  | { changed: false; reason: "not-billable" | "no-subscription" | "already-correct" }
  | { changed: true; from: number; to: number };

/**
 * Reconcile one workspace.
 *
 * Reads the seat count from `member` — never from a stored counter — and
 * pushes it to Stripe only when it differs, so this is safe to call on every
 * membership change however small.
 */
export async function syncSeats(
  pool: Pool,
  stripe: Stripe,
  organizationId: string,
): Promise<SeatSync> {
  // A workspace of one is free (D-046): nothing to bill, nothing to sync.
  if ((await countMembers(pool, organizationId)) <= 1) {
    return { changed: false, reason: "not-billable" };
  }

  const { rows } = await pool.query<{ stripe_subscription_id: string | null; seats: number }>(
    `SELECT stripe_subscription_id, seats FROM subscription WHERE reference_id = $1`,
    [organizationId],
  );
  const row = rows[0];
  if (!row?.stripe_subscription_id) return { changed: false, reason: "no-subscription" };

  const seats = await countSeats(pool, organizationId);
  if (seats === row.seats) return { changed: false, reason: "already-correct" };

  const subscription = await stripe.subscriptions.retrieve(row.stripe_subscription_id);
  const item = subscription.items.data[0];
  if (!item) return { changed: false, reason: "no-subscription" };

  await stripe.subscriptionItems.update(item.id, {
    quantity: Math.max(seats, 1),
    // Bill the difference now rather than at the next cycle. Adding a
    // colleague on day 2 and being charged on day 30 reads as a surprise.
    proration_behavior: "always_invoice",
  });

  await pool.query(
    `UPDATE subscription SET seats = $2, updated_at = now() WHERE reference_id = $1`,
    [organizationId, seats],
  );

  return { changed: true, from: row.seats, to: seats };
}
