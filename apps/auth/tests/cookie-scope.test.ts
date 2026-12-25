/**
 * The session cookie must be host-only.
 *
 * `view.` renders attacker-controlled artwork. A `.fresh.new` domain
 * cookie would turn any renderer injection bug into session theft, so the
 * hostname split in 0014-system-design.md only buys anything if the cookie
 * stays host-only on the apex.
 *
 * This is asserted rather than reviewed because it is a one-line config
 * change — `crossSubDomainCookies: { enabled: true }` — that looks like a
 * convenience and silently removes the boundary.
 */

import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const authSource = readFileSync(join(here, "..", "src", "auth.ts"), "utf8");

describe("session cookie scope", () => {
  it("never enables cross-subdomain cookies", () => {
    // The whole point: `view.` must not be able to see the apex's session.
    expect(authSource).toMatch(/crossSubDomainCookies:\s*{\s*enabled:\s*false/);
    expect(authSource).not.toMatch(/crossSubDomainCookies:\s*{\s*enabled:\s*true/);
  });

  it("never sets a leading-dot cookie domain", () => {
    // A domain written as ".fresh.new" is the same bug by another route.
    expect(authSource).not.toMatch(/domain:\s*["'`]\./);
  });

  it("keeps cookies httpOnly and secure", () => {
    expect(authSource).toMatch(/httpOnly:\s*true/);
    expect(authSource).toMatch(/useSecureCookies:\s*true/);
  });
});
