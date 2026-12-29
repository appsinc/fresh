/**
 * Inviting, and the four ways it should refuse.
 *
 * Against real Postgres, like every other suite here. The email sender is a
 * stub that records what it was asked to send — not because sending is
 * uninteresting, but because the thing worth asserting is that an invitation
 * row and an invitation email are produced *together*. A row with no email is
 * a person who is never told, and that failure is silent.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { freshDb, seedWorkspace, type TestDb } from "./support/db";
import type { Email, SendResult, Sender } from "../src/email/send";
import {
  cancelInvitation,
  invite,
  listInvitations,
  permissionFor,
  removeMember,
  setMemberRole,
} from "../src/team";

let db: TestDb;
beforeAll(async () => (db = await freshDb("team")));
afterAll(async () => db.drop());

/** A sender that keeps what it was given. */
function recorder(): { send: Sender; sent: Email[] } {
  const sent: Email[] = [];
  const send: Sender = async (email: Email): Promise<SendResult> => {
    sent.push(email);
    return { ok: true, id: `test-${sent.length}` };
  };
  return { send, sent };
}

async function member(orgId: string, email: string, role: string): Promise<string> {
  const userId = crypto.randomUUID();
  await db.pool.query(
    `INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
     VALUES ($1, $2, $3, true, now(), now())`,
    [userId, "Colleague", email],
  );
  await db.pool.query(
    `INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
     VALUES ($1, $2, $3, $4, now())`,
    [crypto.randomUUID(), orgId, userId, role],
  );
  return userId;
}

function args(orgId: string, inviterId: string, over: Record<string, unknown> = {}) {
  return {
    organizationId: orgId,
    workspaceName: "Test workspace",
    inviterId,
    inviterName: "Test Person",
    callerRole: "owner",
    email: "new@example.test",
    role: "member",
    expiresInSeconds: 60 * 60 * 24 * 7,
    ...over,
  } as Parameters<typeof invite>[3];
}

describe("permission", () => {
  /** **Owners and admins manage; nobody else does, and nobody grants owner.** */
  it("never lets anybody hand out ownership", () => {
    for (const role of ["owner", "admin", "member", "viewer", null]) {
      expect(permissionFor(role).grantable.map((r) => r.id)).not.toContain("owner");
    }
    expect(permissionFor("owner").manage).toBe(true);
    expect(permissionFor("admin").manage).toBe(true);
    expect(permissionFor("member").manage).toBe(false);
    expect(permissionFor("viewer").manage).toBe(false);
    expect(permissionFor(null).manage).toBe(false);
  });

  /// **The words travel with the ids.** The desktop offered "Can edit" for
  /// `member` while this app calls that "Can comment", so picking it granted
  /// a role other than the one on screen. The client no longer maps roles at
  /// all; this is where the mapping lives.
  it("sends the product's word for every role it offers", () => {
    expect(permissionFor("owner").grantable).toEqual([
      { id: "admin", label: "Can edit" },
      { id: "member", label: "Can comment" },
      { id: "viewer", label: "Can view" },
    ]);
  });
});

describe("invite", () => {
  it("writes a row and sends the email together", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const { send, sent } = recorder();

    const outcome = await invite(db.pool, send, "https://app.test", args(orgId, userId));
    expect(outcome.ok).toBe(true);

    const pending = await listInvitations(db.pool, orgId);
    expect(pending).toHaveLength(1);
    expect(pending[0]!.email).toBe("new@example.test");
    expect(pending[0]!.invitedBy).toBe("Test Person");

    // The email exists, is addressed to them, and carries the link that
    // accepts *this* invitation — a mail with the wrong id is worse than none.
    expect(sent).toHaveLength(1);
    expect(sent[0]!.to).toBe("new@example.test");
    expect(sent[0]!.html).toContain(`https://app.test/invite/${pending[0]!.id}`);
    expect(outcome).toMatchObject({ ok: true, emailed: true });
  });

  /** An `@` is not an address. `puru+test@dahal` has one and bounces. */
  it("needs a domain with a dot in it", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const { send, sent } = recorder();
    for (const bad of ["nope", "a@b", "a@b.", "two words@example.test", "@example.test"]) {
      const outcome = await invite(db.pool, send, "https://app.test", args(orgId, userId, { email: bad }));
      expect(outcome, bad).toMatchObject({ ok: false, status: 400 });
    }
    expect(sent).toHaveLength(0);
  });

  /** **A broken mailer must not break the invitation.** The row is committed
   * before the email is built, so a throw anywhere in rendering or sending
   * used to answer 500 while leaving the invitation in place — and the
   * retry then reported "they already have an invitation waiting". */
  it("still succeeds when the email cannot be sent", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const exploding: Sender = async () => {
      throw new Error("the mailer is down");
    };

    const outcome = await invite(db.pool, exploding, "https://app.test", args(orgId, userId));
    expect(outcome.ok).toBe(true);
    // And it says so, rather than implying the person was told.
    expect(outcome).toMatchObject({ ok: true, emailed: false });
    expect(await listInvitations(db.pool, orgId)).toHaveLength(1);
  });

  /** A send that is merely refused is reported the same way. */
  it("reports a refused send without failing", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const refusing: Sender = async () => ({ ok: false, error: "no such domain" });

    const outcome = await invite(db.pool, refusing, "https://app.test", args(orgId, userId));
    expect(outcome).toMatchObject({ ok: true, emailed: false });
  });

  it("lower-cases the address, so one person cannot be invited twice", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const { send } = recorder();
    await invite(db.pool, send, "https://app.test", args(orgId, userId, { email: "Mixed@Example.test" }));
    const second = await invite(
      db.pool,
      send,
      "https://app.test",
      args(orgId, userId, { email: "mixed@example.test" }),
    );
    expect(second).toMatchObject({ ok: false, status: 409 });
  });

  /** **Each refusal is its own sentence.** "Could not invite" sends a person
   * to support; "they are already in this workspace" does not. */
  it("says which of the four things went wrong", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const { send, sent } = recorder();
    await member(orgId, "already@example.test", "member");

    const bad = await invite(db.pool, send, "https://app.test", args(orgId, userId, { email: "nope" }));
    expect(bad).toMatchObject({ ok: false, status: 400 });
    expect((bad as { error: string }).error).toContain("email address");

    const notAllowed = await invite(
      db.pool,
      send,
      "https://app.test",
      args(orgId, userId, { callerRole: "member" }),
    );
    expect(notAllowed).toMatchObject({ ok: false, status: 403 });

    const noOwner = await invite(
      db.pool,
      send,
      "https://app.test",
      args(orgId, userId, { role: "owner" }),
    );
    expect(noOwner).toMatchObject({ ok: false, status: 400 });

    const existing = await invite(
      db.pool,
      send,
      "https://app.test",
      args(orgId, userId, { email: "already@example.test" }),
    );
    expect(existing).toMatchObject({ ok: false, status: 409 });
    expect((existing as { error: string }).error).toContain("already in this workspace");

    // **Nothing was sent for any of them.** A refusal that still emails is
    // how somebody gets an invitation to a workspace they were not invited to.
    expect(sent).toHaveLength(0);
  });

  it("withdraws an invitation, and only from its own workspace", async () => {
    const a = await seedWorkspace(db.pool);
    const b = await seedWorkspace(db.pool);
    const { send } = recorder();
    await invite(db.pool, send, "https://app.test", args(a.orgId, a.userId));
    const [pending] = await listInvitations(db.pool, a.orgId);

    // Naming it from the wrong workspace cancels nothing.
    expect(await cancelInvitation(db.pool, b.orgId, pending!.id)).toBe(false);
    expect(await listInvitations(db.pool, a.orgId)).toHaveLength(1);

    expect(await cancelInvitation(db.pool, a.orgId, pending!.id)).toBe(true);
    expect(await listInvitations(db.pool, a.orgId)).toHaveLength(0);
  });

  /** An expired invitation is not pending, so it never shows as waiting. */
  it("stops listing an invitation once it expires", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const { send } = recorder();
    await invite(db.pool, send, "https://app.test", args(orgId, userId, { expiresInSeconds: -1 }));
    expect(await listInvitations(db.pool, orgId)).toHaveLength(0);
  });
});

describe("members", () => {
  it("changes a role, and refuses to touch the owner", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const colleague = await member(orgId, "them@example.test", "member");

    expect(
      await setMemberRole(db.pool, { organizationId: orgId, userId: colleague, role: "admin", callerRole: "owner" }),
    ).toEqual({ ok: true });

    // The owner is untouchable here in both directions — demoting the last
    // one strands the workspace, and promoting is a transfer.
    const theOwner = await setMemberRole(db.pool, {
      organizationId: orgId,
      userId,
      role: "viewer",
      callerRole: "owner",
    });
    expect(theOwner).toMatchObject({ ok: false, status: 404 });

    const byMember = await setMemberRole(db.pool, {
      organizationId: orgId,
      userId: colleague,
      role: "viewer",
      callerRole: "member",
    });
    expect(byMember).toMatchObject({ ok: false, status: 403 });
  });

  it("removes somebody, but never the owner and never yourself", async () => {
    const { userId, orgId } = await seedWorkspace(db.pool);
    const colleague = await member(orgId, "bye@example.test", "member");

    expect(
      await removeMember(db.pool, {
        organizationId: orgId,
        userId,
        callerRole: "owner",
        callerUserId: userId,
      }),
    ).toMatchObject({ ok: false, status: 403 });

    const admin = await member(orgId, "admin@example.test", "admin");
    expect(
      await removeMember(db.pool, {
        organizationId: orgId,
        userId: admin,
        callerRole: "admin",
        callerUserId: admin,
      }),
    ).toMatchObject({ ok: false, status: 400 });

    expect(
      await removeMember(db.pool, {
        organizationId: orgId,
        userId: colleague,
        callerRole: "owner",
        callerUserId: userId,
      }),
    ).toEqual({ ok: true });

    const { rowCount } = await db.pool.query(
      `SELECT 1 FROM member WHERE "organizationId" = $1 AND "userId" = $2`,
      [orgId, colleague],
    );
    expect(rowCount).toBe(0);
  });
});
