/**
 * Naming a workspace, and the words the product uses for one.
 *
 * "Workspace" everywhere a person can read it (D-048). `organization` is the
 * schema's word and better-auth's word, and it must not reach a label, a route
 * or an error message.
 */

/**
 * What a brand-new personal workspace is called.
 *
 * Named after the person because that is what it is, and because the first
 * thing most people do on inviting somebody is rename it — a generic
 * "My workspace" gives them nothing to edit from.
 */
export function personalWorkspaceName(name: string | null | undefined, email: string): string {
  const trimmed = (name ?? "").trim();
  if (trimmed) return `${possessive(firstWord(trimmed))} workspace`;
  const local = email.split("@")[0] ?? "my";
  return `${possessive(capitalise(local.replace(/[._-]+/g, " ").trim() || "My"))} workspace`;
}

function firstWord(s: string): string {
  return s.split(/\s+/)[0] ?? s;
}

function capitalise(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** "Puru" → "Puru's", "Chris" → "Chris'". Wrong for a few names; right for most. */
function possessive(name: string): string {
  return name.endsWith("s") ? `${name}'` : `${name}'s`;
}

/** URL-safe, collision-prone by design — the caller disambiguates. */
export function slugFor(name: string): string {
  const slug = name
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 48);
  return slug || "workspace";
}
