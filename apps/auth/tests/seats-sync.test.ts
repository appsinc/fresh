/**
 * Stripe's quantity follows the seat count.
 *
 * These exercise the decision logic — when to call Stripe at all, and with
 * what — against a recording double at the SDK boundary. The *integration*
 * against Stripe's test mode lives in `stripe-live.test.ts` and runs when
 * STRIPE_SECRET_KEY is set; this file is what guarantees the arithmetic and
 * the skip conditions are right without a network round trip per case.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type Stripe from "stripe";
import { addMember, freshDb, seedSubscription, seedWorkspace, type TestDb } from "./support/db";
import { syncSeats } from "../src/billing/seats-sync";

let db: TestDb;
beforeAll(async () => (db = await freshDb("seatsync")));
afterAll(async () => db.drop());

type Update = { itemId: string; quantity: number; proration: string | undefined };

/** Records what would have been sent to Stripe. */
function stripeDouble(currentQuantity = 1) {
  const updates: Update[] = [];
  const client = {
    subscriptions: {
      retrieve: async (id: string) =>
        ({
          id,
          items: { data: [{ id: "si_test", quantity: currentQuantity }] },
        }) as unknown as Stripe.Subscription,
    },
    subscriptionItems: {
      update: async (itemId: string, params: Stripe.SubscriptionItemUpdateParams) => {
        updates.push({
          itemId,
          quantity: params.quantity as number,
          proration: params.proration_behavior,
        });
        return {} as Stripe.SubscriptionItem;
      },
    },
  } as unknown as Stripe;
  return { client, updates };
}

describe("syncSeats", () => {
  it("does nothing for a solo workspace, which is free", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    const { client, updates } = stripeDouble();
    expect(await syncSeats(db.pool, client, orgId)).toEqual({
      changed: false,
      reason: "not-billable",
    });
    expect(updates).toHaveLength(0);
  });

  it("does nothing when there is no subscription yet", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await addMember(db.pool, orgId, "admin");
    const { client, updates } = stripeDouble();
    expect(await syncSeats(db.pool, client, orgId)).toEqual({
      changed: false,
      reason: "no-subscription",
    });
    expect(updates).toHaveLength(0);
  });

  it("raises the quantity when an editor joins, and bills the difference now", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await seedSubscription(db.pool, orgId, { seats: 1 });
    await addMember(db.pool, orgId, "admin");

    const { client, updates } = stripeDouble(1);
    expect(await syncSeats(db.pool, client, orgId)).toEqual({ changed: true, from: 1, to: 2 });
    expect(updates).toHaveLength(1);
    expect(updates[0]!.quantity).toBe(2);
    // Charging on day 30 for a colleague added on day 2 reads as a surprise.
    expect(updates[0]!.proration).toBe("always_invoice");
  });

  it("lowers the quantity when an editor becomes a viewer", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    const editor = await addMember(db.pool, orgId, "admin");
    await seedSubscription(db.pool, orgId, { seats: 2 });

    await db.pool.query(`UPDATE member SET role = 'viewer' WHERE "userId" = $1`, [editor]);

    const { client, updates } = stripeDouble(2);
    // The direction nobody tests and everybody notices.
    expect(await syncSeats(db.pool, client, orgId)).toEqual({ changed: true, from: 2, to: 1 });
    expect(updates[0]!.quantity).toBe(1);
  });

  it("ignores viewers entirely, however many there are", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await seedSubscription(db.pool, orgId, { seats: 1 });
    for (let i = 0; i < 5; i++) await addMember(db.pool, orgId, "viewer");

    const { client, updates } = stripeDouble(1);
    expect(await syncSeats(db.pool, client, orgId)).toEqual({
      changed: false,
      reason: "already-correct",
    });
    expect(updates).toHaveLength(0);
  });

  it("is safe to call repeatedly", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await addMember(db.pool, orgId, "admin");
    await seedSubscription(db.pool, orgId, { seats: 1 });

    const { client, updates } = stripeDouble(1);
    await syncSeats(db.pool, client, orgId);
    await syncSeats(db.pool, client, orgId);
    await syncSeats(db.pool, client, orgId);

    // Called once, then recognised as already correct — so this can hang off
    // every membership change without thinking about delivery semantics.
    expect(updates).toHaveLength(1);
  });
});
