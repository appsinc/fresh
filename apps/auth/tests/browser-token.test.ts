/**
 * The token the web editor exchanges its session for.
 *
 * Until this existed, **every route in `apps/api` was unreachable**: a session
 * JWT carried `aud = BETTER_AUTH_URL` and the API requires one of its RFC 8707
 * resource identifiers. No test caught it because no test could mint a token
 * at all, which is the failure this file exists to make impossible to repeat.
 *
 * The claims asserted here are a **cross-language contract**. `crates/apiauth`
 * reads exactly these fields, so a change on either side that is not made on
 * both is a break, and this is the side that can see the issuer's output.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import type { Env } from "../src/env";
import type { SendResult } from "../src/email/send";
import worker from "../src/index";

let db: TestDb;

const API_URL = "http://localhost:8788";
const AUTH_URL = "http://localhost:8787";
const APP_URL = "http://localhost:5173";

const env = {
  FRESH_DB: { connectionString: "unused — the pool is injected" },
  BETTER_AUTH_SECRET: "test-secret-at-least-32-characters-long",
  BETTER_AUTH_URL: AUTH_URL,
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
  APP_URL,
  API_URL,
} satisfies Env;

function auth() {
  return createAuth(env, {
    pool: db.pool,
    sender: async (): Promise<SendResult> => ({ ok: true, id: "test" }),
    stripeClient: {} as never,
  });
}

beforeAll(async () => {
  db = await freshDb("browsertoken");
});
afterAll(async () => db.drop());

/** Sign up and keep the session cookie, as a browser would. */
async function signedInCookie(email: string): Promise<string> {
  const response = await auth().handler(
    new Request(`${AUTH_URL}/api/auth/sign-up/email`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password: "correct-horse-battery-staple", name: "Test" }),
    }),
  );
  expect(response.status, await response.clone().text()).toBeLessThan(400);

  const cookie = response.headers.get("set-cookie");
  expect(cookie, "sign-up must set a session cookie").toBeTruthy();
  return cookie!.split(";")[0]!;
}

async function tokenFor(cookie: string) {
  return auth().handler(
    new Request(`${AUTH_URL}/api/auth/token`, { headers: { cookie } }),
  );
}

/** Claims, without verifying — the signature is `crates/apiauth`'s job. */
function claims(jwt: string): Record<string, unknown> {
  const payload = jwt.split(".")[1]!;
  return JSON.parse(Buffer.from(payload, "base64url").toString("utf8"));
}

function header(jwt: string): Record<string, unknown> {
  return JSON.parse(Buffer.from(jwt.split(".")[0]!, "base64url").toString("utf8"));
}

describe("exchanging a session for an API token", () => {
  it("issues one to a signed-in browser", async () => {
    const cookie = await signedInCookie("holder@example.test");
    const response = await tokenFor(cookie);

    expect(response.status, await response.clone().text()).toBe(200);
    const body = (await response.json()) as { token?: string };
    expect(typeof body.token).toBe("string");
  });

  it("refuses one to a caller with no session", async () => {
    // The whole point of the exchange: the session is the credential, and a
    // request without it is anonymous.
    const response = await auth().handler(new Request(`${AUTH_URL}/api/auth/token`));
    expect(response.status).toBeGreaterThanOrEqual(400);
  });

  it("binds the token to the API, which is what makes it usable", async () => {
    const cookie = await signedInCookie("audience@example.test");
    const body = (await (await tokenFor(cookie)).json()) as { token: string };
    const payload = claims(body.token);

    // `crates/apiauth` refuses anything else (RFC 8707). This single
    // assertion is the bug that made every API route unreachable.
    expect(payload.aud).toBe(API_URL);
    expect(payload.aud).not.toBe(AUTH_URL);
    expect(payload.iss).toBe(AUTH_URL);
    expect(typeof payload.sub).toBe("string");
  });

  it("expires in fifteen minutes, as D-045 requires", async () => {
    const cookie = await signedInCookie("ttl@example.test");
    const body = (await (await tokenFor(cookie)).json()) as { token: string };
    const payload = claims(body.token) as { iat: number; exp: number };

    const lifetime = payload.exp - payload.iat;
    // Local verification costs us a role change waiting for expiry, so the
    // window stays small and the revocation record covers what cannot wait.
    expect(lifetime).toBeGreaterThan(13 * 60);
    expect(lifetime).toBeLessThanOrEqual(16 * 60);
  });

  it("is signed EdDSA with a key id the JWKS publishes", async () => {
    const cookie = await signedInCookie("kid@example.test");
    const body = (await (await tokenFor(cookie)).json()) as { token: string };
    const head = header(body.token) as { alg: string; kid: string };

    // The cross-language contract: apiauth verifies Ed25519 and looks the key
    // up by `kid`. A token signed with anything else is unverifiable there,
    // and a `kid` absent from the JWKS reads as a rotation that never settles.
    expect(head.alg).toBe("EdDSA");
    expect(typeof head.kid).toBe("string");

    const jwks = (await (
      await auth().handler(new Request(`${AUTH_URL}/api/auth/jwks`))
    ).json()) as { keys: { kid: string; crv?: string }[] };

    const key = jwks.keys.find((k) => k.kid === head.kid);
    expect(key, "the signing key must be published").toBeDefined();
    expect(key!.crv).toBe("Ed25519");
  });

  it("carries the subject the session belongs to, not an arbitrary one", async () => {
    const cookie = await signedInCookie("subject@example.test");
    const body = (await (await tokenFor(cookie)).json()) as { token: string };
    const payload = claims(body.token) as { sub: string };

    const { rows } = await db.pool.query<{ id: string }>(
      `SELECT id FROM "user" WHERE email = $1`,
      ["subject@example.test"],
    );
    expect(payload.sub).toBe(rows[0]!.id);
  });
});

describe("the CORS boundary", () => {
  // Through the Worker, not through better-auth's handler: CORS lives in Hono
  // middleware, so calling the handler directly would test a path no browser
  // takes, and would have passed while the real one was wide open.
  async function preflight(
    origin: string,
    path: string = "/api/auth/token",
    method: string = "GET",
    overrideEnv: Env = env,
  ) {
    return worker.fetch(
      new Request(`${overrideEnv.BETTER_AUTH_URL}${path}`, {
        method: "OPTIONS",
        headers: {
          origin,
          "access-control-request-method": method,
          "access-control-request-headers": "authorization, content-type",
        },
      }),
      overrideEnv,
      {} as ExecutionContext,
    );
  }

  it("lets the editor on the apex ask for a token", async () => {
    const response = await preflight(APP_URL);
    expect(response.headers.get("access-control-allow-origin")).toBe(APP_URL);
    expect(response.headers.get("access-control-allow-credentials")).toBe("true");
  });

  it("allows CORS preflight across OAuth, workspace, billing, invitation and agent endpoints", async () => {
    const cases: [string, string][] = [
      ["/api/auth/oauth2/token", "POST"],
      ["/api/auth/oauth2/authorize", "GET"],
      ["/workspaces", "GET"],
      ["/workspaces/ws1/activate", "POST"],
      ["/workspaces/ws1/members/u1", "PATCH"],
      ["/workspaces/ws1/invitations/inv1", "DELETE"],
      ["/workspaces/ws1/billing/checkout", "POST"],
      ["/billing/portal", "POST"],
      ["/invitations", "GET"],
      ["/invitations/inv1", "POST"],
      ["/agent/sign-in", "GET"],
    ];

    for (const [path, method] of cases) {
      const response = await preflight(APP_URL, path, method);
      expect(response.status, `${method} ${path}`).toBe(204);
      expect(response.headers.get("access-control-allow-origin"), `${method} ${path}`).toBe(APP_URL);
      expect(response.headers.get("access-control-allow-credentials"), `${method} ${path}`).toBe("true");
      const allowedMethods = response.headers.get("access-control-allow-methods") ?? "";
      expect(allowedMethods, `${method} ${path}`).toContain(method);
    }
  });

  it("allows local :8800 origins on a local stack and refuses them in production", async () => {
    for (const local of ["http://127.0.0.1:8800", "http://localhost:8800"]) {
      const localRes = await preflight(local, "/workspaces", "GET");
      expect(localRes.headers.get("access-control-allow-origin")).toBe(local);
    }

    const prodEnv: Env = {
      ...env,
      BETTER_AUTH_URL: "https://auth.freshdesign.ai",
      APP_URL: "https://app.freshdesign.ai",
      API_URL: "https://api.freshdesign.ai",
    };
    const prodAllowed = await preflight("https://app.freshdesign.ai", "/workspaces", "POST", prodEnv);
    expect(prodAllowed.headers.get("access-control-allow-origin")).toBe("https://app.freshdesign.ai");

    for (const denied of [
      "http://127.0.0.1:8800",
      "http://localhost:8800",
      "https://view.freshdesign.ai",
      "https://evil.example",
    ]) {
      const prodDenied = await preflight(denied, "/workspaces", "GET", prodEnv);
      expect(prodDenied.headers.get("access-control-allow-origin"), denied).toBeNull();
    }
  });

  it("does not let view. ask for one", async () => {
    // `view.` renders attacker-controlled artwork. Letting it mint API tokens
    // would undo the same boundary the host-only session cookie draws.
    for (const viewOrigin of ["https://view.fresh.new", "https://view.freshdesign.ai"]) {
      const response = await preflight(viewOrigin);
      expect(response.headers.get("access-control-allow-origin")).not.toBe(viewOrigin);
    }
  });

  it("never answers with a wildcard", async () => {
    // `*` is incompatible with credentials by spec, and a handler that
    // reflects any origin has no allow-list at all.
    for (const origin of [APP_URL, "https://evil.example"]) {
      const allow = (await preflight(origin)).headers.get("access-control-allow-origin");
      expect(allow).not.toBe("*");
    }
  });
});
