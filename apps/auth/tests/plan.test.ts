/**
 * What each plan state permits.
 *
 * The two properties that matter: a lapsed workspace goes read-only rather
 * than locked, and **export never lapses** (D-050). The second one is the
 * promise in 0002-business-model.md and D-040 that nothing is locked in, and a
 * promise that stops working when a subscription does was never a promise.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { addMember, freshDb, seedSubscription, seedWorkspace, type TestDb } from "./support/db";
import { planFor, readOnlyReason, type PlanStatus } from "../src/billing/plan";

let db: TestDb;
beforeAll(async () => (db = await freshDb("plan")));
afterAll(async () => db.drop());

async function workspaceInState(status: PlanStatus) {
  const { orgId } = await seedWorkspace(db.pool);
  await addMember(db.pool, orgId, "admin");
  if (status !== "none") await seedSubscription(db.pool, orgId, { status });
  return orgId;
}

describe("plan state", () => {
  it("lets a solo workspace write with no subscription at all", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    const plan = await planFor(db.pool, orgId);
    // Free, so the absence of a subscription is not a lapse (D-046).
    expect(plan.canWrite).toBe(true);
    expect(plan.status).toBe("none");
  });

  it.each([
    ["active", true],
    ["trialing", true],
    // Stripe is still retrying the card. Locking somebody out on the first
    // failed charge loses a customer who was about to keep paying.
    ["past_due", true],
    ["incomplete", true],
    ["unpaid", false],
    ["canceled", false],
    ["incomplete_expired", false],
  ] as const)("%s → canWrite %s", async (status, canWrite) => {
    const orgId = await workspaceInState(status);
    expect((await planFor(db.pool, orgId)).canWrite).toBe(canWrite);
  });

  it.each([
    "none",
    "active",
    "trialing",
    "past_due",
    "unpaid",
    "canceled",
    "incomplete",
    "incomplete_expired",
  ] as const)("export works in every state, including %s", async (status) => {
    const orgId = await workspaceInState(status);
    // D-050: export is ungated, always. If this ever fails, the "your work is
    // not locked in" promise has quietly stopped being true.
    expect((await planFor(db.pool, orgId)).canExport).toBe(true);
  });

  it("explains read-only in the product's words, and says nothing is lost", async () => {
    const orgId = await workspaceInState("canceled");
    const plan = await planFor(db.pool, orgId);
    const reason = readOnlyReason(plan);
    expect(reason).toBeTruthy();
    expect(reason).toMatch(/read-only/i);
    expect(reason).toMatch(/exportable/i);
    expect(reason).not.toMatch(/organization|subscription id|stripe/i);
  });

  it("has no reason to give when the workspace can write", async () => {
    const orgId = await workspaceInState("active");
    expect(readOnlyReason(await planFor(db.pool, orgId))).toBeNull();
  });
});
