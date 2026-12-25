/**
 * The two pages a person sees when an agent asks for access.
 *
 * **Why the authorization server renders these rather than the editor.** The
 * browser that opens here was launched by a coding agent, against an
 * authorization server the agent discovered from a URL. The person on the other
 * end may not have the editor installed, may not have it running, and may not
 * be on the machine it is installed on. Sending them to the app to sign in and
 * consent would make the OAuth flow depend on a second deployment being up,
 * for a decision that is entirely the authorization server's — which is why
 * every OAuth provider hosts its own login and consent. (D-063.)
 *
 * It also keeps the signed authorization query on one origin. Handing it to
 * the app would spread a short-lived credential across two deployments to no
 * benefit.
 *
 * These pages are **server-rendered HTML with no JavaScript**, because a form
 * post is enough and this page must work in whatever browser the harness
 * decided to open, including one with scripting restricted.
 *
 * The editor's own sign-in screen is a different thing and still belongs to the
 * app: it is native chrome in `apps/desktop`, signing a person into their own
 * editor. This is the web page an agent's authorization lands on.
 */

import { roleSentence, type Grant } from "../grant";

/**
 * Escape text interpolated into HTML.
 *
 * Every value on these pages is attacker-influenced: a client name comes from
 * open dynamic registration, so `client_name` is literally a string a stranger
 * chose. A workspace name is chosen by a user. Nothing here is trusted.
 */
export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/**
 * The shared chrome: palette, type and the card both pages sit in.
 *
 * The palette is `docs/specs/0013-design-conventions.md`, with one deliberate
 * departure: the 10px workhorse size is for design-tool chrome, and this is an
 * ordinary web page read at arm's length in somebody else's browser, so it is
 * set at web sizes.
 *
 * Both themes are defined at token level and the body paints an explicit
 * background, so the page does not borrow a ground from the browser.
 */
function page(title: string, body: string): string {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<title>${escapeHtml(title)}</title>
<style>
:root {
  --bg: #FFFFFF; --panel: #FAFAFA; --well: #F1F1F3;
  --line: #11111118; --line-strong: #D4D4D8;
  --text: #11181C; --text-dim: #52525B; --text-faint: #8E8E96;
  --accent: #006FEE; --agent: #7E22CE; --reject: #A3093D;
  --shadow: 0 1px 2px #11111810, 0 8px 24px #11111814;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #141416; --panel: #1C1C1F; --well: #262629;
    --line: #FFFFFF14; --line-strong: #3A3A40;
    --text: #ECEDEE; --text-dim: #A1A1AA; --text-faint: #71717A;
    --accent: #006FEE; --agent: #A855F7; --reject: #F54180;
    --shadow: 0 1px 2px #00000040, 0 8px 24px #00000050;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0; min-height: 100vh; padding: 24px;
  display: flex; align-items: center; justify-content: center;
  background: var(--bg); color: var(--text);
  font: 15px/1.55 ui-sans-serif, -apple-system, "Inter", system-ui, sans-serif;
  -webkit-font-smoothing: antialiased;
}
main {
  width: 100%; max-width: 27rem;
  background: var(--panel); border: 1px solid var(--line);
  border-radius: 14px; box-shadow: var(--shadow);
  padding: 28px;
}
h1 { margin: 0 0 6px; font-size: 1.25rem; font-weight: 650; letter-spacing: -0.012em; text-wrap: balance; }
p { margin: 0 0 14px; color: var(--text-dim); }
.lede { margin-bottom: 20px; }
.agent-name { color: var(--text); font-weight: 600; }
dl { margin: 0 0 20px; display: grid; grid-template-columns: auto 1fr; gap: 9px 16px; align-items: baseline;
     border-top: 1px solid var(--line); padding-top: 16px; }
dt { color: var(--text-faint); font-size: 0.8125rem; text-transform: uppercase; letter-spacing: 0.055em; }
dd { margin: 0; color: var(--text); }
dd .muted, .muted { color: var(--text-dim); }
ul { margin: 0 0 20px; padding-left: 1.1rem; color: var(--text-dim); }
li { margin-bottom: 4px; }
.actions { display: flex; gap: 10px; margin-top: 4px; }
button {
  flex: 1; padding: 10px 16px; border-radius: 9px; font: inherit; font-weight: 560;
  cursor: pointer; border: 1px solid transparent; text-align: center;
}
button:focus-visible, input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.primary { background: var(--agent); color: #FFFFFF; }
.secondary { background: transparent; color: var(--text-dim); border-color: var(--line-strong); }
label { display: block; margin-bottom: 12px; font-size: 0.875rem; color: var(--text-dim); }
input {
  display: block; width: 100%; margin-top: 5px; padding: 9px 11px;
  background: var(--well); color: var(--text);
  border: 1px solid var(--line-strong); border-radius: 8px; font: inherit;
}
.error {
  margin: 0 0 16px; padding: 10px 12px; border-radius: 8px;
  background: #A3093D1F; color: var(--reject); font-size: 0.875rem;
}
.footnote { margin: 18px 0 0; padding-top: 14px; border-top: 1px solid var(--line);
            font-size: 0.8125rem; color: var(--text-faint); }
</style>
</head>
<body>
<main>
${body}
</main>
</body>
</html>
`;
}

/** A hidden field carrying the signed authorization query across a form post. */
function queryField(oauthQuery: string): string {
  return `<input type="hidden" name="oauth_query" value="${escapeHtml(oauthQuery)}">`;
}

/**
 * What the agent is asking for, in the product's language.
 *
 * Deliberately not the scope strings. `openid profile email offline_access`
 * describes an OAuth grant; it tells a designer nothing about what a coding
 * agent will be able to do to their files, which is the only question this
 * screen exists to answer (D-022's rule, applied outside the editor).
 *
 * `offline_access` is the one scope that genuinely changes the answer — it is
 * the difference between access that ends with the browser session and access
 * that persists — so it gets a line of its own.
 */
function permissionLines(scopes: readonly string[], grant: Grant): string[] {
  const lines = [
    `Read and change files in <strong>${escapeHtml(grant.workspaceName)}</strong>, ` +
      `limited to what your role allows: ${escapeHtml(roleSentence(grant.role))}.`,
    "See your name and email address.",
  ];
  if (scopes.includes("offline_access")) {
    lines.push("Keep working after you close this window, until you revoke it.");
  }
  return lines;
}

/** The consent screen. */
export function consentPage(input: {
  clientName: string;
  clientUri?: string | null;
  grant: Grant;
  scopes: readonly string[];
  userEmail: string;
  oauthQuery: string;
}): string {
  const name = escapeHtml(input.clientName);
  const link = input.clientUri
    ? ` <span class="muted">(${escapeHtml(input.clientUri)})</span>`
    : "";

  return page(
    `Allow ${input.clientName}?`,
    `<h1>Allow <span class="agent-name">${name}</span> to use Fresh?</h1>
<p class="lede">An agent is asking to connect to your workspace.${link}</p>
<dl>
  <dt>Workspace</dt><dd>${escapeHtml(input.grant.workspaceName)}</dd>
  <dt>Your role</dt><dd>${escapeHtml(input.grant.role)} <span class="muted">&mdash; ${escapeHtml(roleSentence(input.grant.role))}</span></dd>
  <dt>Account</dt><dd>${escapeHtml(input.userEmail)}</dd>
</dl>
<p>It will be able to:</p>
<ul>${permissionLines(input.scopes, input.grant).map((l) => `<li>${l}</li>`).join("")}</ul>
<form method="post" action="/agent/consent">
  ${queryField(input.oauthQuery)}
  <div class="actions">
    <button class="secondary" type="submit" name="decision" value="deny">Deny</button>
    <button class="primary" type="submit" name="decision" value="allow">Allow</button>
  </div>
</form>
<p class="footnote">An agent can never do more than your role allows, and this
grant covers one workspace. Anything it changes is a change you can see and undo.</p>`,
  );
}

/** The sign-in screen an unauthenticated authorization lands on. */
export function signInPage(input: {
  oauthQuery: string;
  clientName?: string | null;
  error?: string;
  email?: string;
}): string {
  const who = input.clientName
    ? `<span class="agent-name">${escapeHtml(input.clientName)}</span> is asking to connect to your workspace. Sign in to continue.`
    : "An agent is asking to connect to your workspace. Sign in to continue.";

  return page(
    "Sign in to Fresh",
    `<h1>Sign in to Fresh</h1>
<p class="lede">${who}</p>
${input.error ? `<p class="error">${escapeHtml(input.error)}</p>` : ""}
<form method="post" action="/agent/sign-in">
  ${queryField(input.oauthQuery)}
  <label>Email
    <input type="email" name="email" autocomplete="username" required
           value="${escapeHtml(input.email ?? "")}">
  </label>
  <label>Password
    <input type="password" name="password" autocomplete="current-password" required>
  </label>
  <div class="actions">
    <button class="primary" type="submit">Sign in</button>
  </div>
</form>
<p class="footnote">You are signing in to Fresh, not to the agent. It never sees
your password.</p>`,
  );
}

/**
 * The page shown when the flow cannot continue.
 *
 * A dead end states what happened and stops. It deliberately offers no link
 * onward: every route out of here would need the signed query that is missing
 * or expired, so a button would only fail again one click later.
 */
export function problemPage(summary: string, detail: string): string {
  return page(
    summary,
    `<h1>${escapeHtml(summary)}</h1>
<p>${escapeHtml(detail)}</p>
<p class="footnote">Ask the agent to start the connection again.</p>`,
  );
}
