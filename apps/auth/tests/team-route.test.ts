/**
 * The invite route, through the Worker, with a token a real client holds.
 *
 * `team.test.ts` calls `invite()` directly with a stub sender. That proves
 * the rows and the refusals and says nothing about the route around them —
 * which is exactly where the bug was. Inviting from the app answered **500**
 * and created the invitation anyway: the insert succeeded, the email failed
 * to build, and the throw escaped `sendQuietly` because the template is
 * rendered as an *argument* to it. The caller retried and was told the person
 * already had an invitation waiting.
 *
 * # Why the token is earned rather than handed over
 *
 * `bearer.ts` refuses a token with no `client_id` (D-089), so a session JWT
 * from `/api/auth/token` is not enough: only one issued through the OAuth
 * flow works, which is the one the desktop holds. So this performs the flow —
 * register, authorize, sign in, consent, exchange — and then calls the route
 * the way the app does. Anything less would be testing a door nobody uses.
 *
 * # What this still cannot see
 *
 * It runs in Node. The failure that caused the outage was
 * `TypeError: render2 is not a function`, which only happens in **workerd**,
 * where `@react-email/components` resolves `render` to its browser build. No
 * Node test can reproduce that; `cargo xtask check` guards the import
 * instead, and `apps/api`'s live suite has no way to authenticate against
 * this app to cover it from the other side.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, workerConnectionString, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import type { Env } from "../src/env";
import type { SendResult } from "../src/email/send";
import worker from "../src/index";

let db: TestDb;
let env: Env;

const AUTH_URL = "http://localhost:8787";
const API_URL = "http://localhost:8788";
const APP_URL = "http://localhost:5173";
const REDIRECT = "http://127.0.0.1:51734/callback";
// RFC 7636's own appendix pair, so the challenge is not something this test
// computed with the code it is checking.
const VERIFIER = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const PASSWORD = "correct-horse-battery-staple";

beforeAll(async () => {
  db = await freshDb("teamroute");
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

function fetchWorker(request: Request) {
  return worker.fetch(request, env, {} as ExecutionContext);
}

function auth() {
  return createAuth(env, {
    pool: db.pool,
    sender: async (): Promise<SendResult> => ({ ok: true, id: "test" }),
    stripeClient: {} as never,
  });
}

function jar() {
  const store = new Map<string, string>();
  return {
    take(response: Response) {
      for (const raw of response.headers.getSetCookie?.() ?? []) {
        const pair = raw.split(";")[0]!;
        const split = pair.indexOf("=");
        if (split > 0) store.set(pair.slice(0, split).trim(), pair.slice(split + 1).trim());
      }
    },
    header() {
      return [...store].map(([k, v]) => `${k}=${v}`).join("; ");
    },
  };
}

/** The signed query a page carries forward, as a browser would read it. */
function hiddenQuery(html: string): string {
  const match = html.match(/name="oauth_query" value="([^"]*)"/);
  expect(match, "the page must carry the signed query forward").toBeTruthy();
  return match![1]!.replace(/&amp;/g, "&").replace(/&quot;/g, '"').replace(/&#39;/g, "'");
}

/**
 * An account, and a first-party access token for it.
 *
 * The whole flow, because `bearer.ts` will not take anything less.
 */
async function signedIn(label: string): Promise<{ email: string; token: string }> {
  const email = `${label}-${crypto.randomUUID().slice(0, 8)}@example.test`;
  const created = await auth().handler(
    new Request(`${AUTH_URL}/api/auth/sign-up/email`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password: PASSWORD, name: "Test Person" }),
    }),
  );
  expect(created.status, await created.clone().text()).toBeLessThan(400);

  const registered = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/register`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        client_name: "Team Route Test",
        redirect_uris: [REDIRECT],
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
        application_type: "native",
      }),
    }),
  );
  const clientId = ((await registered.json()) as Record<string, string>).client_id!;

  const authorize = new URL(`${AUTH_URL}/api/auth/oauth2/authorize`);
  for (const [k, v] of Object.entries({
    client_id: clientId,
    response_type: "code",
    redirect_uri: REDIRECT,
    scope: "openid profile email offline_access",
    state: "route-state",
    code_challenge: CHALLENGE,
    code_challenge_method: "S256",
    resource: `${API_URL}/mcp`,
  })) {
    authorize.searchParams.set(k, v);
  }

  const cookies = jar();
  const started = await fetchWorker(new Request(authorize));
  const loginUrl = new URL(started.headers.get("location")!, AUTH_URL);
  const loginPage = await fetchWorker(new Request(loginUrl, { headers: { accept: "text/html" } }));
  const loginHtml = await loginPage.text();

  const signIn = await fetchWorker(
    new Request(`${AUTH_URL}/agent/sign-in`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ email, password: PASSWORD, oauth_query: hiddenQuery(loginHtml) }),
    }),
  );
  cookies.take(signIn);

  const consentUrl = new URL(signIn.headers.get("location")!, AUTH_URL);
  const consent = await fetchWorker(
    new Request(consentUrl, { headers: { cookie: cookies.header(), accept: "text/html" } }),
  );
  const consentHtml = await consent.text();

  const allowed = await fetchWorker(
    new Request(`${AUTH_URL}/agent/consent`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded", cookie: cookies.header() },
      body: new URLSearchParams({ decision: "allow", oauth_query: hiddenQuery(consentHtml) }),
    }),
  );
  const code = new URL(allowed.headers.get("location")!).searchParams.get("code")!;

  const exchanged = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        code,
        redirect_uri: REDIRECT,
        client_id: clientId,
        code_verifier: VERIFIER,
        resource: `${API_URL}/mcp`,
      }),
    }),
  );
  const token = ((await exchanged.json()) as { access_token: string }).access_token;
  expect(token, "the flow must end in an access token").toBeTruthy();
  return { email, token };
}

/** A workspace this caller owns, and a token that names it. */
async function workspace(token: string): Promise<string> {
  const made = await fetchWorker(
    new Request(`${AUTH_URL}/workspaces`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
      body: JSON.stringify({ name: "Route team" }),
    }),
  );
  expect(made.status, await made.clone().text()).toBe(201);
  return ((await made.json()) as { workspace: { id: string } }).workspace.id;
}

function call(path: string, token: string, init: RequestInit = {}) {
  return fetchWorker(
    new Request(`${AUTH_URL}${path}`, {
      ...init,
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${token}`,
        ...(init.headers ?? {}),
      },
    }),
  );
}

/**
 * One owner and one workspace for the whole file.
 *
 * **Because the flow is expensive.** Each `signedIn` is a dozen
 * `worker.fetch` calls and each of those builds its own pool (`db.ts` says
 * why it must). Five of them ran Postgres out of clients while the other
 * suites were running beside it — "sorry, too many clients already", which
 * surfaces as a failure in whichever unrelated test was next. Tests here run
 * sequentially, so sharing is safe.
 */
let owner: { email: string; token: string };
let team: string;

beforeAll(async () => {
  owner = await signedIn("route");
  team = await workspace(owner.token);
}, 60_000);

describe("the invite route", () => {
  /** **The bug, frozen.** It answered 500 and wrote the row anyway, because
   * a mailer that cannot send threw past `sendQuietly` — the template is
   * rendered as an argument to it, not inside it. */
  it("answers 201 even when the mail cannot be sent", async () => {
    const reply = await call(`/workspaces/${team}/invitations`, owner.token, {
      method: "POST",
      body: JSON.stringify({ email: "invitee@example.test", role: "member" }),
    });
    expect(reply.status, await reply.clone().text()).toBe(201);

    const body = (await reply.json()) as { invitation: { id: string }; emailed: boolean };
    expect(body.invitation.id).toBeTruthy();
    // **`RESEND_API_KEY` here is `re_x`, so the send genuinely fails** — which
    // is the exact condition that used to answer 500 with the row already
    // written. The route must succeed and say the mail did not go, because
    // the person who invited somebody is the only one who can tell them
    // another way.
    expect(body.emailed).toBe(false);
  });

  /** The row it reports is the row that exists; a 500 that still wrote left
   * these two disagreeing, which is how the bug announced itself. */
  it("lists back the invitation it just made", async () => {
    const made = await call(`/workspaces/${team}/invitations`, owner.token, {
      method: "POST",
      body: JSON.stringify({ email: "listed@example.test", role: "viewer" }),
    });
    const invitation = ((await made.json()) as { invitation: { id: string } }).invitation;

    const listed = await call(`/workspaces/${team}/invitations`, owner.token);
    expect(listed.status).toBe(200);
    const body = (await listed.json()) as {
      invitations: { id: string }[];
      permission: { manage: boolean; grantable: { id: string; label: string }[] };
    };
    expect(body.invitations.map((i) => i.id)).toContain(invitation.id);
    // The owner may manage, and the words come from here rather than from a
    // table in the client (D-048).
    expect(body.permission.manage).toBe(true);
    expect(body.permission.grantable).toContainEqual({ id: "member", label: "Can comment" });
  });

  it("withdraws one", async () => {
    const made = await call(`/workspaces/${team}/invitations`, owner.token, {
      method: "POST",
      body: JSON.stringify({ email: "gone@example.test", role: "member" }),
    });
    const invitation = ((await made.json()) as { invitation: { id: string } }).invitation;

    const gone = await call(
      `/workspaces/${team}/invitations/${invitation.id}`,
      owner.token,
      { method: "DELETE" },
    );
    expect(gone.status, await gone.clone().text()).toBe(200);

    const listed = await call(`/workspaces/${team}/invitations`, owner.token);
    const body = (await listed.json()) as { invitations: { id: string }[] };
    expect(body.invitations.map((i) => i.id)).not.toContain(invitation.id);
  });

  /** A workspace the caller is not in answers the same as one that does not
   * exist, so the route cannot be used to discover that an id is real. */
  it("refuses a workspace the caller is not in", async () => {
    // The one test that genuinely needs a second identity.
    const stranger = await signedIn("routestranger");

    const reply = await call(`/workspaces/${team}/invitations`, stranger.token, {
      method: "POST",
      body: JSON.stringify({ email: "nope@example.test", role: "member" }),
    });
    expect(reply.status).toBe(404);
  });
});
