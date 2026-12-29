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
import { freshDb, workerConnectionString, type TestDb } from "./support/db";
import { createAuth } from "../src/auth";
import { inferApplicationType } from "../src/registration";
import type { Env } from "../src/env";
import type { SendResult } from "../src/email/send";
import worker from "../src/index";
import { agentRoutes } from "../src/agent/routes";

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
async function connect(email: string, clientId: string, redirect: string = REDIRECT) {
  const cookies = jar();

  // 1. The harness opens the browser at `authorize`. Signed out, so this
  //    lands on sign-in with the signed query attached.
  const authorized = await fetchWorker(new Request(authorizeUrl(clientId, { redirect_uri: redirect })));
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
  expect(callback.origin).toBe(new URL(redirect).origin);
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
        redirect_uri: redirect,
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

/**
 * **Three ways in, and all three have to resume the same request.**
 *
 * For a week this screen offered email and password only, while GitHub and
 * Google were configured, published and working — so the desktop app's own
 * sign-in button led to a form a new user had no account for. The failure was
 * not that social sign-in was broken; it was that nothing rendered it.
 */
describe("the sign-in screen", () => {
  /** Walk an authorize request to the rendered screen, in either mode. */
  async function screen(clientId: string, mode: "sign-in" | "sign-up" = "sign-in") {
    const authorized = await fetchWorker(new Request(authorizeUrl(clientId)));
    const url = new URL(authorized.headers.get("location")!, AUTH_URL);
    const page = await fetchWorker(
      new Request(`${AUTH_URL}/agent/${mode}${url.search}`, { headers: { accept: "text/html" } }),
    );
    expect(page.status).toBe(200);
    const html = await page.text();
    return { html, query: hiddenQuery(html) };
  }

  it("offers GitHub, Google and a password, each carrying the signed query", async () => {
    const { body: client } = await register({ client_name: "Fresh for macOS" });
    const { html } = await screen(client.client_id!);

    expect(html).toContain("Continue with GitHub");
    expect(html).toContain("Continue with Google");
    expect(html).toContain('type="password"');
    // A form missing the hidden field would sign somebody in and strand them.
    const forms = html.match(/<form[\s\S]*?<\/form>/g) ?? [];
    expect(forms).toHaveLength(3);
    for (const form of forms) expect(form).toContain('name="oauth_query"');
  });

  it("says continue, not that our own app wants permission", async () => {
    const { body: client } = await register({ client_name: "Fresh for macOS" });
    const { html } = await screen(client.client_id!);

    expect(html).toContain("Continue to");
    expect(html).toContain("Fresh for macOS");
    expect(html).not.toContain("is asking to connect");
  });

  for (const [provider, host] of [
    ["github", "github.com"],
    ["google", "accounts.google.com"],
  ] as const) {
    it(`sends ${provider} to ${host} with the request still attached`, async () => {
      const { body: client } = await register({ client_name: `Harness ${provider}` });
      const { query } = await screen(client.client_id!);

      const response = await fetchWorker(
        new Request(`${AUTH_URL}/agent/social`, {
          method: "POST",
          headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({ provider, oauth_query: query }),
        }),
      );

      expect(response.status, await response.clone().text()).toBe(303);
      expect(new URL(response.headers.get("location")!).host).toBe(host);

      // **The redirect is the easy half.** What has to be true as well is that
      // the authorization request rides across the provider round trip: the
      // plugin puts it in the state record's `serverContext`, and the callback
      // reads it back to resume `authorize`. Without it the callback creates a
      // session and stops, leaving the agent waiting on a code that never
      // comes — a failure a 303 to the right host looks perfectly fine in.
      // **The redirect is the easy half.** What has to be true as well is that
      // the authorization request rides across the provider round trip, so the
      // callback can resume `authorize` and hand the agent its code. Without
      // it the callback creates a session and stops, leaving the agent waiting
      // on a code that never comes — a failure a 303 to the right host looks
      // perfectly fine in.
      //
      // It rides on `callbackURL`. It used to ride in the state's
      // `serverContext`, put there by the provider plugin's `before` hook —
      // until core's `/sign-in/social` began validating its body against a
      // schema that does not know `oauth_query` and stripping the field, so
      // the hook stopped matching and nothing errored.
      const { rows } = await db.pool.query<{ value: string }>(`SELECT value FROM verification`);
      // Matched on *this* client: both providers run against one schema, so
      // taking the first resume URL finds whichever test ran before.
      const resumed = rows
        .map((row) => JSON.parse(row.value) as { callbackURL?: string })
        .map((state) => state.callbackURL ?? "")
        .filter((url) => url.includes("/agent/resume"))
        .map((url) => new URL(url).searchParams.get("oauth_query") ?? "")
        .find((query) => new URLSearchParams(query).get("client_id") === client.client_id);

      expect(resumed, "no state record came back to /agent/resume for this client").toBeTruthy();
      expect(resumed, "and it must still be signed").toContain("sig=");
    });
  }

  it("refuses a provider the page did not offer", async () => {
    const { body: client } = await register({ client_name: "Harness bogus" });
    const { query } = await screen(client.client_id!);

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/agent/social`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ provider: "evil", oauth_query: query }),
      }),
    );
    expect(response.status).toBe(400);
  });

  it("lets a brand new account sign up and land on consent", async () => {
    const { body: client } = await register({ client_name: "Harness signup" });
    const { html, query } = await screen(client.client_id!, "sign-up");
    expect(html).toContain("Create account");

    const response = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-up`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          name: "New Person",
          email: "brand-new@example.test",
          password: PASSWORD,
          oauth_query: query,
        }),
      }),
    );

    expect(response.status, await response.clone().text()).toBe(303);
    expect(new URL(response.headers.get("location")!, AUTH_URL).pathname).toBe("/agent/consent");
  });

  it("offers sign-up from sign-in without restarting the request", async () => {
    const { body: client } = await register({ client_name: "Harness switch" });
    const { html, query } = await screen(client.client_id!);

    const link = html.match(/href="\/agent\/sign-up\?([^"]*)"/);
    expect(link, "sign-in must link to sign-up").toBeTruthy();
    expect(link![1]!.replace(/&amp;/g, "&")).toBe(query);
  });
});

/**
 * The desktop app names its provider before a browser ever opens.
 *
 * Without this, every button on the desktop's own first screen led to the same
 * page asking the same question again — three choices made twice, which is how
 * one product starts to feel like two.
 */
describe("a client that already knows which provider it wants", () => {
  it("goes straight there", async () => {
    const { body: client } = await register({ client_name: "Fresh for macOS" });
    const authorized = await fetchWorker(
      new Request(`${authorizeUrl(client.client_id!)}&fresh_provider=github`),
    );

    expect(authorized.status).toBe(302);
    const url = new URL(authorized.headers.get("location")!, AUTH_URL);
    expect(url.pathname).toBe("/agent/sign-in");

    const started = await fetchWorker(new Request(url, { headers: { accept: "text/html" } }));
    expect(started.status, await started.clone().text()).toBe(303);
    expect(new URL(started.headers.get("location")!).host).toBe("github.com");
  });

  it("is signed, so a forged link cannot choose a provider for somebody", async () => {
    // Measured against better-auth 1.7.31 on 2026-12-26: `authorize` carries
    // parameters it does not recognise into the signed query *and* names them
    // in `ba_param`, so the hint is covered by the signature. That is the
    // whole reason this is a query parameter rather than something smuggled
    // in the path — and if a future version stops signing extras, this test
    // fails rather than the hint quietly becoming attacker-controlled.
    const { body: client } = await register({ client_name: "Fresh for macOS" });
    const authorized = await fetchWorker(
      new Request(`${authorizeUrl(client.client_id!)}&fresh_provider=google`),
    );
    const params = new URL(authorized.headers.get("location")!, AUTH_URL).searchParams;

    expect(params.get("fresh_provider")).toBe("google");
    expect(params.getAll("ba_param")).toContain("fresh_provider");

    // Tampering with it must invalidate the whole query, not just the hint.
    params.set("fresh_provider", "github");
    const tampered = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-in?${params}`, { headers: { accept: "text/html" } }),
    );
    expect(tampered.status).toBe(400);
  });

  it("ignores a provider it does not have, rather than failing the sign-in", async () => {
    const { body: client } = await register({ client_name: "Fresh for macOS" });
    const authorized = await fetchWorker(
      new Request(`${authorizeUrl(client.client_id!)}&fresh_provider=myspace`),
    );
    const url = new URL(authorized.headers.get("location")!, AUTH_URL);
    const page = await fetchWorker(new Request(url, { headers: { accept: "text/html" } }));

    expect(page.status).toBe(200);
    expect(await page.text()).toContain("Continue with GitHub");
  });
});

/**
 * Every request this Worker builds for better-auth carries an `Origin`.
 *
 * **This is the test that did not exist.** Consent came back
 * `403 Missing or null Origin` in production while every test here passed:
 * better-auth applies a CSRF check to state-changing requests carrying a
 * session, a `Request` built in code has no `Origin` unless you set one, and
 * the check is not enforced against a localhost base URL — so the suite drove
 * the same broken path and saw nothing. The person was told their request had
 * expired, which it had not.
 *
 * It asserts on the request we hand the provider rather than on the answer,
 * because the answer is only wrong on a host these tests do not run against.
 */
describe("the requests this Worker makes to better-auth", () => {
  /** A stand-in provider that records what it was handed. */
  function spy() {
    const seen: Request[] = [];
    return {
      seen,
      auth: {
        handler: async (request: Request) => {
          seen.push(request);
          return new Response(JSON.stringify({ url: `${APP_URL}/after`, redirect: true }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        },
      },
    };
  }

  async function routed(path: string, body: Record<string, string>) {
    const { Hono } = await import("hono");
    const probe = spy();
    const app = new Hono<{ Bindings: Env }>();
    agentRoutes(app as never, { auth: () => probe.auth, pool: () => db.pool });

    const response = await app.fetch(
      new Request(`${AUTH_URL}${path}`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams(body),
      }),
      env,
    );
    return { response, sent: probe.seen[0] };
  }

  /** A genuine signed query, because every one of these verifies it first. */
  async function signedQuery() {
    const { body: client } = await register({ client_name: "Origin probe" });
    const authorized = await fetchWorker(new Request(authorizeUrl(client.client_id!)));
    return new URL(authorized.headers.get("location")!, AUTH_URL).search.slice(1);
  }

  it("sets it on sign-in, sign-up, social and consent alike", async () => {
    const query = await signedQuery();
    const cases: Array<[string, Record<string, string>]> = [
      ["/agent/sign-in", { email: "a@example.test", password: PASSWORD, oauth_query: query }],
      ["/agent/sign-up", { name: "A", email: "b@example.test", password: PASSWORD, oauth_query: query }],
      ["/agent/social", { provider: "github", oauth_query: query }],
      ["/agent/consent", { decision: "allow", oauth_query: query }],
    ];

    for (const [path, body] of cases) {
      const { sent } = await routed(path, body);
      expect(sent, `${path} never called the provider`).toBeTruthy();
      // **Assert `referer`, not just `origin`.** `Origin` is a forbidden
      // request header: workerd strips it from a constructed `Request` and
      // Node does not, so an `origin`-only assertion is green here and means
      // nothing in production. `referer` survives both, and better-auth
      // accepts either.
      expect(sent!.headers.get("referer"), `${path} sent no Referer`)
        .toMatch(new RegExp(`^${new URL(AUTH_URL).origin}/`));
      expect(sent!.headers.get("origin"), `${path} sent no Origin`).toBe(new URL(AUTH_URL).origin);
    }
  });

  it("passes the browser's cookie on to consent, which needs the session", async () => {
    const query = await signedQuery();
    const { Hono } = await import("hono");
    const probe = spy();
    const app = new Hono<{ Bindings: Env }>();
    agentRoutes(app as never, { auth: () => probe.auth, pool: () => db.pool });

    await app.fetch(
      new Request(`${AUTH_URL}/agent/consent`, {
        method: "POST",
        headers: {
          "content-type": "application/x-www-form-urlencoded",
          cookie: "probe-session=abc",
        },
        body: new URLSearchParams({ decision: "allow", oauth_query: query }),
      }),
      env,
    );
    expect(probe.seen[0]!.headers.get("cookie")).toBe("probe-session=abc");
  });
});

/**
 * The desktop binds a **different port every launch** than the one it
 * registered, and both halves of the flow have to accept that.
 *
 * `apps/desktop/src/auth.rs` registers once, caches the client id in the
 * keychain, and then binds port 0 — the OS picks. Re-registering per launch
 * would mean a new `oauthClient` row every time somebody opens the app.
 *
 * Two different rules make it work, which is why it needs a test rather than a
 * note: `/authorize` matches a native client's redirect while **ignoring the
 * loopback port** (RFC 8252 §7.3), and the token endpoint compares against the
 * redirect bound to the *code*, not against the registered list. Either one
 * tightening would break sign-in for every user on every launch, and nothing
 * else here would notice.
 */
describe("coming back from a provider", () => {
  /** The signed query the sign-in page carries, for a fresh client. */
  async function signedFor(clientId: string): Promise<string> {
    const authorized = await fetchWorker(new Request(authorizeUrl(clientId)));
    const url = new URL(authorized.headers.get("location")!, AUTH_URL);
    const page = await fetchWorker(
      new Request(`${AUTH_URL}/agent/sign-in${url.search}`, { headers: { accept: "text/html" } }),
    );
    expect(page.status).toBe(200);
    return hiddenQuery(await page.text());
  }

  it("resumes the authorization request it was given", async () => {
    const { body: client } = await register({ client_name: "Resume harness" });
    const query = await signedFor(client.client_id!);

    const resumed = await fetchWorker(
      new Request(`${AUTH_URL}/agent/resume?oauth_query=${encodeURIComponent(query)}`),
    );
    expect(resumed.status).toBe(302);

    const target = new URL(resumed.headers.get("location")!);
    expect(target.pathname).toBe("/api/auth/oauth2/authorize");
    expect(target.searchParams.get("client_id")).toBe(client.client_id);
  });

  it("refuses a request that Fresh did not sign", async () => {
    // Otherwise this is an open redirect into `authorize` with whatever
    // parameters somebody put in a link.
    const forged = new URLSearchParams({
      response_type: "code",
      client_id: "whatever",
      redirect_uri: "https://evil.test/callback",
    });
    const refused = await fetchWorker(
      new Request(`${AUTH_URL}/agent/resume?oauth_query=${encodeURIComponent(forged.toString())}`),
    );
    expect(refused.status).toBeGreaterThanOrEqual(400);
    expect(refused.headers.get("location")).toBeNull();
  });
});

describe("a native client that binds a different port than it registered", () => {
  it("authorizes and exchanges on the port it actually bound", async () => {
    const email = await account("ephemeral-port@example.test");
    const { body: client } = await register({
      client_name: "Fresh for macOS",
      redirect_uris: ["http://127.0.0.1:51734/callback"],
    });

    const bound = "http://127.0.0.1:51790/callback";
    const { token, body } = await connect(email, client.client_id!, bound);

    expect(token.status, await token.clone().text()).toBe(200);
    expect(body.access_token, "a bound port must still yield a token").toBeTruthy();
    expect(body.refresh_token, "offline_access was requested").toBeTruthy();
  });

  it("still refuses a redirect that is not loopback at all", async () => {
    // The port is flexible; the host is not. Without this, "ignores the port"
    // could quietly become "ignores the redirect".
    const { body: client } = await register({
      client_name: "Fresh for macOS",
      redirect_uris: ["http://127.0.0.1:51734/callback"],
    });
    const response = await fetchWorker(
      new Request(authorizeUrl(client.client_id!, { redirect_uri: "https://evil.example/callback" })),
    );
    const location = response.headers.get("location") ?? "";
    expect(location).not.toContain("evil.example");
  });
});
