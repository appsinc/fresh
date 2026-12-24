/**
 * Every template renders, in both HTML and text, and the sender is a boundary.
 *
 * Templates get representative data rather than placeholders, because the
 * failure these catch is a missing interpolation that reads fine in isolation
 * and ships an email saying "invited you to undefined".
 */

import { describe, expect, it, vi } from "vitest";
import {
  paymentFailedEmail,
  resetPasswordEmail,
  verifyAddressEmail,
  workspaceInvitationEmail,
} from "../src/email/mail";
import { redact, sendQuietly, type Email, type SendResult } from "../src/email/send";

const URL_ = "https://app.canvas.design/x/abc123";

/**
 * React separates adjacent text nodes with an empty comment, so an
 * interpolated value renders as `30<!-- --> minutes`. That is invisible in a
 * mail client and meaningless to a reader, but it breaks a naive substring
 * assertion — strip it rather than weakening what the test checks.
 */
const readable = (html: string) => html.replace(/<!--.*?-->/g, "");

describe("templates", () => {
  it("verify address renders both parts and carries the link", async () => {
    const email = await verifyAddressEmail("mira@example.test", { url: URL_, name: "Mira" });
    expect(email.subject).toBe("Confirm your email address");
    expect(email.html).toContain(URL_);
    expect(email.text).toContain(URL_);
    expect(email.html).toContain("Mira");
    // A button is the first thing a strict client strips, so the bare link
    // has to be in the HTML too, not only in the text part.
    expect(email.html.match(new RegExp(URL_, "g"))!.length).toBeGreaterThanOrEqual(2);
  });

  it("reset password says how long the link lives", async () => {
    const email = await resetPasswordEmail("p@example.test", { url: URL_, expiresInMinutes: 30 });
    expect(readable(email.html)).toContain("30 minutes");
    expect(email.text).toContain("30 minutes");
  });

  it("workspace invitation says who, which workspace, and which role", async () => {
    const email = await workspaceInvitationEmail("new@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      inviterName: "Puru",
      roleLabel: "Can edit",
    });
    expect(email.subject).toBe("Puru invited you to Northbound");
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("Northbound");
      expect(part).toContain("Puru");
      expect(part).toContain("Can edit");
    }
    // The product's vocabulary, never the schema's (D-048).
    expect(email.html).not.toMatch(/organi[sz]ation/i);
    expect(email.text).not.toMatch(/organi[sz]ation/i);
    // It has to work for somebody with no account yet (D-046).
    expect(email.text).toMatch(/do not have a CANVAS account/i);
  });

  it("payment failed promises nothing is deleted, and says export still works", async () => {
    const email = await paymentFailedEmail("owner@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$10",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("$10");
      expect(part).toMatch(/never deleted or locked/i);
      expect(part).toMatch(/export always works/i);
    }
  });

  it("payment failed changes its wording once the workspace is read-only", async () => {
    const warning = await paymentFailedEmail("o@example.test", {
      url: URL_,
      workspaceName: "N",
      amount: "$5",
    });
    const lapsed = await paymentFailedEmail("o@example.test", {
      url: URL_,
      workspaceName: "N",
      amount: "$5",
      readOnly: true,
    });
    expect(warning.text).toMatch(/Nothing changes yet/i);
    expect(lapsed.text).toMatch(/read-only for now/i);
    expect(lapsed.text).not.toMatch(/Nothing changes yet/i);
  });

  it("every template has a non-empty text alternative", async () => {
    const all: Email[] = [
      await verifyAddressEmail("a@example.test", { url: URL_ }),
      await resetPasswordEmail("a@example.test", { url: URL_ }),
      await workspaceInvitationEmail("a@example.test", {
        url: URL_,
        workspaceName: "W",
        inviterName: "I",
        roleLabel: "Can view",
      }),
      await paymentFailedEmail("a@example.test", { url: URL_, workspaceName: "W", amount: "$5" }),
    ];
    for (const email of all) {
      // HTML-only transactional mail lands in spam and is unreadable in a
      // terminal client.
      expect(email.text.trim().length).toBeGreaterThan(40);
      expect(email.html).toContain("<html");
      expect(email.subject.trim()).not.toBe("");
    }
  });
});

describe("the sender boundary", () => {
  const email: Email = { to: "a@example.test", subject: "s", html: "<p>h</p>", text: "t" };

  it("passes the message through and reports the id", async () => {
    const send = vi.fn(async (): Promise<SendResult> => ({ ok: true, id: "re_1" }));
    const result = await sendQuietly(send, email, "test");
    expect(send).toHaveBeenCalledWith(email);
    expect(result).toEqual({ ok: true, id: "re_1" });
  });

  it("swallows a provider failure rather than failing the request", async () => {
    const send = vi.fn(async (): Promise<SendResult> => ({ ok: false, error: "resend is down" }));
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});

    // A sign-up must not fail because the mail provider is having an
    // afternoon — the user cannot act on that (D-051).
    await expect(sendQuietly(send, email, "verify-address")).resolves.toEqual({
      ok: false,
      error: "resend is down",
    });
    expect(spy).toHaveBeenCalled();
    spy.mockRestore();
  });

  it("keeps the address out of the log", async () => {
    const send = vi.fn(async (): Promise<SendResult> => ({ ok: false, error: "nope" }));
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    await sendQuietly(send, { ...email, to: "mira.patel@example.test" }, "ctx");
    const logged = String(spy.mock.calls[0]?.[0] ?? "");
    expect(logged).not.toContain("mira.patel@example.test");
    expect(logged).toContain("@example.test");
    spy.mockRestore();
  });

  it("redacts the local part but keeps the domain", () => {
    expect(redact("mira@example.test")).toBe("m***@example.test");
    expect(redact("not-an-address")).toBe("***");
  });
});
