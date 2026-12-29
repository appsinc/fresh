/**
 * Stripe webhooks: verified, idempotent, and applied in event-time order.
 *
 * Stripe delivers more than once and out of order. That is documented
 * behaviour, not an edge case, and the failure it causes is the worst kind:
 * a `subscription.updated` arriving after the `subscription.deleted` it
 * precedes flips a cancelled workspace back to active, or an active one to
 * cancelled. Silent, delayed, and presenting as a customer locked out of their
 * own files for no reason anyone can reproduce (D-052).
 *
 * Three rules, in order:
 *   1. Verify the signature. An unverified webhook is an open write endpoint.
 *   2. Drop a duplicate by event id.
 *   3. Drop anything older than the state we already hold.
 */

import type Stripe from "stripe";
import type { Pool } from "pg";

export type WebhookOutcome =
  // **The workspace comes back with the outcome**, because the caller has to
  // tell that workspace's open dashboards that its plan moved (D-098) and
  // only the row we just wrote knows which one it was.
  | { applied: true; type: string; workspaceId: string | null }
  | { applied: false; reason: "duplicate" | "stale" | "ignored" };

/** Events that change what a workspace may do. Everything else is noise to us. */
const HANDLED = new Set([
  "checkout.session.completed",
  "customer.subscription.created",
  "customer.subscription.updated",
  "customer.subscription.deleted",
  "invoice.payment_succeeded",
  "invoice.payment_failed",
]);

export async function handleStripeEvent(pool: Pool, event: Stripe.Event): Promise<WebhookOutcome> {
  // 2. Idempotency. Claiming the id first means a concurrent redelivery loses
  //    the insert and returns here, rather than both proceeding.
  const claimed = await pool.query(
    `INSERT INTO stripe_event (event_id, event_type, event_created)
     VALUES ($1, $2, to_timestamp($3))
     ON CONFLICT (event_id) DO NOTHING
     RETURNING event_id`,
    [event.id, event.type, event.created],
  );
  if (claimed.rowCount === 0) return { applied: false, reason: "duplicate" };

  if (!HANDLED.has(event.type)) return { applied: false, reason: "ignored" };

  const subscription = subscriptionFrom(event);
  if (!subscription) return { applied: false, reason: "ignored" };

  const { customerId, stripeSubscriptionId, status, periodStart, periodEnd, cancelAtPeriodEnd, quantity } =
    subscription;

  // 3. Ordering. `"lastEventAt"` is the high-water mark; an event older than
  //    it describes a past the database has already moved beyond.
  const result = await pool.query<{ referenceId: string }>(
    `UPDATE subscription
        SET status = COALESCE($1, status),
            "stripeSubscriptionId" = COALESCE($2, "stripeSubscriptionId"),
            "stripeCustomerId" = COALESCE($3, "stripeCustomerId"),
            "periodStart" = COALESCE($4, "periodStart"),
            "periodEnd" = COALESCE($5, "periodEnd"),
            "cancelAtPeriodEnd" = COALESCE($6, "cancelAtPeriodEnd"),
            seats = COALESCE($7, seats),
            "lastEventAt" = to_timestamp($8)
      WHERE ("stripeSubscriptionId" = $2 OR "stripeCustomerId" = $3)
        AND ("lastEventAt" IS NULL OR "lastEventAt" <= to_timestamp($8))
      RETURNING "referenceId"`,
    [
      status,
      stripeSubscriptionId,
      customerId,
      periodStart,
      periodEnd,
      cancelAtPeriodEnd,
      quantity,
      event.created,
    ],
  );

  return result.rowCount === 0
    ? { applied: false, reason: "stale" }
    : { applied: true, type: event.type, workspaceId: result.rows[0]?.referenceId ?? null };
}

type Extracted = {
  customerId: string | null;
  stripeSubscriptionId: string | null;
  status: string | null;
  periodStart: Date | null;
  periodEnd: Date | null;
  cancelAtPeriodEnd: boolean | null;
  quantity: number | null;
};

/**
 * The fields we care about, from whichever shape the event carries them in.
 *
 * Returns nulls rather than guesses: every column is written with COALESCE, so
 * an event that does not mention a field leaves it alone instead of clearing
 * it. An invoice event that blanked `"periodEnd"` would read as an expired
 * subscription.
 */
function subscriptionFrom(event: Stripe.Event): Extracted | null {
  const object = event.data.object as unknown as Record<string, unknown>;

  if (event.type.startsWith("customer.subscription.")) {
    const sub = object as unknown as Stripe.Subscription;
    const item = sub.items?.data?.[0];
    return {
      customerId: idOf(sub.customer),
      stripeSubscriptionId: sub.id,
      // A deletion event's own status is `canceled`, but trust the explicit
      // type: it is the only one that can never be ambiguous.
      status: event.type === "customer.subscription.deleted" ? "canceled" : sub.status,
      periodStart: secondsToDate(item?.current_period_start),
      periodEnd: secondsToDate(item?.current_period_end),
      cancelAtPeriodEnd: sub.cancel_at_period_end ?? null,
      quantity: item?.quantity ?? null,
    };
  }

  if (event.type.startsWith("invoice.")) {
    const invoice = object as unknown as Stripe.Invoice & {
      subscription?: string | { id: string } | null;
    };
    return {
      customerId: idOf(invoice.customer),
      stripeSubscriptionId: idOf(invoice.subscription ?? null),
      // An invoice does not define the subscription's status; Stripe sends a
      // subscription event for that. Writing one here would race it.
      status: null,
      periodStart: null,
      periodEnd: null,
      cancelAtPeriodEnd: null,
      quantity: null,
    };
  }

  if (event.type === "checkout.session.completed") {
    const session = object as unknown as Stripe.Checkout.Session;
    return {
      customerId: idOf(session.customer),
      stripeSubscriptionId: idOf(session.subscription),
      status: null,
      periodStart: null,
      periodEnd: null,
      cancelAtPeriodEnd: null,
      quantity: null,
    };
  }

  return null;
}

function idOf(value: string | { id: string } | null | undefined): string | null {
  if (!value) return null;
  return typeof value === "string" ? value : value.id;
}

function secondsToDate(seconds: number | null | undefined): Date | null {
  return typeof seconds === "number" ? new Date(seconds * 1000) : null;
}
