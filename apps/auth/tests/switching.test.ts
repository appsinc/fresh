/**
 * Switching workspaces: one access token per workspace (D-089).
 *
 * **The assertion this file exists for** is `the refreshed token carries the
 * new workspace`. Everything else here is a precondition for it. Nothing in
 * this change mints a JWT by hand — the `org` claim still comes from
 * `grant.ts` on the refresh grant, and the only way to know that the provider
 * re-runs it with the session is to switch, refresh, and read the claim.
 *
 * The second reason it exists is the refusal. An agent's token was granted
 * through a consent screen naming one workspace; if it could switch, every
 * consent screen we have ever shown would be retroactively untrue. The
 * first-party marker is a `metadata` column only a migration writes, and
 * `a harness cannot claim to be first party` is the test that says a
 * registration body cannot reach it.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, workerConnectionString, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import type { Env } from "../src/env";
import type { SendResult } from "../src/email/send";
import { bearerToken, callerFor } from "../src/bearer";
import { revoke } from "../src/revocations";
import { inferApplicationType } from "../src/registration";
import {
  FIRST_PARTY_CLIENT_ID,
  FIRST_PARTY_WEB_CLIENT_ID,
  ensureFirstPartyClient,
} from "../src/firstparty";
import { activateWorkspace, insertWorkspace, membershipsFor } from "../src/workspace";
import worker from "../src/index";

let db: TestDb;

const AUTH_URL = "http://localhost:8787";
const API_URL = "http://localhost:8788";
const APP_URL = "http://localhost:5173";
const RESOURCE = `${API_URL}/mcp`;
const REDIRECT = "http://127.0.0.1:51734/callback";
const PASSWORD = "correct-horse-battery-staple";

/** The client id the app is built with, provisioned by `firstparty.ts`. */
const FIRST_PARTY = FIRST_PARTY_CLIENT_ID;

const VERIFIER = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

let env: Env;

function auth() {
  return createAuth(env, {
    pool: db.pool,
    sender: async (): Promise<SendResult> => ({ ok: true, id: "test" }),
    stripeClient: {} as never,
  });
}

function fetchWorker(request: Request) {
  return worker.fetch(request, env, {} as ExecutionContext);
}

beforeAll(async () => {
  db = await freshDb("switching");
  env = {
    FRESH_DB: { connectionString: workerConnectionString(db.schema) },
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
});
afterAll(async () => db.drop());

// --- the OAuth flow, as the desktop performs it ------------------------------

function jar() {
  const cookies: string[] = [];
  return {
    take(response: Response) {
      for (const value of response.headers.getSetCookie?.() ?? []) {
        cookies.push(value.split(";")[0]!);
      }
      const single = response.headers.get("set-cookie");
      if (single && cookies.length === 0) cookies.push(single.split(";")[0]!);
    },
    header: () => cookies.join("; "),
  };
}

function authorizeUrl(clientId: string, redirectUri: string = REDIRECT): string {
  const query = new URLSearchParams({
    response_type: "code",
    client_id: clientId,
    redirect_uri: redirectUri,
    scope: "openid profile email offline_access",
    state: "desktop-state",
    code_challenge: CHALLENGE,
    code_challenge_method: "S256",
    resource: RESOURCE,
  });
  return `${AUTH_URL}/api/auth/oauth2/authorize?${query}`;
}

function hiddenQuery(html: string): string {
  const match = html.match(/name="oauth_query"\s+value="([^"]*)"/);
  expect(match, "the page must carry the signed query forward").toBeTruthy();
  return match![1]!.replace(/&amp;/g, "&");
}

async function account(email: string): Promise<void> {
  const response = await auth().handler(
    new Request(`${AUTH_URL}/api/auth/sign-up/email`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password: PASSWORD, name: "Switcher Person" }),
    }),
  );
  expect(response.status, await response.clone().text()).toBeLessThan(400);
}

/** Register as a harness does: no client id, no human, no secret. */
async function registerHarness(overrides: Record<string, unknown> = {}): Promise<string> {
  const response = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/register`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        client_name: "Probe Harness",
        redirect_uris: [REDIRECT],
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
        ...overrides,
      }),
    }),
  );
  const body = (await response.json()) as Record<string, string>;
  expect(response.status, JSON.stringify(body)).toBeLessThan(400);
  return body.client_id!;
}

/** Authorization request through to an access token, through the pages. */
async function connect(
  email: string,
  clientId: string,
  redirectUri: string = REDIRECT,
): Promise<{ access_token: string; refresh_token?: string }> {
  const cookies = jar();

  const authorized = await fetchWorker(new Request(authorizeUrl(clientId, redirectUri)));
  expect(authorized.status).toBe(302);
  const loginUrl = new URL(authorized.headers.get("location")!, AUTH_URL);

  const loginPage = await fetchWorker(new Request(loginUrl, { headers: { accept: "text/html" } }));
  const loginHtml = await loginPage.text();

  const signedIn = await fetchWorker(
    new Request(`${AUTH_URL}/agent/sign-in`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ email, password: PASSWORD, oauth_query: hiddenQuery(loginHtml) }),
    }),
  );
  expect(signedIn.status, "sign-in must redirect onward").toBe(303);
  cookies.take(signedIn);

  const nextUrl = new URL(signedIn.headers.get("location")!, AUTH_URL);
  const isFirstParty =
    clientId === FIRST_PARTY || clientId === FIRST_PARTY_WEB_CLIENT_ID;
  let code: string | null;
  if (isFirstParty) {
    // First-party Fresh clients (Desktop and Web) must skip the external agent
    // consent screen and receive the authorization code directly.
    expect(nextUrl.pathname, "first-party clients must skip /agent/consent").not.toBe(
      "/agent/consent",
    );
    code = nextUrl.searchParams.get("code");
    expect(code, "first-party redirect must carry an authorization code").toBeTruthy();
  } else {
    expect(nextUrl.pathname, "third-party agents must land on /agent/consent").toBe(
      "/agent/consent",
    );
    const consent = await fetchWorker(
      new Request(nextUrl, { headers: { cookie: cookies.header(), accept: "text/html" } }),
    );
    const consentHtml = await consent.text();

    const allowed = await fetchWorker(
      new Request(`${AUTH_URL}/agent/consent`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded", cookie: cookies.header() },
        body: new URLSearchParams({ decision: "allow", oauth_query: hiddenQuery(consentHtml) }),
      }),
    );
    expect(allowed.status, "allowing must redirect to the client").toBe(303);
    code = new URL(allowed.headers.get("location")!).searchParams.get("code");
  }

  const token = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        code: code!,
        redirect_uri: redirectUri,
        client_id: clientId,
        code_verifier: VERIFIER,
        resource: RESOURCE,
      }),
    }),
  );
  const body = (await token.json()) as { access_token: string; refresh_token?: string };
  expect(body.access_token, "the flow must end in an access token").toBeTruthy();
  return body;
}

async function refresh(clientId: string, refreshToken: string) {
  const response = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "refresh_token",
        refresh_token: refreshToken,
        client_id: clientId,
        resource: RESOURCE,
      }),
    }),
  );
  return {
    status: response.status,
    body: (await response.json()) as { access_token?: string; refresh_token?: string },
  };
}

function claims(jwt: string): Record<string, unknown> {
  return JSON.parse(Buffer.from(jwt.split(".")[1]!, "base64url").toString("utf8"));
}

function bearer(token: string) {
  return { authorization: `Bearer ${token}` };
}

// --- the marker --------------------------------------------------------------

describe("the first-party marker", () => {
  it("is on the client we ship, and provisioning it twice changes nothing", async () => {
    await ensureFirstPartyClient(db.pool, env);
    await ensureFirstPartyClient(db.pool, env);

    const { rows } = await db.pool.query<{ firstParty: boolean | null; n: string }>(
      `SELECT (metadata->>'firstParty')::boolean AS "firstParty",
              (SELECT count(*) FROM "oauthClient" WHERE "clientId" = $1) AS n
         FROM "oauthClient" WHERE "clientId" = $1`,
      [FIRST_PARTY],
    );
    expect(rows[0]?.firstParty).toBe(true);
    // Idempotent, because it runs on a request path.
    expect(Number(rows[0]!.n)).toBe(1);
  });

  /**
   * The id is a constant in two places — here and `apps/desktop/src/auth.rs`.
   * Changing it orphans every installed copy of the app, so both sides assert
   * the literal rather than importing it from somewhere that could change.
   */
  it("has the id the app is built with", () => {
    expect(FIRST_PARTY_CLIENT_ID).toBe("FreshDesktopFirstPartyClient0001");
    expect(FIRST_PARTY_WEB_CLIENT_ID).toBe("FreshWebFirstPartyClient00000001");
  });

  it("provisions the first-party web client idempotently with expected redirects", async () => {
    await ensureFirstPartyClient(db.pool, env);
    await ensureFirstPartyClient(db.pool, env);

    const { rows } = await db.pool.query<{
      firstParty: boolean | null;
      name: string;
      tokenEndpointAuthMethod: string;
      redirectUris: string[];
      n: string;
    }>(
      `SELECT (metadata->>'firstParty')::boolean AS "firstParty",
              name,
              "tokenEndpointAuthMethod",
              "redirectUris",
              (SELECT count(*) FROM "oauthClient" WHERE "clientId" = $1) AS n
         FROM "oauthClient" WHERE "clientId" = $1`,
      [FIRST_PARTY_WEB_CLIENT_ID],
    );
    expect(rows[0]?.firstParty).toBe(true);
    expect(rows[0]?.name).toBe("Fresh for Web");
    expect(rows[0]?.tokenEndpointAuthMethod).toBe("none");
    expect(rows[0]?.redirectUris).toEqual(
      expect.arrayContaining([
        APP_URL,
        `${APP_URL}/`,
        "http://127.0.0.1:8800/",
        "http://localhost:8800/",
      ]),
    );
    expect(Number(rows[0]!.n)).toBe(1);
  });

  it("lets the first-party web client sign in and switch workspaces", async () => {
    await account("webswitcher@example.test");
    const webRedirect = "http://localhost:8800/";
    const session = await connect("webswitcher@example.test", FIRST_PARTY_WEB_CLIENT_ID, webRedirect);
    const before = claims(session.access_token);

    const made = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces`, {
        method: "POST",
        headers: { ...bearer(session.access_token), "content-type": "application/json" },
        body: JSON.stringify({ name: "Web team" }),
      }),
    );
    expect(made.status, await made.clone().text()).toBe(201);
    const { workspace } = (await made.json()) as { workspace: { id: string } };

    const activated = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces/${workspace.id}/activate`, {
        method: "POST",
        headers: bearer(session.access_token),
      }),
    );
    expect(activated.status, await activated.clone().text()).toBe(200);

    const refreshed = await refresh(FIRST_PARTY_WEB_CLIENT_ID, session.refresh_token!);
    expect(refreshed.status, JSON.stringify(refreshed.body)).toBe(200);
    const after = claims(refreshed.body.access_token!);
    expect(after.org).toBe(workspace.id);
    expect(after.org).not.toBe(before.org);
    expect(after.role).toBe("owner");
  });

  /**
   * The hole this closes. A harness can claim any `client_name` it likes —
   * `Fresh for macOS` included — so the marker must be something a
   * registration body cannot set.
   */
  it("a harness cannot claim to be first party", async () => {
    const clientId = await registerHarness({
      client_name: "Fresh for macOS",
      metadata: { firstParty: true },
    });

    const { rows } = await db.pool.query<{ metadata: unknown }>(
      `SELECT metadata FROM "oauthClient" WHERE "clientId" = $1`,
      [clientId],
    );
    expect(rows[0]?.metadata ?? null).toBeNull();
  });

  it("strips the claim before the provider ever sees it", () => {
    const stripped = inferApplicationType({
      redirect_uris: [REDIRECT],
      metadata: { firstParty: true },
      skip_consent: true,
      skipConsent: true,
    }) as Record<string, unknown>;
    expect("metadata" in stripped).toBe(false);
    expect("skip_consent" in stripped).toBe(false);
    expect("skipConsent" in stripped).toBe(false);
    // And still does the job it was written for.
    expect(stripped.application_type).toBe("native");
  });
});

// --- resolving a bearer token --------------------------------------------------

describe("resolving an access token to its caller", () => {
  /**
   * **The bug this test caught.** The first version resolved the token by
   * looking it up in `oauthAccessToken` by hash, and there is no row: the
   * provider persists *opaque* access tokens and signs *JWT* ones, and ours
   * are JWTs. Every lookup returned nothing, so every endpoint answered 401
   * while reading as perfectly correct code.
   */
  it("verifies a token the provider actually minted", async () => {
    await account("stored@example.test");
    const { access_token } = await connect("stored@example.test", FIRST_PARTY);

    const caller = await callerFor(db.pool, env, `Bearer ${access_token}`);
    expect(caller, "a freshly minted token must resolve").not.toBeNull();
    expect(caller!.clientId).toBe(FIRST_PARTY);
    expect(caller!.firstParty).toBe(true);
    expect(typeof caller!.userId).toBe("string");
  });

  it("reads the scheme case-insensitively and refuses anything else", () => {
    expect(bearerToken("Bearer abc")).toBe("abc");
    expect(bearerToken("bearer abc")).toBe("abc");
    expect(bearerToken("Basic abc")).toBeNull();
    expect(bearerToken("Bearer")).toBeNull();
    expect(bearerToken("")).toBeNull();
    expect(bearerToken(null)).toBeNull();
  });

  it("refuses a token nobody issued", async () => {
    expect(await callerFor(db.pool, env, "Bearer not-a-token-we-minted")).toBeNull();
  });

  it("refuses one whose signature has been tampered with", async () => {
    await account("tampered@example.test");
    const { access_token } = await connect("tampered@example.test", FIRST_PARTY);

    const [header, payload, signature] = access_token.split(".");
    // Flip a character in the **middle**. The last base64url character of a
    // 64-byte Ed25519 signature carries only two significant bits — the rest
    // is padding that `jose` ignores — so changing it can leave the signature
    // byte-identical and the token still valid. This test did exactly that
    // and passed by luck until it did not.
    const at = Math.floor(signature!.length / 2);
    const flipped =
      signature!.slice(0, at) +
      (signature![at] === "A" ? "B" : "A") +
      signature!.slice(at + 1);
    expect(await callerFor(db.pool, env, `Bearer ${header}.${payload}.${flipped}`)).toBeNull();
  });

  /**
   * The case a signature check cannot catch on its own, and the reason this
   * talks to the database at all (D-045): a removed colleague's token is
   * still perfectly signed for up to fifteen minutes.
   */
  it("refuses a valid signature whose subject has been revoked", async () => {
    await account("revoked@example.test");
    const { access_token } = await connect("revoked@example.test", FIRST_PARTY);
    const caller = await callerFor(db.pool, env, `Bearer ${access_token}`);
    expect(caller).not.toBeNull();

    await revoke(db.pool, "user", caller!.userId, "removed from workspace");
    expect(await callerFor(db.pool, env, `Bearer ${access_token}`)).toBeNull();
  });

  it("refuses one issued to a client that has since been disabled", async () => {
    await account("disabled@example.test");
    const { access_token } = await connect("disabled@example.test", FIRST_PARTY);
    const harness = await registerHarness();
    const agent = await connect("disabled@example.test", harness);
    expect(await callerFor(db.pool, env, `Bearer ${agent.access_token}`)).not.toBeNull();

    await db.pool.query(`UPDATE "oauthClient" SET disabled = true WHERE "clientId" = $1`, [harness]);
    expect(await callerFor(db.pool, env, `Bearer ${agent.access_token}`)).toBeNull();
    // The first-party client is untouched, so this is the client check and
    // not an accident of the user being revoked.
    expect(await callerFor(db.pool, env, `Bearer ${access_token}`)).not.toBeNull();
  });
});

// --- the endpoints ------------------------------------------------------------

describe("GET /workspaces", () => {
  it("lists the workspace sign-up created", async () => {
    await account("lister@example.test");
    const { access_token } = await connect("lister@example.test", FIRST_PARTY);

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces`, { headers: bearer(access_token) }),
    );
    expect(response.status).toBe(200);
    const body = (await response.json()) as { workspaces: { name: string; role: string }[] };
    expect(body.workspaces).toHaveLength(1);
    expect(body.workspaces[0]!.role).toBe("owner");
    expect(body.workspaces[0]!.name).toBe("Switcher's workspace");
  });

  it("refuses a caller with no token", async () => {
    const response = await fetchWorker(new Request(`${AUTH_URL}/workspaces`));
    expect(response.status).toBe(401);
  });
});

describe("POST /workspaces", () => {
  it("creates one with the caller as owner", async () => {
    await account("maker@example.test");
    const { access_token } = await connect("maker@example.test", FIRST_PARTY);

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces`, {
        method: "POST",
        headers: { ...bearer(access_token), "content-type": "application/json" },
        body: JSON.stringify({ name: "Payments team" }),
      }),
    );
    expect(response.status, await response.clone().text()).toBe(201);
    const body = (await response.json()) as { workspace: { id: string; slug: string; role: string } };
    expect(body.workspace.slug).toBe("payments-team");
    expect(body.workspace.role).toBe("owner");

    const { rows } = await db.pool.query<{ role: string }>(
      `SELECT role FROM member WHERE "organizationId" = $1`,
      [body.workspace.id],
    );
    expect(rows).toHaveLength(1);
    expect(rows[0]!.role).toBe("owner");
  });

  it("refuses a nameless one rather than inventing a name", async () => {
    await account("nameless@example.test");
    const { access_token } = await connect("nameless@example.test", FIRST_PARTY);
    for (const body of [{}, { name: "" }, { name: "   " }]) {
      const response = await fetchWorker(
        new Request(`${AUTH_URL}/workspaces`, {
          method: "POST",
          headers: { ...bearer(access_token), "content-type": "application/json" },
          body: JSON.stringify(body),
        }),
      );
      expect(response.status).toBe(400);
    }
  });

  /**
   * D-075's race, on the path that creates the *second* workspace. The retry
   * lives in one function precisely so this holds here as well as at sign-up.
   */
  it("survives ten of them racing for the same slug", async () => {
    await account("racer@example.test");
    const { rows } = await db.pool.query<{ id: string }>(
      `SELECT id FROM "user" WHERE email = $1`,
      ["racer@example.test"],
    );
    const userId = rows[0]!.id;

    const created = await Promise.all(
      Array.from({ length: 10 }, () => insertWorkspace(db.pool, userId, "Design")),
    );
    expect(new Set(created.map((w) => w.slug)).size).toBe(10);
    expect(new Set(created.map((w) => w.id)).size).toBe(10);
  });
});

describe("switching", () => {
  /**
   * **The assertion this file exists for.** Activate writes the session's
   * active workspace; the refresh grant re-runs `grant.ts`, which reads it.
   * If the provider ever stops passing a session id to the claims extension,
   * `grant.ts` silently falls back to the earliest membership and this fails.
   */
  it("the refreshed token carries the new workspace", async () => {
    await account("switcher@example.test");
    const session = await connect("switcher@example.test", FIRST_PARTY);
    const before = claims(session.access_token);

    const made = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces`, {
        method: "POST",
        headers: { ...bearer(session.access_token), "content-type": "application/json" },
        body: JSON.stringify({ name: "Second place" }),
      }),
    );
    const { workspace } = (await made.json()) as { workspace: { id: string } };
    expect(workspace.id).not.toBe(before.org);

    const activated = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces/${workspace.id}/activate`, {
        method: "POST",
        headers: bearer(session.access_token),
      }),
    );
    expect(activated.status, await activated.clone().text()).toBe(200);

    const refreshed = await refresh(FIRST_PARTY, session.refresh_token!);
    expect(refreshed.status, JSON.stringify(refreshed.body)).toBe(200);
    const after = claims(refreshed.body.access_token!);

    expect(after.org).toBe(workspace.id);
    expect(after.org).not.toBe(before.org);
    // Still the same person, and still a role — `crates/apiauth` refuses a
    // token that names a workspace with no role in it.
    expect(after.sub).toBe(before.sub);
    expect(after.role).toBe("owner");
  });

  it("refuses a workspace the caller is not in, as a 404", async () => {
    await account("outsider@example.test");
    await account("owner-elsewhere@example.test");
    const outsider = await connect("outsider@example.test", FIRST_PARTY);

    const { rows } = await db.pool.query<{ id: string }>(
      `SELECT o.id FROM organization o
         JOIN member m ON m."organizationId" = o.id
         JOIN "user" u ON u.id = m."userId"
        WHERE u.email = $1`,
      ["owner-elsewhere@example.test"],
    );
    const theirs = rows[0]!.id;

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces/${theirs}/activate`, {
        method: "POST",
        headers: bearer(outsider.access_token),
      }),
    );
    // 404 and not 403: telling the caller it exists is telling them something.
    expect(response.status).toBe(404);
  });

  /**
   * The refusal D-089 calls the part that is not free. The *user* is a member
   * of both workspaces — it is the **client** that may not move between them,
   * because its consent screen named one.
   */
  it("refuses an agent's token even when its user is a member", async () => {
    await account("agentuser@example.test");
    const harness = await registerHarness();
    const agent = await connect("agentuser@example.test", harness);

    const made = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces`, {
        method: "POST",
        headers: { ...bearer(agent.access_token), "content-type": "application/json" },
        body: JSON.stringify({ name: "Off limits" }),
      }),
    );
    const { workspace } = (await made.json()) as { workspace: { id: string } };

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/workspaces/${workspace.id}/activate`, {
        method: "POST",
        headers: bearer(agent.access_token),
      }),
    );
    expect(response.status).toBe(403);

    // And the refusal is real: the session was not moved behind it.
    const sessions = await db.pool.query<{ activeOrganizationId: string | null }>(
      `SELECT s."activeOrganizationId" FROM session s
         JOIN "user" u ON u.id = s."userId" WHERE u.email = $1`,
      ["agentuser@example.test"],
    );
    for (const row of sessions.rows) {
      expect(row.activeOrganizationId).not.toBe(workspace.id);
    }
  });

  it("re-checks membership rather than trusting the request", async () => {
    await account("removed@example.test");
    const { rows } = await db.pool.query<{ id: string }>(
      `SELECT id FROM "user" WHERE email = $1`,
      ["removed@example.test"],
    );
    const userId = rows[0]!.id;
    const second = await insertWorkspace(db.pool, userId, "Briefly mine");

    expect(await activateWorkspace(db.pool, userId, second.id)).not.toBeNull();

    // A token can outlive a membership.
    await db.pool.query(`DELETE FROM member WHERE "organizationId" = $1 AND "userId" = $2`, [
      second.id,
      userId,
    ]);
    expect(await activateWorkspace(db.pool, userId, second.id)).toBeNull();
  });

  it("lists both once a second one exists, oldest first", async () => {
    await account("two@example.test");
    const { rows } = await db.pool.query<{ id: string }>(
      `SELECT id FROM "user" WHERE email = $1`,
      ["two@example.test"],
    );
    const userId = rows[0]!.id;
    await insertWorkspace(db.pool, userId, "Later one");

    const list = await membershipsFor(db.pool, userId);
    expect(list).toHaveLength(2);
    // The personal workspace came first and stays first, so a switcher does
    // not reshuffle itself as workspaces are added.
    expect(list[0]!.name).toBe("Switcher's workspace");
    expect(list[1]!.name).toBe("Later one");
  });
});
