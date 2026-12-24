/**
 * Every template renders, in both HTML and text, and the sender is a boundary.
 *
 * Templates get representative data rather than placeholders, because the
 * failure these catch is a missing interpolation that reads fine in isolation
 * and ships an email saying "invited you to undefined".
 *
 * Several assertions here are decisions rather than style. They are marked.
 * If one starts failing, the question is whether the decision changed — not
 * whether the assertion is too strict.
 */

import { describe, expect, it, vi } from "vitest";
import {
  agentAuthorizedEmail,
  finalNoticeEmail,
  invitationAcceptedEmail,
  newSignInEmail,
  passwordChangedEmail,
  paymentFailedEmail,
  paymentRecoveredEmail,
  readOnlyEmail,
  removedFromWorkspaceEmail,
  resetPasswordEmail,
  roleChangedEmail,
  seatsChangedEmail,
  subscriptionCancelledEmail,
  verifyAddressEmail,
  verifyNewAddressEmail,
  welcomeEmail,
  workspaceInvitationEmail,
} from "../src/email/mail";
import { redact, sendQuietly, type Email, type SendResult } from "../src/email/send";

const URL_ = "https://app.canvas.design/x/abc123";

/**
 * What a reader actually sees, out of what React actually emits.
 *
 * Two things get in the way of asserting on rendered copy, and neither is
 * visible in a mail client:
 *
 * 1. React separates adjacent text nodes with an empty comment, so an
 *    interpolated value renders as `30<!-- --> minutes`.
 * 2. It escapes apostrophes and quotes, so "Wasn't you?" renders as
 *    `Wasn&#x27;t you?` — and typographic quotes written as `&rsquo;` arrive
 *    as `’` rather than `'`.
 *
 * Normalising both is what keeps these assertions about the copy rather than
 * about the encoder. Weakening the assertion instead would be the wrong fix:
 * the point is that the reader sees these words.
 */
const readable = (html: string) =>
  html
    .replace(/<!--.*?-->/g, "")
    .replace(/&#x27;|&#39;|&apos;|&rsquo;|&lsquo;|[‘’]/g, "'")
    .replace(/&quot;|&ldquo;|&rdquo;|[“”]/g, '"')
    .replace(/&amp;/g, "&")
    .replace(/&nbsp;/g, " ");

/**
 * Every email the product can send, with representative data.
 *
 * The suite loops this rather than listing eighteen near-identical cases, so
 * adding a nineteenth template means adding one row — and forgetting to add
 * the row is the only way to escape the whole-set guarantees below.
 */
const everyEmail = async (): Promise<Email[]> =>
  Promise.all([
    welcomeEmail("a@example.test", { url: URL_, name: "Mira" }),
    verifyAddressEmail("a@example.test", { url: URL_, name: "Mira" }),
    resetPasswordEmail("a@example.test", { url: URL_, expiresInMinutes: 30 }),
    passwordChangedEmail("a@example.test", { url: URL_, when: "24 Dec 2026, 14:08 GMT" }),
    newSignInEmail("a@example.test", { url: URL_, when: "24 Dec 2026", device: "Chrome" }),
    verifyNewAddressEmail("a@example.test", {
      url: URL_,
      currentAddress: "old@example.test",
      newAddress: "new@example.test",
    }),
    workspaceInvitationEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      inviterName: "Puru",
      roleLabel: "Can edit",
    }),
    workspaceInvitationEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      inviterName: "Puru",
      roleLabel: "Can edit",
      hasAccount: false,
    }),
    invitationAcceptedEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      memberName: "Dan",
      memberAddress: "dan@example.test",
      roleLabel: "Can edit",
      seats: { now: 3, was: 2, monthly: "$15.00 / month" },
    }),
    roleChangedEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      wasLabel: "Can comment",
      nowLabel: "Can edit",
      changedBy: "Mira",
      meaning: "You can now create, edit and delete files.",
    }),
    removedFromWorkspaceEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      removedBy: "Mira",
    }),
    agentAuthorizedEmail("a@example.test", {
      url: URL_,
      agentName: "Claude Code",
      authorizedAt: "24 Dec 2026",
      reaches: "Personal",
      scopes: "files:read files:write",
    }),
    paymentFailedEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$15.00",
    }),
    finalNoticeEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$15.00",
      daysLeft: 3,
      readOnlyFrom: "27 January 2027",
    }),
    readOnlyEmail("a@example.test", { url: URL_, workspaceName: "Northbound" }),
    paymentRecoveredEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$15.00",
    }),
    seatsChangedEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      change: "Dan · now Can edit",
      seatsNow: 3,
      seatsWas: 2,
      wasMonthly: "$10.00 / month",
      nowMonthly: "$15.00 / month",
    }),
    subscriptionCancelledEmail("a@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      editableUntil: "24 January 2027",
    }),
  ]);

/** The inventory in `0032-billing.md` is eighteen. */
const EXPECTED_TEMPLATE_COUNT = 18;

describe("the whole set", () => {
  it("is all eighteen templates", async () => {
    expect((await everyEmail()).length).toBe(EXPECTED_TEMPLATE_COUNT);
  });

  it("every template ships both parts and a subject", async () => {
    for (const email of await everyEmail()) {
      // HTML-only transactional mail lands in spam and is unreadable in a
      // terminal client (D-051).
      expect(email.text.trim().length).toBeGreaterThan(40);
      expect(email.html).toContain("<html");
      expect(email.subject.trim()).not.toBe("");
      // An interpolation that went missing reads as "undefined" in an inbox.
      expect(email.subject).not.toMatch(/undefined|NaN|\[object/i);
      expect(readable(email.html)).not.toMatch(/undefined|NaN|\[object/i);
      expect(email.text).not.toMatch(/undefined|NaN|\[object/i);
    }
  });

  it("says workspace, never organization", async () => {
    // D-048: the product's vocabulary, never the schema's.
    for (const email of await everyEmail()) {
      expect(readable(email.html)).not.toMatch(/organi[sz]ation/i);
      expect(email.text).not.toMatch(/organi[sz]ation/i);
      expect(email.subject).not.toMatch(/organi[sz]ation/i);
    }
  });
});

/**
 * Tailwind is compiled and inlined by `<Tailwind>` rather than shipped as a
 * stylesheet. These assert that the pipeline is actually doing that — a
 * misconfiguration here produces an email that looks right in the preview
 * server and arrives unstyled.
 */
describe("the tailwind pipeline", () => {
  it("inlines every class rather than shipping a stylesheet", async () => {
    const { html } = await welcomeEmail("a@example.test", { url: URL_ });
    expect(html).toContain("style=");
    // A <style> block is stripped or ignored by a meaningful share of clients,
    // and a surviving class attribute means a rule did not get inlined.
    expect(html).not.toMatch(/<style[\s>]/i);
    expect(html).not.toMatch(/\sclass="/);
  });

  it("emits pixels, never rem", async () => {
    // Without pixelBasedPreset, Tailwind emits rem and a client with no root
    // font size renders the whole email at a size nobody chose.
    for (const email of await everyEmail()) {
      expect(email.html).not.toMatch(/:\s*-?[\d.]+rem/);
    }
  });

  it("uses no SVG, which Gmail and Outlook strip", async () => {
    for (const email of await everyEmail()) {
      expect(email.html).not.toMatch(/<svg[\s>]/i);
    }
  });

  it("points the logo at an absolute https URL", async () => {
    // A mail client fetches it from wherever the reader is; a relative path
    // resolves against the client, not against us.
    const { html } = await welcomeEmail("a@example.test", { url: URL_ });
    const src = html.match(/<img[^>]+src="([^"]+)"/i)?.[1];
    expect(src).toMatch(/^https:\/\//);
  });
});

describe("account templates", () => {
  it("verify address carries the link twice", async () => {
    const email = await verifyAddressEmail("mira@example.test", { url: URL_, name: "Mira" });
    expect(email.subject).toBe("Confirm your email address");
    expect(email.html).toContain(URL_);
    expect(email.text).toContain(URL_);
    expect(readable(email.html)).toContain("Mira");
    // A button is the first thing a strict client strips, so the bare link
    // has to be in the HTML too, not only in the text part.
    expect(email.html.match(new RegExp(URL_, "g"))!.length).toBeGreaterThanOrEqual(2);
  });

  it("reset password says how long the link lives", async () => {
    const email = await resetPasswordEmail("p@example.test", { url: URL_, expiresInMinutes: 30 });
    expect(readable(email.html)).toContain("30 minutes");
    expect(email.text).toContain("30 minutes");
  });

  it("password changed and new sign-in both offer a way to act", async () => {
    const changed = await passwordChangedEmail("p@example.test", { url: URL_, when: "today" });
    const signIn = await newSignInEmail("p@example.test", { url: URL_, when: "today" });
    expect(readable(changed.html)).toMatch(/wasn't you/i);
    expect(changed.text).toMatch(/was not you/i);
    expect(readable(signIn.html)).toMatch(/don't recognise this/i);
    expect(signIn.text).toContain(URL_);
  });

  it("the address change tells the reader the old address was told too", async () => {
    // An address change that only notifies the new address is an account
    // takeover with a confirmation step.
    const email = await verifyNewAddressEmail("new@example.test", {
      url: URL_,
      currentAddress: "old@example.test",
      newAddress: "new@example.test",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("old@example.test");
      expect(part).toMatch(/old address/i);
    }
  });
});

describe("workspace templates", () => {
  it("the invitation says who, which workspace, and which role", async () => {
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
  });

  it("the invitation works for an address with no account", async () => {
    // D-046: an invitation to an address with no account has to survive
    // sign-up, and the email has to say so or the reader assumes it cannot.
    const email = await workspaceInvitationEmail("new@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      inviterName: "Puru",
      roleLabel: "Can edit",
      hasAccount: false,
    });
    expect(email.text).toMatch(/do not have a CANVAS account/i);
    expect(readable(email.html)).toMatch(/do not have a CANVAS account/i);
    expect(readable(email.html)).toMatch(/create an account and join/i);
  });

  it("removal answers the only question that matters", async () => {
    const email = await removedFromWorkspaceEmail("x@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      removedBy: "Mira",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toMatch(/your own files are untouched/i);
      expect(part).toMatch(/account is unaffected/i);
    }
  });

  it("agent authorization names the scopes and offers a revoke", async () => {
    const email = await agentAuthorizedEmail("x@example.test", {
      url: URL_,
      agentName: "Claude Code",
      authorizedAt: "24 Dec 2026",
      reaches: "Personal · Northbound",
      scopes: "files:read files:write",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("files:write");
      expect(part).toMatch(/didn't authorize this/i);
    }
  });
});

describe("billing templates", () => {
  it("payment failed promises nothing is deleted, and says export still works", async () => {
    // D-050. If this copy goes, the promise goes with it.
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

  it("the dunning sequence never threatens deletion", async () => {
    // Read-only is not locked, and nothing is ever deleted for non-payment.
    // A billing email that implies otherwise costs more than the invoice.
    const sequence = [
      await paymentFailedEmail("o@example.test", {
        url: URL_,
        workspaceName: "N",
        amount: "$5",
      }),
      await finalNoticeEmail("o@example.test", {
        url: URL_,
        workspaceName: "N",
        amount: "$5",
        daysLeft: 3,
        readOnlyFrom: "27 January",
      }),
      await readOnlyEmail("o@example.test", { url: URL_, workspaceName: "N" }),
    ];
    for (const email of sequence) {
      for (const part of [readable(email.html), email.text]) {
        expect(part).not.toMatch(/will be deleted|we will delete|permanently removed/i);
        expect(part).toMatch(/export|readable/i);
      }
    }
  });

  it("the final notice gives a date and a number of days", async () => {
    const email = await finalNoticeEmail("o@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$15.00",
      daysLeft: 3,
      readOnlyFrom: "27 January 2027",
    });
    expect(email.subject).toContain("3 days");
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("27 January 2027");
      expect(part).toMatch(/read-only is not locked/i);
    }
  });

  it("cancellation promises export permanently, not for a window", async () => {
    // `0002-business-model.md`: a promise that lapses with the subscription
    // was never a promise.
    const email = await subscriptionCancelledEmail("o@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      editableUntil: "24 January 2027",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toMatch(/export stays available/i);
      expect(part).toMatch(/not for 30 days/i);
    }
  });

  it("seats changed reports rather than asks", async () => {
    const email = await seatsChangedEmail("o@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      change: "Dan · now Can edit",
      seatsNow: 3,
      seatsWas: 2,
      wasMonthly: "$10.00 / month",
      nowMonthly: "$15.00 / month",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toContain("$15.00 / month");
      expect(part).toMatch(/not to ask for anything/i);
      // Viewers and commenters are free and unlimited (D-047).
      expect(part).toMatch(/free and unlimited/i);
    }
  });

  it("recovery says nothing was lost", async () => {
    const email = await paymentRecoveredEmail("o@example.test", {
      url: URL_,
      workspaceName: "Northbound",
      amount: "$15.00",
    });
    for (const part of [readable(email.html), email.text]) {
      expect(part).toMatch(/nothing was lost/i);
      expect(part).toMatch(/no restore step/i);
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
