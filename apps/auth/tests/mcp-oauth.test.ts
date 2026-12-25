/**
 * The OAuth 2.1 flow an unmodified agent harness performs, end to end.
 *
 * **The test that matters is a harness connecting given nothing but a URL.**
 * Everything here is driven the way one actually behaves: discover, register
 * itself, open a browser, and exchange a code with PKCE. Where a step is a
 * browser's, it goes through the Worker rather than better-auth's handler —
 * the registration fix and both pages live in Hono middleware and routes, so
 * calling the handler directly would test a path nobody takes. That mistake
 * has already been made once in this package, in `cookie-scope.test.ts`'s
 * ancestor, and it passed while the real path was wide open.
 *
 * Two findings are frozen here as regressions, both measured against
 * better-auth 1.7.31 on 2026-12-25:
 *
 * 1. Dynamic client registration is **off by default** — the endpoint answered
 *    `403 access_denied` and no `registration_endpoint` was advertised. A
 *    harness had no way to obtain a client id, so none could connect at all.
 * 2. A registration with a loopback redirect and no `application_type` was
 *    **rejected**, because OIDC defaults the field to `web` and a web client
 *    must use https. That is the shape harnesses actually send.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, DATABASE_URL, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import { inferApplicationType } from "../src/registration";
import type { Env } from "../src/env";
import type { SendResult } from "../src/email/send";
import worker from "../src/index";

let db: TestDb;

const AUTH_URL = "http://localhost:8787";
const API_URL = "http://localhost:8788";
const APP_URL = "http://localhost:5173";
const RESOURCE = `${API_URL}/mcp`;
const REDIRECT = "http://127.0.0.1:51734/callback";

// A real S256 pair from RFC 7636's own appendix, so the challenge is not
// something this test computed with the same code it is checking.
const VERIFIER = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

const PASSWORD = "correct-horse-battery-staple";

let env: Env;

function auth() {
  return createAuth(env, {
    pool: db.pool,
    sender: async (): Promise<SendResult> => ({ ok: true, id: "test" }),
    stripeClient: {} as never,
  });
}

/** Through the Worker: Hono middleware and the `/agent/*` routes are the path. */
function fetchWorker(request: Request) {
  return worker.fetch(request, env, {} as ExecutionContext);
}

beforeAll(async () => {
  db = await freshDb("mcpoauth");
  // The Worker builds its own pool from the binding, so it has to be pointed
  // at this file's schema or it would run against the shared one.
  const url = new URL(DATABASE_URL);
  url.searchParams.set("options", `-c search_path=${db.schema}`);
  env = {
    FRESH_DB: { connectionString: url.toString() },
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

/** Register exactly as a harness does: no client id, no human, no secret. */
async function register(overrides: Record<string, unknown> = {}) {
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
  return { status: response.status, body: (await response.json()) as Record<string, string> };
}

/** Create an account, then hand back only the address: the flow signs in itself. */
async function account(email: string): Promise<string> {
  const response = await auth().handler(
    new Request(`${AUTH_URL}/api/auth/sign-up/email`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password: PASSWORD, name: "Test Person" }),
    }),
  );
  expect(response.status, await response.clone().text()).toBeLessThan(400);
  return email;
}

function authorizeUrl(clientId: string, extra: Record<string, string> = {}) {
  const url = new URL(`${AUTH_URL}/api/auth/oauth2/authorize`);
  const params: Record<string, string> = {
    response_type: "code",
    client_id: clientId,
    redirect_uri: REDIRECT,
    scope: "openid profile email offline_access",
    state: "harness-state",
    code_challenge: CHALLENGE,
    code_challenge_method: "S256",
    resource: RESOURCE,
    ...extra,
  };
  for (const [key, value] of Object.entries(params)) {
    if (value !== "") url.searchParams.set(key, value);
  }
  return url;
}

/** A cookie jar, because the browser half of this flow needs one. */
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

/** Pull the hidden `oauth_query` out of a rendered page, as a browser would. */
function hiddenQuery(html: string): string {
  const match = html.match(/name="oauth_query" value="([^"]*)"/);
  expect(match, "the page must carry the signed query forward").toBeTruthy();
  return match![1]!.replace(/&amp;/g, "&").replace(/&quot;/g, '"').replace(/&#39;/g, "'");
}

/**
 * Everything from an authorize request to an access token, through the pages.
 * Returns the token response, so each test can assert on a different part.
 */
async function connect(email: string, clientId: string) {
  const cookies = jar();

  // 1. The harness opens the browser at `authorize`. Signed out, so this
  //    lands on sign-in with the signed query attached.
  const authorized = await fetchWorker(new Request(authorizeUrl(clientId)));
  expect(authorized.status).toBe(302);
  const loginUrl = new URL(authorized.headers.get("location")!);
  expect(loginUrl.pathname).toBe("/agent/sign-in");

  // 2. The sign-in page renders, naming the agent.
  const loginPage = await fetchWorker(new Request(loginUrl, { headers: { accept: "text/html" } }));
  expect(loginPage.status).toBe(200);
  const loginHtml = await loginPage.text();

  // 3. The person signs in. The form carries the signed query, which is what
  //    resumes the authorization rather than merely creating a session.
  const signedIn = await fetchWorker(
    new Request(`${AUTH_URL}/agent/sign-in`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ email, password: PASSWORD, oauth_query: hiddenQuery(loginHtml) }),
    }),
  );
  expect(signedIn.status, "sign-in must redirect onward").toBe(303);
  cookies.take(signedIn);
  const consentUrl = new URL(signedIn.headers.get("location")!, AUTH_URL);
  expect(consentUrl.pathname).toBe("/agent/consent");

  // 4. The consent screen.
  const consent = await fetchWorker(
    new Request(consentUrl, { headers: { cookie: cookies.header(), accept: "text/html" } }),
  );
  expect(consent.status).toBe(200);
  const consentHtml = await consent.text();

  // 5. Allow.
  const allowed = await fetchWorker(
    new Request(`${AUTH_URL}/agent/consent`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded", cookie: cookies.header() },
      body: new URLSearchParams({ decision: "allow", oauth_query: hiddenQuery(consentHtml) }),
    }),
  );
  expect(allowed.status, "allowing must redirect to the client").toBe(303);
  const callback = new URL(allowed.headers.get("location")!);
  expect(callback.origin).toBe(new URL(REDIRECT).origin);
  expect(callback.searchParams.get("state")).toBe("harness-state");
  const code = callback.searchParams.get("code");
  expect(code, "the callback must carry an authorization code").toBeTruthy();

  // 6. The harness exchanges the code with its verifier.
  const token = await fetchWorker(
    new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        code: code!,
        redirect_uri: REDIRECT,
        client_id: clientId,
        code_verifier: VERIFIER,
        resource: RESOURCE,
      }),
    }),
  );

  return {
    token,
    body: (await token.clone().json()) as { access_token: string; refresh_token?: string; expires_in?: number },
    consentHtml,
    loginHtml,
  };
}

function claims(jwt: string): Record<string, unknown> {
  return JSON.parse(Buffer.from(jwt.split(".")[1]!, "base64url").toString("utf8"));
}

describe("inferring a native client from the redirects it asks for", () => {
  // The rule, exercised directly. The middleware is a thin wrapper around it,
  // so this is where the edges belong.
  const base = { client_name: "x", redirect_uris: ["http://127.0.0.1:51734/callback"] };

  it("treats a loopback-only registration as native", () => {
    expect(inferApplicationType(base)).toMatchObject({ application_type: "native" });
  });

  it("accepts every loopback host RFC 8252 names", () => {
    for (const host of ["127.0.0.1", "localhost", "[::1]"]) {
      expect(
        inferApplicationType({ ...base, redirect_uris: [`http://${host}:9999/cb`] }),
        host,
      ).toMatchObject({ application_type: "native" });
    }
  });

  it("treats a private-use scheme as native", () => {
    expect(
      inferApplicationType({ ...base, redirect_uris: ["com.example.agent:/callback"] }),
    ).toMatchObject({ application_type: "native" });
  });

  it("leaves a declared type alone, in both directions", () => {
    // We fill a gap; we never overrule a client that answered the question.
    for (const declared of ["web", "native"]) {
      const body = { ...base, application_type: declared };
      expect(inferApplicationType(body)).toBe(body);
    }
  });

  it("leaves an https registration alone", () => {
    const body = { ...base, redirect_uris: ["https://agent.example/callback"] };
    expect(inferApplicationType(body)).toBe(body);
  });

  it("leaves a mixed registration alone", () => {
    // One web redirect makes it a web client, and inferring `native` would be
    // relaxing a rule rather than reading one.
    const body = { ...base, redirect_uris: ["http://127.0.0.1:9999/cb", "https://agent.example/cb"] };
    expect(inferApplicationType(body)).toBe(body);
  });

  it("leaves a non-loopback http registration alone", () => {
    // This one *should* be refused, and refusing it is the provider's job.
    const body = { ...base, redirect_uris: ["http://agent.example/cb"] };
    expect(inferApplicationType(body)).toBe(body);
  });

  it("passes through bodies it cannot read", () => {
    for (const body of [null, "string", 42, { client_name: "x" }, { ...base, redirect_uris: [] }]) {
      expect(inferApplicationType(body)).toBe(body);
    }
  });
});

describe("discovery, as a harness performs it", () => {
  it("advertises an endpoint a harness can register at", async () => {
    const response = await fetchWorker(
      new Request(`${AUTH_URL}/.well-known/oauth-authorization-server`),
    );
    expect(response.status).toBe(200);
    const metadata = (await response.json()) as Record<string, unknown>;

    // Absent until registration was enabled, which is what made the server
    // undiscoverable to a client that has no pre-issued id.
    expect(metadata.registration_endpoint).toBe(`${AUTH_URL}/api/auth/oauth2/register`);
    expect(metadata.issuer).toBe(AUTH_URL);
    expect(metadata.code_challenge_methods_supported).toContain("S256");
    expect(metadata.grant_types_supported).toContain("authorization_code");
    expect(metadata.grant_types_supported).toContain("refresh_token");
  });

  it("names the protected resource and the server that guards it (RFC 9728)", async () => {
    const response = await fetchWorker(
      new Request(`${AUTH_URL}/.well-known/oauth-protected-resource`),
    );
    expect(response.status).toBe(200);
    const metadata = (await response.json()) as { resource: string; authorization_servers: string[] };
    expect(metadata.resource).toBe(RESOURCE);
    expect(metadata.authorization_servers).toContain(AUTH_URL);
  });
});

describe("dynamic client registration", () => {
  it("accepts a loopback redirect with no application_type", async () => {
    // The exact body a harness sends. This returned 400 before
    // `registration.ts`, and 403 before registration was enabled at all.
    const { status, body } = await register();
    expect(status, JSON.stringify(body)).toBe(201);
    expect(body.client_id).toBeTruthy();
    expect(body.redirect_uris).toContain(REDIRECT);
  });

  it("issues a public client, holding no secret", async () => {
    const { body } = await register({ client_name: "Public" });
    // Open registration is only safe because what it mints is a name, not an
    // authority: no secret, and nothing usable until a human consents.
    expect(body.client_secret).toBeUndefined();
    expect(body.token_endpoint_auth_method).toBe("none");
  });

  it("still refuses a redirect that is genuinely invalid", async () => {
    // The inference must not have become a way around validation.
    const { status } = await register({ redirect_uris: ["http://agent.example/callback"] });
    expect(status).toBeGreaterThanOrEqual(400);
  });
});

describe("the whole flow", () => {
  it("gets a harness from a bare URL to a working access token", async () => {
    const email = await account("harness@example.test");
    const { body: client } = await register({ client_name: "Claude Code" });
    const { token, body } = await connect(email, client.client_id!);

    expect(token.status, JSON.stringify(body)).toBe(200);
    expect(typeof body.access_token).toBe("string");
    expect(body.refresh_token, "offline_access must yield a refresh token").toBeTruthy();
  });

  it("binds the token to our resource and nobody else's (RFC 8707)", async () => {
    const email = await account("audience@example.test");
    const { body: client } = await register();
    const { body } = await connect(email, client.client_id!);
    const payload = claims(body.access_token);

    const audience = Array.isArray(payload.aud) ? payload.aud : [payload.aud];
    expect(audience).toContain(RESOURCE);
    expect(payload.iss).toBe(AUTH_URL);
  });

  it("carries the workspace and role apps/api authorizes on", async () => {
    const email = await account("claims@example.test");
    const { body: client } = await register();
    const { body } = await connect(email, client.client_id!);
    const payload = claims(body.access_token) as { org?: string; role?: string; sub?: string };

    // Without these, `crates/apiauth` builds `Caller { role: None }` and reads
    // it as a personal context with nothing to check — which would make an
    // agent's token broader than the person who granted it.
    const { rows } = await db.pool.query<{ organizationId: string; role: string }>(
      `SELECT m."organizationId", m.role FROM member m
         JOIN "user" u ON u.id = m."userId" WHERE u.email = $1`,
      [email],
    );
    expect(payload.org).toBe(rows[0]!.organizationId);
    expect(payload.role).toBe(rows[0]!.role);
    expect(payload.role).toBe("owner");
  });

  it("expires the access token in fifteen minutes, as D-045 requires", async () => {
    const email = await account("ttl@example.test");
    const { body: client } = await register();
    const { body } = await connect(email, client.client_id!);
    const payload = claims(body.access_token) as { iat: number; exp: number };

    // The provider's default is an hour. This asserts our configuration, not
    // its default, which is the only reason the assertion is worth anything.
    expect(payload.exp - payload.iat).toBe(900);
  });

  it("exchanges a refresh token for a new one, rotating it", async () => {
    const email = await account("refresh@example.test");
    const { body: client } = await register();
    const { body } = await connect(email, client.client_id!);

    const refreshed = await fetchWorker(
      new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "refresh_token",
          refresh_token: body.refresh_token!,
          client_id: client.client_id!,
          resource: RESOURCE,
        }),
      }),
    );
    const next = (await refreshed.json()) as { access_token?: string; refresh_token?: string };
    expect(refreshed.status, JSON.stringify(next)).toBe(200);
    expect(next.access_token).toBeTruthy();
    expect(next.refresh_token, "rotation: the old refresh token is spent").not.toBe(body.refresh_token);
  });
});

describe("what the flow refuses", () => {
  it("refuses an authorization with no PKCE challenge", async () => {
    const email = await account("nopkce@example.test");
    const { body: client } = await register();

    const response = await fetchWorker(
      new Request(authorizeUrl(client.client_id!, { code_challenge: "", code_challenge_method: "" })),
    );
    // Either a direct error or a redirect carrying one; what must not happen
    // is a usable authorization. PKCE is required, not merely supported.
    const location = response.headers.get("location") ?? "";
    const refused = response.status >= 400 || location.includes("error=");
    expect(refused, `status ${response.status} -> ${location}`).toBe(true);
    expect(location).not.toMatch(/[?&]code=/);
  });

  it("refuses a code exchanged with the wrong verifier", async () => {
    const email = await account("badverifier@example.test");
    const { body: client } = await register();
    const cookies = jar();

    const authorized = await fetchWorker(new Request(authorizeUrl(client.client_id!)));
    const loginHtml = await (await fetchWorker(
      new Request(new URL(authorized.headers.get("location")!), { headers: { accept: "text/html" } }),
    )).text();
    const signedIn = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-in`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ email, password: PASSWORD, oauth_query: hiddenQuery(loginHtml) }),
      }),
    );
    cookies.take(signedIn);
    const consentHtml = await (await fetchWorker(
      new Request(new URL(signedIn.headers.get("location")!, AUTH_URL), {
        headers: { cookie: cookies.header(), accept: "text/html" },
      }),
    )).text();
    const allowed = await fetchWorker(
      new Request(`${AUTH_URL}/agent/consent`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded", cookie: cookies.header() },
        body: new URLSearchParams({ decision: "allow", oauth_query: hiddenQuery(consentHtml) }),
      }),
    );
    const code = new URL(allowed.headers.get("location")!).searchParams.get("code")!;

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/api/auth/oauth2/token`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          code,
          redirect_uri: REDIRECT,
          client_id: client.client_id!,
          code_verifier: "a-different-verifier-entirely-0000000000000",
          resource: RESOURCE,
        }),
      }),
    );
    // The point of PKCE: holding the code is not enough.
    expect(response.status).toBeGreaterThanOrEqual(400);
  });

  it("denying returns no code to the agent", async () => {
    const email = await account("denier@example.test");
    const { body: client } = await register();
    const cookies = jar();

    const authorized = await fetchWorker(new Request(authorizeUrl(client.client_id!)));
    const loginHtml = await (await fetchWorker(
      new Request(new URL(authorized.headers.get("location")!), { headers: { accept: "text/html" } }),
    )).text();
    const signedIn = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-in`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ email, password: PASSWORD, oauth_query: hiddenQuery(loginHtml) }),
      }),
    );
    cookies.take(signedIn);
    const consentHtml = await (await fetchWorker(
      new Request(new URL(signedIn.headers.get("location")!, AUTH_URL), {
        headers: { cookie: cookies.header(), accept: "text/html" },
      }),
    )).text();

    const denied = await fetchWorker(
      new Request(`${AUTH_URL}/agent/consent`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded", cookie: cookies.header() },
        body: new URLSearchParams({ decision: "deny", oauth_query: hiddenQuery(consentHtml) }),
      }),
    );
    const location = denied.headers.get("location") ?? "";
    expect(location).not.toMatch(/[?&]code=/);
  });

  it("will not mint a token for somebody else's resource", async () => {
    // RFC 8707's actual point, and this todo's acceptance criterion. A harness
    // that asks for a resource we do not serve must not come away with a token
    // naming it — otherwise ours could be replayed at another MCP server.
    const email = await account("otherresource@example.test");
    const { body: client } = await register();

    const authorized = await fetchWorker(
      new Request(authorizeUrl(client.client_id!, { resource: "https://evil.example/mcp" })),
    );
    const location = authorized.headers.get("location") ?? "";

    if (authorized.status >= 400 || location.includes("error=")) {
      // Refused outright at authorize, which is the stronger answer.
      expect(location).not.toMatch(/[?&]code=/);
      return;
    }

    // Otherwise it must at least never *bind* the token to that resource:
    // `crates/apiauth` compares `aud` against its own identifiers, so a token
    // naming only someone else's resource is already refused there.
    const { body } = await connect(email, client.client_id!);
    const payload = claims(body.access_token);
    const audience = Array.isArray(payload.aud) ? payload.aud : [payload.aud];
    expect(audience).not.toContain("https://evil.example/mcp");
  });

  it("refuses a sign-in whose signed query was tampered with", async () => {
    const email = await account("tamper@example.test");
    const { body: client } = await register();
    const authorized = await fetchWorker(new Request(authorizeUrl(client.client_id!)));
    const query = new URL(authorized.headers.get("location")!).search.slice(1);

    // Change the workspace-visible part and keep the signature.
    const tampered = query.replace("harness-state", "attacker-state");
    const response = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-in`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ email, password: PASSWORD, oauth_query: tampered }),
      }),
    );
    expect(response.status).toBe(400);
  });

  it("will not render a consent screen from an unsigned link", async () => {
    // Otherwise a crafted URL could put any agent name and any workspace on a
    // genuine Fresh page, which is a phishing page we hosted ourselves.
    const forged = new URLSearchParams({
      client_id: "whatever",
      scope: "openid",
      redirect_uri: REDIRECT,
    });
    const response = await fetchWorker(
      new Request(`${AUTH_URL}/agent/consent?${forged}`, { headers: { accept: "text/html" } }),
    );
    expect(response.status).toBe(400);
    expect(await response.text()).not.toContain("Allow");
  });
});

describe("the consent screen", () => {
  it("names the workspace, the role and the account", async () => {
    const email = await account("screen@example.test");
    const { body: client } = await register({ client_name: "Cursor" });
    const { consentHtml } = await connect(email, client.client_id!);

    expect(consentHtml).toContain("Cursor");
    expect(consentHtml).toContain(email);
    // The role in the product's words, not the role table's (D-022).
    expect(consentHtml).toContain("full access, including billing and members");
    // `offline_access` was requested, so persistence must be stated.
    expect(consentHtml).toContain("Keep working after you close this window");
  });

  it("escapes a client name, which a stranger chose", async () => {
    // Open registration means `client_name` is attacker-controlled text that
    // we render on our own origin, next to a consent button.
    const email = await account("xss@example.test");
    const { body: client } = await register({
      client_name: '<script>alert("pwned")</script>',
    });
    const { consentHtml } = await connect(email, client.client_id!);

    expect(consentHtml).not.toContain("<script>alert");
    expect(consentHtml).toContain("&lt;script&gt;");
  });
});
