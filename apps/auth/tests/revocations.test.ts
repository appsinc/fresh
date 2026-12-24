/**
 * Revocation that does not wait for a token to expire (D-045).
 *
 * `apps/api` verifies locally and never calls here per request, so a removed
 * member would otherwise hold a working token for up to fifteen more minutes.
 * These are the rows that close that window.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, seedWorkspace, type TestDb } from "./support/db";
import { liveRevocations, revoke, unrevoke } from "../src/revocations";

let db: TestDb;
beforeAll(async () => (db = await freshDb("revocations")));
afterAll(async () => db.drop());

describe("revoking", () => {
  it("lists a revoked subject for apps/api to refuse", async () => {
    const { userId } = await seedWorkspace(db.pool);
    await revoke(db.pool, "user", userId, "removed from workspace");

    const live = await liveRevocations(db.pool);
    const found = live.find((r) => r.subject === userId);
    expect(found).toBeDefined();
    // Seconds, because that is what a JWT's `iat` is compared against.
    expect(found!.revokedAt).toBeGreaterThan(1_700_000_000);
    expect(found!.revokedAt).toBeLessThan(2_000_000_000);
  });

  it("is idempotent, because being removed twice is not an error", async () => {
    const { userId } = await seedWorkspace(db.pool);
    await revoke(db.pool, "user", userId, "first");
    await revoke(db.pool, "user", userId, "second");

    const mine = (await liveRevocations(db.pool)).filter((r) => r.subject === userId);
    expect(mine).toHaveLength(1);

    const { rows } = await db.pool.query<{ reason: string }>(
      `SELECT reason FROM revocation WHERE subject_id = $1`,
      [userId],
    );
    // The later removal is the one that should stand.
    expect(rows[0]!.reason).toBe("second");
  });

  it("clears on re-invitation, so somebody added back works immediately", async () => {
    const { userId } = await seedWorkspace(db.pool);
    await revoke(db.pool, "user", userId, "removed");
    expect((await liveRevocations(db.pool)).some((r) => r.subject === userId)).toBe(true);

    await unrevoke(db.pool, "user", userId);
    // Without this they are locked out until the old revocation ages past
    // their new token — a wait nobody could explain to them.
    expect((await liveRevocations(db.pool)).some((r) => r.subject === userId)).toBe(false);
  });

  it("revokes a whole workspace, not only a person", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await revoke(db.pool, "organization", orgId, "workspace deleted");
    expect((await liveRevocations(db.pool)).some((r) => r.subject === orgId)).toBe(true);
  });

  it("drops entries older than any token could be", async () => {
    const { userId } = await seedWorkspace(db.pool);
    await revoke(db.pool, "user", userId, "ancient");
    await db.pool.query(
      `UPDATE revocation SET revoked_at = now() - interval '1 hour' WHERE subject_id = $1`,
      [userId],
    );

    // Every token it could refuse has expired on its own, so keeping it would
    // grow the list — and the cache in apps/api — forever.
    expect((await liveRevocations(db.pool)).some((r) => r.subject === userId)).toBe(false);
    // Still listed if the window is widened, so this is pruning rather than
    // deletion.
    expect(
      (await liveRevocations(db.pool, 7200)).some((r) => r.subject === userId),
    ).toBe(true);
  });

  it("keeps a user and a workspace with the same id apart", async () => {
    const shared = crypto.randomUUID();
    await revoke(db.pool, "user", shared, "as a user");
    await revoke(db.pool, "organization", shared, "as a workspace");

    const { rows } = await db.pool.query(`SELECT subject_type FROM revocation WHERE subject_id = $1`, [
      shared,
    ]);
    expect(rows).toHaveLength(2);
  });
});
