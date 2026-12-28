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

// --- the rows behind the name ------------------------------------------------
//
// `organization` and `member` are this app's tables and nothing else writes
// them (D-027, D-028). Creating a workspace lives here rather than in `auth.ts`
// so that the slug-collision retry below has exactly one implementation — the
// race it survives was measured, not imagined (D-075), and a second copy of it
// is a second copy that drifts.

import type { Pool } from "pg";
import { roleLabel } from "./seats";

/** A workspace the caller belongs to, and what they are in it. */
export interface Membership {
  id: string;
  name: string;
  slug: string;
  /** The stored role: `owner`, `admin`, `member`, `viewer`. */
  role: string;
}

/** How many times a slug collision is worth retrying. */
const SLUG_ATTEMPTS = 3;

type Queryable = { query: Pool["query"] };

/** Postgres `unique_violation` on the slug index, rather than any failure. */
export function isSlugCollision(err: unknown): boolean {
  const e = err as { code?: string; constraint?: string } | null;
  return e?.code === "23505" && e?.constraint === "organization_slug_key";
}

/**
 * The slug to try on this attempt.
 *
 * First attempt: the readable one, if it is free. Afterwards: a random
 * suffix, because a second contested guess is just a slower collision.
 */
async function slugCandidate(client: Queryable, base: string, attempt: number): Promise<string> {
  if (attempt === 0) return uniqueSlug(client, base);
  return `${base}-${crypto.randomUUID().slice(0, 8)}`;
}

async function uniqueSlug(client: Queryable, base: string): Promise<string> {
  for (let i = 0; i < 50; i++) {
    const candidate = i === 0 ? base : `${base}-${i + 1}`;
    const { rows } = await client.query(`SELECT 1 FROM organization WHERE slug = $1`, [candidate]);
    if (rows.length === 0) return candidate;
  }
  return `${base}-${crypto.randomUUID().slice(0, 8)}`;
}

/**
 * Create a workspace with `userId` as its owner.
 *
 * **Retried, because picking a slug is a race.** `uniqueSlug` asks whether a
 * slug is taken and the insert then takes it, and between those two steps
 * another sign-up can take it first. Measured on 2026-12-26: ten concurrent
 * sign-ups produced one success and nine `duplicate key value violates unique
 * constraint "organization_slug_key"`. The unique index is right and the check
 * is advisory — so the insert is what has to cope, by trying again rather than
 * by checking harder (D-075).
 *
 * Both rows in one transaction. A workspace with no member is a workspace
 * nobody can reach, and it would be invisible to every query we have.
 */
export async function insertWorkspace(
  pool: Pool,
  userId: string,
  display: string,
): Promise<Membership> {
  const id = crypto.randomUUID();
  for (let attempt = 0; attempt < SLUG_ATTEMPTS; attempt++) {
    const client = await pool.connect();
    try {
      await client.query("BEGIN");
      // After the first collision, stop guessing a pretty name and take one
      // nothing can contend for. A workspace is addressed by id everywhere
      // that matters, and a 500 is worse than an ugly slug.
      const slug = await slugCandidate(client, slugFor(display), attempt);
      await client.query(
        `INSERT INTO organization (id, name, slug, "createdAt") VALUES ($1, $2, $3, now())`,
        [id, display, slug],
      );
      await client.query(
        `INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
         VALUES ($1, $2, $3, 'owner', now())`,
        [crypto.randomUUID(), id, userId],
      );
      await client.query("COMMIT");
      return { id, name: display, slug, role: "owner" };
    } catch (err) {
      await client.query("ROLLBACK");
      if (!isSlugCollision(err) || attempt === SLUG_ATTEMPTS - 1) throw err;
    } finally {
      client.release();
    }
  }
  // Unreachable: the loop either returns or throws.
  throw new Error("could not create a workspace");
}

/**
 * Every workspace the caller belongs to.
 *
 * Ordered oldest first, so the personal workspace created at sign-up is
 * always the first row and a switcher does not reshuffle itself as workspaces
 * are added. `id` breaks a tie, because two memberships created in the same
 * transaction share a timestamp.
 */
export async function membershipsFor(pool: Pool, userId: string): Promise<Membership[]> {
  const { rows } = await pool.query<Membership>(
    `SELECT o.id, o.name, o.slug, m.role
       FROM member m
       JOIN organization o ON o.id = m."organizationId"
      WHERE m."userId" = $1
      ORDER BY m."createdAt" ASC, o.id ASC`,
    [userId],
  );
  return rows;
}

/** The caller's membership of one workspace, or `null` if they have none. */
export async function membershipOf(
  pool: Pool,
  userId: string,
  workspaceId: string,
): Promise<Membership | null> {
  const { rows } = await pool.query<Membership>(
    `SELECT o.id, o.name, o.slug, m.role
       FROM member m
       JOIN organization o ON o.id = m."organizationId"
      WHERE m."userId" = $1 AND m."organizationId" = $2`,
    [userId, workspaceId],
  );
  return rows[0] ?? null;
}

/**
 * Make `workspaceId` the workspace this person's next token is minted for
 * (D-089).
 *
 * The switch is a write to `session."activeOrganizationId"`, which is what
 * `grant.ts` reads when the OAuth provider asks for the `org` claim — on the
 * refresh grant as much as on the first one. So a client switches by calling
 * this and then refreshing its token, and **nothing mints a JWT by hand**:
 * the claim still comes from the one function that resolves it, re-checked
 * against `member` there as well as here.
 *
 * **Every session of this user, not just the calling one.** A person has one
 * current workspace, not one per device — and the alternative needs the
 * access token to carry `sid`, which the provider only emits for clients with
 * back-channel logout configured. Switching in the app therefore also switches
 * the browser, which is the behaviour a person expects of "I work in this
 * workspace now" and is why it is not a bug.
 *
 * Returns `null` when the caller is not a member, which is the whole check:
 * a token can outlive a membership.
 */
export async function activateWorkspace(
  pool: Pool,
  userId: string,
  workspaceId: string,
): Promise<Membership | null> {
  const membership = await membershipOf(pool, userId, workspaceId);
  if (!membership) return null;
  await pool.query(`UPDATE session SET "activeOrganizationId" = $2 WHERE "userId" = $1`, [
    userId,
    workspaceId,
  ]);
  return membership;
}

/** Somebody in a workspace, as the Team section draws them. */
export interface Member {
  id: string;
  name: string;
  email: string;
  /** The stored role: `owner`, `admin`, `member`, `viewer`. */
  role: string;
  /** The product's word for it (D-048) — never mapped by a client. */
  roleLabel: string;
}

/**
 * Everyone in a workspace, oldest membership first.
 *
 * `apps/api` cannot answer this: `member` and `user` are this app's tables and
 * nothing else reads them directly (D-027, D-028). The caller's membership is
 * checked before any of it is returned — being able to name a workspace id is
 * not the same as being in it.
 */
export async function membersOf(pool: Pool, workspaceId: string): Promise<Member[]> {
  const { rows } = await pool.query<Omit<Member, "roleLabel">>(
    `SELECT u.id, u.name, u.email, m.role
       FROM member m
       JOIN "user" u ON u.id = m."userId"
      WHERE m."organizationId" = $1
      ORDER BY m."createdAt" ASC, u.id ASC`,
    [workspaceId],
  );
  // **The word travels with the role.** A client that mapped `member` to
  // words of its own got it wrong, and the person granted a role other than
  // the one they read (D-048).
  return rows.map((r) => ({ ...r, roleLabel: roleLabel(r.role) }));
}
