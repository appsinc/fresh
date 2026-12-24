/**
 * Invitations that outlive the account they were sent to.
 *
 * "An invitation to an address with no account survives sign-up" is the task
 * in the todo, and the reason it is called out is that it is the most common
 * way team onboarding breaks: the row is written, the person signs up, and
 * nothing ever looks at the row again.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, seedWorkspace, type TestDb } from "./support/db";
import { hasPending, pendingFor } from "../src/invitations";

let db: TestDb;
beforeAll(async () => (db = await freshDb("invites")));
afterAll(async () => db.drop());

async function invite(
  orgId: string,
  inviterId: string,
  email: string,
  opts: { role?: string; status?: string; expiresInDays?: number } = {},
): Promise<string> {
  const id = crypto.randomUUID();
  await db.pool.query(
    `INSERT INTO invitation (id, "organizationId", email, role, status, "expiresAt", "inviterId", "createdAt")
     VALUES ($1, $2, $3, $4, $5, now() + ($6 || ' days')::interval, $7, now())`,
    [
      id,
      orgId,
      email,
      opts.role ?? "admin",
      opts.status ?? "pending",
      String(opts.expiresInDays ?? 7),
      inviterId,
    ],
  );
  return id;
}

describe("pending invitations", () => {
  it("survives having no account, and is found by address afterwards", async () => {
    const { orgId, userId } = await seedWorkspace(db.pool, { name: "Puru" });
    await invite(orgId, userId, "nobody@example.test");

    // The person signs up later. The invitation is keyed by address, so it is
    // still here — and something actually looks at it.
    const pending = await pendingFor(db.pool, "nobody@example.test");
    expect(pending).toHaveLength(1);
    expect(pending[0]!.workspaceId).toBe(orgId);
    expect(pending[0]!.invitedBy).toBe("Puru");
  });

  it("matches an address whatever its casing", async () => {
    const { orgId, userId } = await seedWorkspace(db.pool);
    await invite(orgId, userId, "Mixed.Case@Example.test");

    // The casing typed into an invite box rarely matches the casing used to
    // sign up, and a mismatch is an invitation lost in plain sight.
    expect(await hasPending(db.pool, "mixed.case@example.test")).toBe(true);
    expect(await hasPending(db.pool, "MIXED.CASE@EXAMPLE.TEST")).toBe(true);
  });

  it("reports the role in the product's words, not the schema's", async () => {
    const { orgId, userId } = await seedWorkspace(db.pool);
    await invite(orgId, userId, "editor@example.test", { role: "admin" });
    await invite(orgId, userId, "viewer@example.test", { role: "viewer" });

    expect((await pendingFor(db.pool, "editor@example.test"))[0]!.role).toBe("Can edit");
    expect((await pendingFor(db.pool, "viewer@example.test"))[0]!.role).toBe("Can view");
  });

  it("ignores an expired invitation", async () => {
    const { orgId, userId } = await seedWorkspace(db.pool);
    await invite(orgId, userId, "late@example.test", { expiresInDays: -1 });
    expect(await pendingFor(db.pool, "late@example.test")).toEqual([]);
  });

  it("ignores one that has already been accepted or rejected", async () => {
    const { orgId, userId } = await seedWorkspace(db.pool);
    await invite(orgId, userId, "done@example.test", { status: "accepted" });
    await invite(orgId, userId, "nope@example.test", { status: "rejected" });

    expect(await pendingFor(db.pool, "done@example.test")).toEqual([]);
    expect(await pendingFor(db.pool, "nope@example.test")).toEqual([]);
  });

  it("lists several, soonest to expire first", async () => {
    const a = await seedWorkspace(db.pool);
    const b = await seedWorkspace(db.pool);
    await invite(a.orgId, a.userId, "popular@example.test", { expiresInDays: 6 });
    await invite(b.orgId, b.userId, "popular@example.test", { expiresInDays: 2 });

    const pending = await pendingFor(db.pool, "popular@example.test");
    expect(pending).toHaveLength(2);
    // The one about to lapse is the one worth showing first.
    expect(pending[0]!.workspaceId).toBe(b.orgId);
  });

  it("says nothing is waiting for an address nobody invited", async () => {
    expect(await pendingFor(db.pool, "stranger@example.test")).toEqual([]);
    expect(await hasPending(db.pool, "stranger@example.test")).toBe(false);
  });
});
