/**
 * The environment contract, and the example files that document it.
 *
 * `.dev.vars.example` drifting from the code is a specific and annoying
 * failure: somebody copies it, fills everything in, and the Worker still
 * refuses to start because a key added last week is not in the example.
 */

import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { assertEnv, MissingEnvError, REQUIRED_KEYS } from "../src/env";

const here = dirname(fileURLToPath(import.meta.url));
const read = (name: string) => readFileSync(join(here, "..", name), "utf8");

const keysIn = (contents: string) =>
  new Set(
    contents
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith("#"))
      .map((l) => l.split("=")[0]!.trim()),
  );

describe(".dev.vars.example", () => {
  it("lists every key the Worker requires", () => {
    const documented = keysIn(read(".dev.vars.example"));
    for (const key of REQUIRED_KEYS) {
      expect(documented, `.dev.vars.example is missing ${key}`).toContain(key);
    }
  });

  it("ships with every value empty, so nothing real is ever committed", () => {
    for (const line of read(".dev.vars.example").split("\n")) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#")) continue;
      expect(trimmed, `${trimmed} has a value in the example file`).toMatch(/=$/);
    }
  });
});

describe(".env.example", () => {
  it("has a DATABASE_URL pointing at 5433, not 5432", () => {
    // 5432 is very often another Postgres on a developer's machine, and the
    // collision does not fail — it connects you to the wrong database.
    expect(read(".env.example")).toMatch(/DATABASE_URL=postgresql:\/\/[^\n]*:5433\//);
  });
});

describe("assertEnv", () => {
  const complete = Object.fromEntries(REQUIRED_KEYS.map((k) => [k, "x"]));
  const withDb: Record<string, unknown> = {
    ...complete,
    FRESH_DB: { connectionString: "postgresql://x" },
  };

  it("accepts a complete environment", () => {
    expect(() => assertEnv(withDb as never)).not.toThrow();
  });

  it("names everything missing at once, not just the first", () => {
    const { BETTER_AUTH_SECRET, STRIPE_SECRET_KEY, ...rest } = withDb;
    try {
      assertEnv(rest as never);
      expect.unreachable("should have thrown");
    } catch (err) {
      // Filling in twelve variables should not take twelve restarts.
      expect(err).toBeInstanceOf(MissingEnvError);
      const missing = (err as MissingEnvError).missing;
      expect(missing).toContain("BETTER_AUTH_SECRET");
      expect(missing).toContain("STRIPE_SECRET_KEY");
      expect(missing).toHaveLength(2);
    }
  });

  it("treats a blank value as missing, which is what an unfilled example gives you", () => {
    try {
      assertEnv({ ...withDb, RESEND_API_KEY: "   " } as never);
      expect.unreachable("should have thrown");
    } catch (err) {
      expect((err as MissingEnvError).missing).toEqual(["RESEND_API_KEY"]);
    }
  });

  it("reports a missing database binding first", () => {
    const { FRESH_DB, ...rest } = withDb;
    try {
      assertEnv(rest as never);
      expect.unreachable("should have thrown");
    } catch (err) {
      expect((err as MissingEnvError).missing[0]).toMatch(/^FRESH_DB /);
    }
  });
});
