/**
 * Against Stripe's real test-mode API.
 *
 * The spec asks for this rather than a mocked SDK, because the things that go
 * wrong here — a price in the wrong currency, a quantity Stripe rejects, an
 * API version that moved — are exactly what a double cannot tell you.
 *
 * Skipped when STRIPE_SECRET_KEY is absent, and the skip is **announced**: a
 * suite that silently skips its only real integration reads as a passing one.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import Stripe from "stripe";
import { addMember, freshDb, seedWorkspace, type TestDb } from "./support/db";
import { syncSeats } from "../src/billing/seats-sync";

const key = process.env.STRIPE_SECRET_KEY;
const priceId = process.env.STRIPE_SEAT_PRICE_ID;
const live = Boolean(key && priceId);

if (!live) {
  console.warn(
    "\n  stripe-live: SKIPPED — set STRIPE_SECRET_KEY and STRIPE_SEAT_PRICE_ID in apps/auth/.env\n" +
      "  to run the billing suite against Stripe test mode. Everything else still ran.\n",
  );
}

if (key?.startsWith("sk_live")) {
  throw new Error("refusing to run tests against a live Stripe key");
}

describe.skipIf(!live)("stripe test mode", () => {
  let db: TestDb;
  let stripe: Stripe;
  const made: { customers: string[]; subscriptions: string[] } = {
    customers: [],
    subscriptions: [],
  };

  beforeAll(async () => {
    db = await freshDb("stripelive");
    stripe = new Stripe(key!, { httpClient: Stripe.createFetchHttpClient() });
  });

  afterAll(async () => {
    for (const id of made.subscriptions) await stripe.subscriptions.cancel(id).catch(() => {});
    for (const id of made.customers) await stripe.customers.del(id).catch(() => {});
    await db?.drop();
  });

  /** A workspace with a real Stripe subscription behind it. */
  async function paidWorkspace(seats: number) {
    const { orgId } = await seedWorkspace(db.pool);
    for (let i = 1; i < seats; i++) await addMember(db.pool, orgId, "admin");

    const customer = await stripe.customers.create({ email: `${orgId.slice(0, 8)}@example.test` });
    made.customers.push(customer.id);

    const subscription = await stripe.subscriptions.create({
      customer: customer.id,
      items: [{ price: priceId!, quantity: seats }],
      // Stripe's published test card, via a test-mode payment method.
      payment_behavior: "default_incomplete",
      payment_settings: { save_default_payment_method: "on_subscription" },
      expand: ["latest_invoice"],
    });
    made.subscriptions.push(subscription.id);

    await db.pool.query(
      `INSERT INTO subscription (id, plan, "referenceId", "stripeCustomerId", "stripeSubscriptionId", status, seats)
       VALUES ($1, 'team', $2, $3, $4, $5, $6)`,
      [crypto.randomUUID(), orgId, customer.id, subscription.id, subscription.status, seats],
    );
    return { orgId, subscription };
  }

  it("prices a seat at $5 a month", async () => {
    const price = await stripe.prices.retrieve(priceId!);
    // D-049. If this ever fails, the price was changed in the dashboard and
    // every number in 0032-billing.md is now wrong.
    expect(price.unit_amount).toBe(500);
    expect(price.currency).toBe("usd");
    expect(price.recurring?.interval).toBe("month");
  });

  it("raises the real quantity when an editor joins", async () => {
    const { orgId, subscription } = await paidWorkspace(1);
    await addMember(db.pool, orgId, "admin");

    const result = await syncSeats(db.pool, stripe, orgId);
    expect(result).toEqual({ changed: true, from: 1, to: 2 });

    const updated = await stripe.subscriptions.retrieve(subscription.id);
    expect(updated.items.data[0]!.quantity).toBe(2);
  });

  it("lowers it again when that editor becomes a viewer", async () => {
    const { orgId, subscription } = await paidWorkspace(2);
    const { rows } = await db.pool.query<{ userId: string }>(
      `SELECT "userId" FROM member WHERE "organizationId" = $1 AND role = 'admin' LIMIT 1`,
      [orgId],
    );
    await db.pool.query(`UPDATE member SET role = 'viewer' WHERE "userId" = $1`, [rows[0]!.userId]);

    await syncSeats(db.pool, stripe, orgId);
    const updated = await stripe.subscriptions.retrieve(subscription.id);
    expect(updated.items.data[0]!.quantity).toBe(1);
  });

  it("never charges for viewers", async () => {
    const { orgId, subscription } = await paidWorkspace(1);
    for (let i = 0; i < 4; i++) await addMember(db.pool, orgId, "viewer");

    await syncSeats(db.pool, stripe, orgId);
    const updated = await stripe.subscriptions.retrieve(subscription.id);
    // Five people in the workspace, one of them a seat (D-047).
    expect(updated.items.data[0]!.quantity).toBe(1);
  });
});
