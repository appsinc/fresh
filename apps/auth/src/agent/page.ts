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
form.social { margin: 0 0 .5rem; }
button.wide { width: 100%; display: flex; align-items: center; justify-content: center; gap: .5rem; }
button.wide svg { flex: none; }
.or { display: flex; align-items: center; gap: .75rem; margin: 1.25rem 0; color: var(--text-faint); font-size: .8125rem; }
.or::before, .or::after { content: ""; flex: 1; height: 1px; background: var(--line); }
.switch { font-size: .875rem; margin: 1rem 0 0; }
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

/**
 * The sign-in screen an unauthenticated authorization lands on.
 *
 * **Three ways in, because the account may not exist yet.** GitHub and Google
 * create an account on first use, so a new person is one click from a
 * workspace; email and password is the path for somebody who wants neither
 * (D-041). All three carry the same hidden `oauth_query`, which is what makes
 * them resume the authorization request instead of ending at a dashboard.
 */
export function signInPage(input: {
  oauthQuery: string;
  clientName?: string | null;
  error?: string;
  email?: string;
  /** `sign-up` renders the same screen with the create-account form instead. */
  mode?: "sign-in" | "sign-up";
}): string {
  const signUp = input.mode === "sign-up";

  // **"Continue to X", not "X is asking to connect to your workspace".** The
  // desktop app arrives here through the same flow a third-party agent does —
  // one flow, two kinds of client — and telling somebody signing in to Fresh
  // that Fresh is asking for permission reads as a product assembled out of
  // parts. "Continue to" is true of both and claims nothing about either: the
  // trust decision belongs on the consent screen, where it has a button.
  const who = input.clientName
    ? `Continue to <span class="agent-name">${escapeHtml(input.clientName)}</span>.`
    : "Continue to the application that sent you here.";

  const social = (provider: string, label: string, mark: string) => `
<form method="post" action="/agent/social" class="social">
  ${queryField(input.oauthQuery)}
  <input type="hidden" name="provider" value="${escapeHtml(provider)}">
  <button class="secondary wide" type="submit">${mark}<span>${escapeHtml(label)}</span></button>
</form>`;

  return page(
    signUp ? "Create your Fresh account" : "Sign in to Fresh",
    `<h1>${signUp ? "Create your Fresh account" : "Sign in to Fresh"}</h1>
<p class="lede">${who}</p>
${input.error ? `<p class="error">${escapeHtml(input.error)}</p>` : ""}
${social("github", "Continue with GitHub", GITHUB_MARK)}
${social("google", "Continue with Google", GOOGLE_MARK)}
<div class="or"><span>or</span></div>
<form method="post" action="${signUp ? "/agent/sign-up" : "/agent/sign-in"}">
  ${queryField(input.oauthQuery)}
  ${signUp
      ? `<label>Name
    <input type="text" name="name" autocomplete="name" required maxlength="80">
  </label>`
      : ""}
  <label>Email
    <input type="email" name="email" autocomplete="username" required
           value="${escapeHtml(input.email ?? "")}">
  </label>
  <label>Password
    <input type="password" name="password" required
           autocomplete="${signUp ? "new-password" : "current-password"}"
           ${signUp ? 'minlength="8"' : ""}>
  </label>
  <div class="actions">
    <button class="primary" type="submit">${signUp ? "Create account" : "Sign in"}</button>
  </div>
</form>
<p class="switch">${
      signUp
        ? `Already have an account? <a href="/agent/sign-in?${escapeHtml(input.oauthQuery)}">Sign in</a>.`
        : `No account? <a href="/agent/sign-up?${escapeHtml(input.oauthQuery)}">Create one</a>.`
    }</p>
<p class="footnote">You are signing in to Fresh. Your password is never shared
with the application you are continuing to, and a password you type into GitHub
or Google is never seen by Fresh.</p>`,
  );
}

// Each provider's own mark, inline because the page loads no third-party
// assets. GitHub's is monochrome and takes `currentColor`; Google's brand
// guidelines require its four colours, so it carries them.
const GITHUB_MARK =
  '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" fill="currentColor">' +
  '<path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8Z"/></svg>';

const GOOGLE_MARK =
  '<svg viewBox="0 0 18 18" width="16" height="16" aria-hidden="true">' +
  '<path fill="#4285F4" d="M17.64 9.2c0-.64-.06-1.25-.16-1.84H9v3.48h4.84a4.14 4.14 0 0 1-1.8 2.72v2.26h2.91c1.7-1.57 2.69-3.88 2.69-6.62Z"/>' +
  '<path fill="#34A853" d="M9 18c2.43 0 4.47-.8 5.96-2.18l-2.91-2.26c-.81.54-1.84.86-3.05.86-2.34 0-4.33-1.58-5.04-3.71H.96v2.33A9 9 0 0 0 9 18Z"/>' +
  '<path fill="#FBBC05" d="M3.96 10.71A5.41 5.41 0 0 1 3.68 9c0-.6.1-1.18.28-1.71V4.96H.96A9 9 0 0 0 0 9c0 1.45.35 2.82.96 4.04l3-2.33Z"/>' +
  '<path fill="#EA4335" d="M9 3.58c1.32 0 2.5.45 3.44 1.35l2.58-2.59C13.46.89 11.43 0 9 0A9 9 0 0 0 .96 4.96l3 2.33C4.67 5.16 6.66 3.58 9 3.58Z"/></svg>';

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
