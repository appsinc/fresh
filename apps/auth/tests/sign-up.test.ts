/**
 * Sign-up end to end, through better-auth's real handler against real Postgres.
 *
 * The property under test is D-046's: **a user without a workspace is a broken
 * state**, so every path that can create one must also create a personal
 * workspace. Unit-testing `ensurePersonalWorkspace` proves the function works;
 * only this proves it is actually wired into the path a person takes.
 */

import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { freshDb, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import type { Env } from "../src/env";
import type { Email, SendResult } from "../src/email/send";

let db: TestDb;
const sent: Email[] = [];

const env = {
  FRESH_DB: { connectionString: "unused — the pool is injected" },
  BETTER_AUTH_SECRET: "test-secret-at-least-32-characters-long",
  BETTER_AUTH_URL: "http://localhost:8787",
  GITHUB_CLIENT_ID: "gh",
  GITHUB_CLIENT_SECRET: "gh-secret",
  GOOGLE_CLIENT_ID: "goog",
  GOOGLE_CLIENT_SECRET: "goog-secret",
  STRIPE_SECRET_KEY: "sk_test_x",
  STRIPE_WEBHOOK_SECRET: "whsec_x",
  STRIPE_SEAT_PRICE_ID: "price_x",
  RESEND_API_KEY: "re_x",
  EMAIL_FROM: "Fresh <hello@example.test>",
  EMAIL_REPLY_TO: "support@example.test",
  APP_URL: "http://localhost:5173",
  API_URL: "http://localhost:8788",
} satisfies Env;

function auth() {
  return createAuth(env, {
    pool: db.pool,
    // The Resend boundary, substituted rather than mocked at module level.
    sender: async (email): Promise<SendResult> => {
      sent.push(email);
      return { ok: true, id: `re_${sent.length}` };
    },
    stripeClient: {} as never,
  });
}

beforeAll(async () => {
  db = await freshDb("signup");
});
afterAll(async () => db.drop());

async function signUp(email: string, name = "Test Person") {
  const response = await auth().handler(
    new Request("http://localhost:8787/api/auth/sign-up/email", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password: "correct-horse-battery-staple", name }),
    }),
  );
  return response;
}

describe("signing up with email and password", () => {
  it("creates the user and a personal workspace they own", async () => {
    const response = await signUp("mira@example.test", "Mira");
    expect(response.status, await response.clone().text()).toBeLessThan(400);

    const { rows } = await db.pool.query<{ role: string; name: string; email: string }>(
      `SELECT m.role, o.name, u.email
         FROM "user" u
         JOIN member m ON m."userId" = u.id
         JOIN organization o ON o.id = m."organizationId"
        WHERE u.email = $1`,
      ["mira@example.test"],
    );

    expect(rows).toHaveLength(1);
    expect(rows[0]!.role).toBe("owner");
    // Named after the person, because renaming is the first thing they do.
    expect(rows[0]!.name).toBe("Mira's workspace");
  });

  it("sends the verification email through our sender", async () => {
    sent.length = 0;
    await signUp("theo@example.test", "Theo");

    const verification = sent.find((e) => e.subject === "Confirm your email address");
    expect(verification).toBeDefined();
    expect(verification!.to).toBe("theo@example.test");
    // Both parts, always (D-051).
    expect(verification!.text.length).toBeGreaterThan(40);
    expect(verification!.html).toContain("<html");
  });

  it("gives each new person their own workspace, not a shared one", async () => {
    await signUp("a@example.test", "Ann");
    await signUp("b@example.test", "Ben");

    const { rows } = await db.pool.query<{ n: string }>(
      `SELECT count(DISTINCT m."organizationId")::text AS n
         FROM member m JOIN "user" u ON u.id = m."userId"
        WHERE u.email = ANY($1::text[])`,
      [["a@example.test", "b@example.test"]],
    );
    expect(Number(rows[0]!.n)).toBe(2);
  });

  it("does not fail the sign-up when the mail provider is down", async () => {
    const broken = createAuth(env, {
      pool: db.pool,
      sender: async (): Promise<SendResult> => ({ ok: false, error: "resend is down" }),
      stripeClient: {} as never,
    });
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});

    const response = await broken.handler(
      new Request("http://localhost:8787/api/auth/sign-up/email", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          email: "resilient@example.test",
          password: "correct-horse-battery-staple",
          name: "Resilient",
        }),
      }),
    );

    // A lost sign-up for a reason the user cannot act on is the failure mode
    // D-051 exists to prevent.
    expect(response.status).toBeLessThan(400);
    const { rows } = await db.pool.query(`SELECT 1 FROM "user" WHERE email = $1`, [
      "resilient@example.test",
    ]);
    expect(rows).toHaveLength(1);
    spy.mockRestore();
  });

  it("refuses a second account on the same address", async () => {
    await signUp("dup@example.test", "First");
    const second = await signUp("dup@example.test", "Second");
    expect(second.status).toBeGreaterThanOrEqual(400);

    const { rows } = await db.pool.query(`SELECT 1 FROM "user" WHERE email = $1`, [
      "dup@example.test",
    ]);
    expect(rows).toHaveLength(1);
  });
});
