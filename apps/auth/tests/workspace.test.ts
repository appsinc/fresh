/**
 * The personal workspace, and the conversion that D-046 exists to make cheap.
 *
 * The headline test is `conversion in place`: inviting a second member must
 * not move a file, change an id, or break a share link. That is the entire
 * thing the uniform model bought over the personal-account split, so it should
 * fail loudly if it ever regresses.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { addMember, freshDb, seedWorkspace, type TestDb } from "./support/db";
import { ensurePersonalWorkspace } from "../src/auth";
import { personalWorkspaceName, slugFor } from "../src/workspace";
import { countMembers, countSeats } from "../src/seats";

let db: TestDb;
beforeAll(async () => (db = await freshDb("workspace")));
afterAll(async () => db.drop());

async function makeUser(name: string | null, email: string): Promise<string> {
  const id = crypto.randomUUID();
  await db.pool.query(
    `INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
     VALUES ($1, $2, $3, false, now(), now())`,
    [id, name ?? "", email],
  );
  return id;
}

describe("naming", () => {
  it("names it after the person, because the first thing they do is rename it", () => {
    expect(personalWorkspaceName("Puru Dahal", "p@example.test")).toBe("Puru's workspace");
    expect(personalWorkspaceName("Chris", "c@example.test")).toBe("Chris' workspace");
  });

  it("falls back to the email when there is no name yet", () => {
    // OAuth sometimes gives us an address before it gives us a name.
    expect(personalWorkspaceName(null, "mira.patel@example.test")).toBe("Mira patel's workspace");
    expect(personalWorkspaceName("  ", "theo@example.test")).toBe("Theo's workspace");
  });

  it("makes a URL-safe slug and never an empty one", () => {
    expect(slugFor("Puru's workspace")).toBe("puru-s-workspace");
    expect(slugFor("!!!")).toBe("workspace");
  });
});

describe("a personal workspace at signup", () => {
  it("is created with the user as owner", async () => {
    const userId = await makeUser("Mira", "mira@example.test");
    const orgId = await ensurePersonalWorkspace(db.pool, userId, "Mira", "mira@example.test");

    const { rows } = await db.pool.query<{ role: string; name: string }>(
      `SELECT m.role, o.name FROM member m JOIN organization o ON o.id = m."organizationId"
        WHERE m."userId" = $1`,
      [userId],
    );
    expect(rows).toHaveLength(1);
    expect(rows[0]!.role).toBe("owner");
    expect(rows[0]!.name).toBe("Mira's workspace");
    expect(orgId).toBeTruthy();
  });

  it("is not created twice, however many ways a user arrives", async () => {
    const userId = await makeUser("Theo", "theo@example.test");
    const first = await ensurePersonalWorkspace(db.pool, userId, "Theo", "theo@example.test");
    // An accepted invitation and a fresh sign-up can both land here.
    const second = await ensurePersonalWorkspace(db.pool, userId, "Theo", "theo@example.test");
    expect(second).toBe(first);
    expect(await countMembers(db.pool, first)).toBe(1);
  });

  it("gives two people with the same name distinct slugs", async () => {
    const a = await makeUser("Sam", "sam1@example.test");
    const b = await makeUser("Sam", "sam2@example.test");
    const orgA = await ensurePersonalWorkspace(db.pool, a, "Sam", "sam1@example.test");
    const orgB = await ensurePersonalWorkspace(db.pool, b, "Sam", "sam2@example.test");

    const { rows } = await db.pool.query<{ slug: string }>(
      `SELECT slug FROM organization WHERE id = ANY($1::text[])`,
      [[orgA, orgB]],
    );
    const slugs = rows.map((r) => r.slug);
    expect(new Set(slugs).size).toBe(2);
  });
});

describe("conversion in place (D-046)", () => {
  it("adds a member without moving anything", async () => {
    const { orgId } = await seedWorkspace(db.pool, { name: "Puru" });

    // Stand in for the files and share links that apps/api will own: what
    // matters is that the workspace id a file points at never changes.
    const before = await db.pool.query<{ id: string; slug: string }>(
      `SELECT id, slug FROM organization WHERE id = $1`,
      [orgId],
    );

    expect(await countMembers(db.pool, orgId)).toBe(1);
    expect(await countSeats(db.pool, orgId)).toBe(1);

    await addMember(db.pool, orgId, "admin");

    const after = await db.pool.query<{ id: string; slug: string }>(
      `SELECT id, slug FROM organization WHERE id = $1`,
      [orgId],
    );

    // One INSERT. No new workspace, no migration, no changed id or slug —
    // so no file moves and no share link breaks.
    expect(after.rows[0]).toEqual(before.rows[0]);
    expect(await countMembers(db.pool, orgId)).toBe(2);
    expect(await countSeats(db.pool, orgId)).toBe(2);

    const workspaces = await db.pool.query(`SELECT id FROM organization WHERE id = $1`, [orgId]);
    expect(workspaces.rows).toHaveLength(1);
  });

  it("does not bill when the second member is free", async () => {
    const { orgId } = await seedWorkspace(db.pool);
    await addMember(db.pool, orgId, "viewer");
    // Two people are in the file, but only one of them is a seat.
    expect(await countMembers(db.pool, orgId)).toBe(2);
    expect(await countSeats(db.pool, orgId)).toBe(1);
  });
});
