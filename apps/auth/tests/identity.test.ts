/**
 * The names behind a token's ids (D-086).
 *
 * Against real Postgres, like every other suite here: the thing worth testing
 * is the two queries, and a mocked pool would only prove that the function
 * calls the mock.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, seedWorkspace, type TestDb } from "./support/db";
import { identityFor, initials } from "../src/identity";

let db: TestDb;
beforeAll(async () => (db = await freshDb("identity")));
afterAll(async () => db.drop());

describe("identityFor", () => {
  it("answers with the names the dashboard rail draws", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool, {
      name: "Puru Dahal",
      email: "puru@example.test",
    });

    const identity = await identityFor(db.pool, userId, orgId);
    expect(identity.user?.name).toBe("Puru Dahal");
    expect(identity.user?.email).toBe("puru@example.test");
    expect(identity.workspace?.name).toBe("Test workspace");
    expect(identity.workspace?.slug).toMatch(/^ws-/);
  });

  it("has no workspace to name in a personal context", async () => {
    // A token with no `org` claim is not an error — it is somebody acting on
    // their own files, and the rail says their name and nothing else.
    const { userId } = await seedWorkspace(db.pool);
    const identity = await identityFor(db.pool, userId, null);
    expect(identity.user).not.toBeNull();
    expect(identity.workspace).toBeNull();
  });

  it("returns nothing rather than throwing for an id that no longer exists", async () => {
    // A row deleted between the token being minted and this being asked. The
    // request it serves is drawing a sidebar; failing it would be worse than
    // drawing no name.
    const identity = await identityFor(db.pool, "user-that-never-was", "org-that-never-was");
    expect(identity.user).toBeNull();
    expect(identity.workspace).toBeNull();
  });
});

describe("initials", () => {
  it("takes one letter from each of two names", () => {
    expect(initials("Puru Dahal", "p@example.test")).toBe("PD");
  });

  it("takes two letters from a single name", () => {
    // GitHub hands us one word often enough that this is the common case,
    // not the edge one.
    expect(initials("Mira", "m@example.test")).toBe("MI");
  });

  it("falls back to the address when there is no name at all", () => {
    expect(initials("", "theo@example.test")).toBe("T");
    expect(initials("   ", "zoe@example.test")).toBe("Z");
  });
});
