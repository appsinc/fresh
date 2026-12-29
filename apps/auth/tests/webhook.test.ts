/**
 * Webhooks replayed, duplicated and delivered out of order.
 *
 * Stripe does all three by design. The failure this guards against is the
 * nastiest one in the billing system: a `subscription.updated` arriving after
 * the `subscription.deleted` it precedes, flipping a cancelled workspace back
 * to active — or an active one to cancelled, which presents as a customer
 * locked out of their own files for no reason anyone can reproduce (D-052).
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type Stripe from "stripe";
import { addMember, freshDb, seedSubscription, seedWorkspace, type TestDb } from "./support/db";
import { handleStripeEvent } from "../src/billing/webhook";

let db: TestDb;
beforeAll(async () => (db = await freshDb("webhook")));
afterAll(async () => db.drop());

let seq = 0;

/** A subscription event at a given Stripe timestamp. */
function subscriptionEvent(opts: {
  type: "created" | "updated" | "deleted";
  customerId: string;
  subscriptionId: string;
  status: Stripe.Subscription.Status;
  created: number;
  id?: string;
  quantity?: number;
}): Stripe.Event {
  return {
    id: opts.id ?? `evt_${seq++}_${Math.random().toString(36).slice(2, 8)}`,
    type: `customer.subscription.${opts.type}`,
    created: opts.created,
    data: {
      object: {
        id: opts.subscriptionId,
        customer: opts.customerId,
        status: opts.status,
        "cancelAtPeriodEnd": false,
        items: {
          data: [
            {
              id: "si_test",
              quantity: opts.quantity ?? 1,
              current_period_start: opts.created,
              current_period_end: opts.created + 2_592_000,
            },
          ],
        },
      },
    },
  } as unknown as Stripe.Event;
}

async function statusOf(orgId: string): Promise<string> {
  const { rows } = await db.pool.query<{ status: string }>(
    `SELECT status FROM subscription WHERE "referenceId" = $1`,
    [orgId],
  );
  return rows[0]!.status;
}

async function billableWorkspace() {
  const { orgId } = await seedWorkspace(db.pool);
  await addMember(db.pool, orgId, "admin");
  const ids = await seedSubscription(db.pool, orgId, { status: "incomplete" });
  return { orgId, ...ids };
}

describe("stripe webhooks", () => {
  it("applies an event and records the state", async () => {
    const ws = await billableWorkspace();
    const result = await handleStripeEvent(
      db.pool,
      subscriptionEvent({ ...ws, type: "created", status: "active", created: 1_000 }),
    );
    // **The workspace comes back with the outcome.** The caller rings that
    // workspace's open dashboards (D-098), and a plan that moved while
    // nobody clicked anything is exactly the change they cannot otherwise
    // learn about.
    expect(result).toEqual({
      applied: true,
      type: "customer.subscription.created",
      workspaceId: ws.orgId,
    });
    expect(await statusOf(ws.orgId)).toBe("active");
  });

  it("ignores a redelivery of the same event", async () => {
    const ws = await billableWorkspace();
    const event = subscriptionEvent({
      ...ws,
      type: "updated",
      status: "active",
      created: 1_000,
      id: "evt_fixed_duplicate",
    });

    expect((await handleStripeEvent(db.pool, event)).applied).toBe(true);
    // Stripe retries until it gets a 2xx; the second delivery must change nothing.
    expect(await handleStripeEvent(db.pool, event)).toEqual({ applied: false, reason: "duplicate" });
    expect(await statusOf(ws.orgId)).toBe("active");
  });

  it("refuses an event older than the state it already holds", async () => {
    const ws = await billableWorkspace();

    // The cancellation happened second and arrived first.
    await handleStripeEvent(
      db.pool,
      subscriptionEvent({ ...ws, type: "deleted", status: "canceled", created: 2_000 }),
    );
    expect(await statusOf(ws.orgId)).toBe("canceled");

    const late = await handleStripeEvent(
      db.pool,
      subscriptionEvent({ ...ws, type: "updated", status: "active", created: 1_000 }),
    );

    // Without ordering this is the bug: a cancelled workspace silently active.
    expect(late).toEqual({ applied: false, reason: "stale" });
    expect(await statusOf(ws.orgId)).toBe("canceled");
  });

  it("reaches the same state whatever order a storm arrives in", async () => {
    const shuffled = await billableWorkspace();
    const clean = await billableWorkspace();

    const sequence = (ws: { customerId: string; subscriptionId: string }) => [
      subscriptionEvent({ ...ws, type: "created", status: "incomplete", created: 1_000 }),
      subscriptionEvent({ ...ws, type: "updated", status: "active", created: 2_000 }),
      subscriptionEvent({ ...ws, type: "updated", status: "past_due", created: 3_000 }),
      subscriptionEvent({ ...ws, type: "deleted", status: "canceled", created: 4_000 }),
    ];

    for (const e of sequence(clean)) await handleStripeEvent(db.pool, e);

    // Reversed, and every one delivered twice.
    const storm = sequence(shuffled).reverse();
    for (const e of [...storm, ...storm]) await handleStripeEvent(db.pool, e);

    expect(await statusOf(shuffled.orgId)).toBe(await statusOf(clean.orgId));
    expect(await statusOf(shuffled.orgId)).toBe("canceled");
  });

  it("lets an invoice event alone rather than guessing a status from it", async () => {
    const ws = await billableWorkspace();
    await handleStripeEvent(
      db.pool,
      subscriptionEvent({ ...ws, type: "updated", status: "active", created: 5_000 }),
    );

    const invoice = {
      id: "evt_invoice_1",
      type: "invoice.payment_failed",
      created: 6_000,
      data: { object: { customer: ws.customerId, subscription: ws.subscriptionId } },
    } as unknown as Stripe.Event;

    await handleStripeEvent(db.pool, invoice);

    // An invoice does not define the subscription's status — Stripe sends a
    // subscription event for that, and writing one here would race it.
    expect(await statusOf(ws.orgId)).toBe("active");
  });

  it("ignores an event type we do not act on, without reprocessing it later", async () => {
    const ws = await billableWorkspace();
    const noise = {
      id: "evt_noise_1",
      type: "customer.updated",
      created: 7_000,
      data: { object: { id: ws.customerId } },
    } as unknown as Stripe.Event;

    expect(await handleStripeEvent(db.pool, noise)).toEqual({ applied: false, reason: "ignored" });
    // Claimed anyway, so a redelivery is cheap rather than re-examined.
    expect(await handleStripeEvent(db.pool, noise)).toEqual({ applied: false, reason: "duplicate" });
  });
});
