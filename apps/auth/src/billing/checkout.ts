/**
 * Paying, for a caller holding an access token.
 *
 * # The card never touches us, and never touches the app
 *
 * Both of these return a **Stripe-hosted URL** that the desktop opens in the
 * person's browser: Checkout to start paying, the Billing Portal to change a
 * card, read invoices or cancel. We never see a card number, which is the
 * whole reason to do it this way and not a limitation of the app.
 *
 * It is also the only honest option for a native app. An in-app card form
 * would put us inside PCI scope for a product that has no reason to be there,
 * and the portal gives people invoices, tax ids and cancellation for free —
 * three screens we would otherwise have to build and keep correct.
 *
 * # Why these are not the plugin's routes
 *
 * `@better-auth/stripe` serves `/api/auth/subscription/upgrade` and resolves
 * the caller from a session cookie. The desktop has an OAuth JWT and no
 * cookie jar (D-089), the same reason `team.ts` exists. The *authorization*
 * rule is not duplicated though — only an owner may put a workspace on a
 * card, which is what `authorizeReference` says in `auth.ts` and what this
 * checks before it calls Stripe.
 *
 * # Seats are derived, never stored by us (D-049)
 *
 * The quantity is the seat count at the moment of checkout, and after that
 * the hooks in `auth.ts` keep Stripe's quantity equal to the member count.
 * There is no number of ours to drift.
 */

import type { Pool } from "pg";
import type Stripe from "stripe";
import { countSeats } from "../seats";
import { planFor, type PlanState } from "./plan";

/** What the Plan screen shows. */
export type BillingState = {
  plan: PlanState;
  /** Members who occupy a paid seat, right now. */
  seats: number;
  /** Whether this caller may change any of it. */
  canManage: boolean;
  /** Price per seat per month, in minor units, and its currency. */
  unitAmount: number | null;
  currency: string | null;
};

export type BillingLink =
  | { ok: true; url: string }
  | { ok: false; status: 403 | 409 | 502; error: string };

/** Everything the Plan screen needs, in one read. */
export async function billingState(
  pool: Pool,
  stripe: Stripe,
  args: { organizationId: string; callerRole: string | null; priceId: string },
): Promise<BillingState> {
  const [plan, seats] = await Promise.all([
    planFor(pool, args.organizationId),
    countSeats(pool, args.organizationId),
  ]);

  // **Asked of Stripe rather than configured here.** A price in our config
  // and a price on the invoice that disagree is the worst possible bug in a
  // billing screen, and the only way to not have it is to not hold a copy.
  let unitAmount: number | null = null;
  let currency: string | null = null;
  try {
    const price = await stripe.prices.retrieve(args.priceId);
    unitAmount = price.unit_amount;
    currency = price.currency;
  } catch (error) {
    // A price we cannot read is a price we do not show. The rest of the
    // screen is still true and still useful.
    console.error(`stripe price unavailable: ${String(error)}`);
  }

  return {
    plan,
    seats,
    canManage: args.callerRole === "owner",
    unitAmount,
    currency,
  };
}

/**
 * A Checkout session for this workspace, as a URL to open.
 *
 * Refuses when there is already a live subscription: Checkout would make a
 * second one, and two subscriptions on one workspace bills twice and is
 * miserable to unwind. The portal is where an existing subscription changes.
 */
export async function checkoutUrl(
  pool: Pool,
  stripe: Stripe,
  args: {
    organizationId: string;
    workspaceName: string;
    callerRole: string | null;
    callerEmail: string;
    priceId: string;
    appUrl: string;
  },
): Promise<BillingLink> {
  if (args.callerRole !== "owner") {
    return { ok: false, status: 403, error: "only the workspace owner can start a subscription" };
  }

  const existing = await liveSubscription(pool, args.organizationId);
  if (existing) {
    return {
      ok: false,
      status: 409,
      error: "this workspace already has a subscription — manage it in the billing portal",
    };
  }

  const seats = Math.max(await countSeats(pool, args.organizationId), 1);
  try {
    const session = await stripe.checkout.sessions.create({
      mode: "subscription",
      line_items: [{ price: args.priceId, quantity: seats }],
      customer_email: args.callerEmail,
      client_reference_id: args.organizationId,
      // **The workspace id travels on the subscription**, because that is
      // what the webhook reads to know whose plan changed. Without it a paid
      // invoice updates nobody.
      subscription_data: {
        metadata: { workspace: args.organizationId, referenceId: args.organizationId },
      },
      metadata: { workspace: args.organizationId, referenceId: args.organizationId },
      success_url: `${args.appUrl}/billing/done?workspace=${args.organizationId}`,
      cancel_url: `${args.appUrl}/billing/cancelled`,
      allow_promotion_codes: true,
    });
    return session.url
      ? { ok: true, url: session.url }
      : { ok: false, status: 502, error: "Stripe did not return a checkout page" };
  } catch (error) {
    console.error(`stripe checkout failed: ${String(error)}`);
    return { ok: false, status: 502, error: "could not reach Stripe" };
  }
}

/**
 * The billing portal, where a card, an invoice or a cancellation lives.
 *
 * Needs a customer, so it refuses before there has ever been a subscription
 * rather than opening an empty portal — which looks like a broken link.
 */
export async function portalUrl(
  pool: Pool,
  stripe: Stripe,
  args: { organizationId: string; callerRole: string | null; appUrl: string },
): Promise<BillingLink> {
  if (args.callerRole !== "owner") {
    return { ok: false, status: 403, error: "only the workspace owner can manage billing" };
  }
  const customerId = await customerFor(pool, args.organizationId);
  if (!customerId) {
    return { ok: false, status: 409, error: "there is nothing to manage yet" };
  }
  try {
    const session = await stripe.billingPortal.sessions.create({
      customer: customerId,
      return_url: `${args.appUrl}/billing/done?workspace=${args.organizationId}`,
    });
    return { ok: true, url: session.url };
  } catch (error) {
    console.error(`stripe portal failed: ${String(error)}`);
    return { ok: false, status: 502, error: "could not reach Stripe" };
  }
}

/** The subscription row, if this workspace has one that is still live. */
async function liveSubscription(pool: Pool, organizationId: string): Promise<string | null> {
  const { rows } = await pool.query<{ stripeSubscriptionId: string | null }>(
    `SELECT "stripeSubscriptionId" FROM subscription
      WHERE "referenceId" = $1 AND status IN ('active', 'trialing', 'past_due')`,
    [organizationId],
  );
  return rows[0]?.stripeSubscriptionId ?? null;
}

/**
 * The Stripe customer behind a workspace.
 *
 * From the subscription row rather than the organization, because that is
 * where `@better-auth/stripe` writes it and a second place to look is a
 * second place to be wrong.
 */
async function customerFor(pool: Pool, organizationId: string): Promise<string | null> {
  const { rows } = await pool.query<{ stripeCustomerId: string | null }>(
    `SELECT "stripeCustomerId" FROM subscription WHERE "referenceId" = $1
      ORDER BY "periodEnd" DESC NULLS LAST LIMIT 1`,
    [organizationId],
  );
  return rows[0]?.stripeCustomerId ?? null;
}
