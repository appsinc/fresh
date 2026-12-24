/**
 * Who is a seat, and what a workspace costs.
 *
 * $5 per editor per month (D-049). The whole table is tested because the
 * free-versus-paid boundary is money in one direction and an angry customer in
 * the other, and because the role that must *not* bill — Can view — is the one
 * a careless change silently starts billing.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { addMember, freshDb, seedWorkspace, type TestDb } from "./support/db";
import { countMembers, countSeats, isBillable, isSeat, roleLabel } from "../src/seats";

let db: TestDb;
beforeAll(async () => (db = await freshDb("seats")));
afterAll(async () => db.drop());

describe("which roles are seats", () => {
  it("charges owners and editors, never commenters or viewers", () => {
    expect(isSeat("owner")).toBe(true);
    expect(isSeat("admin")).toBe(true);
    expect(isSeat("member")).toBe(false);
    expect(isSeat("viewer")).toBe(false);
  });

  it("labels roles in the product's words, never the schema's (D-048)", () => {
    expect(roleLabel("owner")).toBe("Owner");
    expect(roleLabel("admin")).toBe("Can edit");
    expect(roleLabel("member")).toBe("Can comment");
    expect(roleLabel("viewer")).toBe("Can view");
  });
});

describe("counting", () => {
  it("counts a solo workspace as one seat but bills nothing", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    expect(await countSeats(db.pool, orgId)).toBe(1);
    expect(await countMembers(db.pool, orgId)).toBe(1);
    // Free until a second person is in the file with you.
    expect(await isBillable(db.pool, orgId)).toBe(false);
  });

  it("bills two editors and ignores six viewers", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await addMember(db.pool, orgId, "admin");
    for (let i = 0; i < 6; i++) await addMember(db.pool, orgId, "viewer");

    expect(await countSeats(db.pool, orgId)).toBe(2);
    expect(await countMembers(db.pool, orgId)).toBe(8);
    expect(await isBillable(db.pool, orgId)).toBe(true);
    // The example in 0032-billing.md, asserted rather than written down.
    expect((await countSeats(db.pool, orgId)) * 5).toBe(10);
  });

  it("stops charging when an editor becomes a viewer", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    const editor = await addMember(db.pool, orgId, "admin");
    expect(await countSeats(db.pool, orgId)).toBe(2);

    // The direction nobody tests: a change that should *lower* the bill.
    await db.pool.query(
      `UPDATE member SET role = 'viewer' WHERE "organizationId" = $1 AND "userId" = $2`,
      [orgId, editor],
    );
    expect(await countSeats(db.pool, orgId)).toBe(1);
    // Still billable — two people are in the file — but for one seat.
    expect(await isBillable(db.pool, orgId)).toBe(true);
  });

  it("counts commenters as members but never as seats", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await addMember(db.pool, orgId, "member");
    expect(await countMembers(db.pool, orgId)).toBe(2);
    expect(await countSeats(db.pool, orgId)).toBe(1);
  });
});
