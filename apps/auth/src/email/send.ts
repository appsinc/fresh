/**
 * The one place email leaves the Worker.
 *
 * Resend behind a single module so the provider is replaceable and testable at
 * one boundary (D-051).
 *
 * **Email is never in a request's critical path.** A sign-up that fails
 * because the mail provider is having an afternoon is a lost sign-up for a
 * reason the user cannot act on, so `send` resolves either way and reports
 * what happened. Callers that genuinely need to know — the invitation flow —
 * read the result; callers that do not, ignore it.
 */

import { Resend } from "resend";

export type Email = {
  to: string;
  subject: string;
  html: string;
  /** Always present. An HTML-only transactional email lands in spam and is unreadable in a terminal client. */
  text: string;
};

export type SendResult = { ok: true; id: string } | { ok: false; error: string };

export type Sender = (email: Email) => Promise<SendResult>;

/**
 * The real sender. Tests substitute their own rather than mocking the module.
 *
 * `from` and `replyTo` are deliberately different addresses: mail is sent from
 * a no-mailbox sender, and a human replying reaches a mailbox somebody reads.
 * A `from` that nobody monitors trains users that our mail cannot be answered.
 */
export function resendSender(apiKey: string, from: string, replyTo: string): Sender {
  const resend = new Resend(apiKey);
  return async (email) => {
    try {
      const { data, error } = await resend.emails.send({
        from,
        replyTo,
        to: email.to,
        subject: email.subject,
        html: email.html,
        text: email.text,
      });
      if (error) return { ok: false, error: error.message };
      return { ok: true, id: data?.id ?? "" };
    } catch (err) {
      return { ok: false, error: (err as Error).message };
    }
  };
}

/**
 * Send without letting a failure reach the caller's request.
 *
 * The failure is logged and swallowed. This is the right default for
 * verification and password-reset mail, where the user can retry from the
 * interface, and the wrong default for nothing we currently send — the
 * invitation's *record* is already committed before this is called, so a
 * failed send is a resend rather than a lost invitation.
 */
export async function sendQuietly(send: Sender, email: Email, context: string): Promise<SendResult> {
  const result = await send(email);
  if (!result.ok) {
    console.error(`email failed [${context}] to=${redact(email.to)}: ${result.error}`);
  }
  return result;
}

/** Addresses are personal data and logs are not a safe place for them. */
export function redact(address: string): string {
  const at = address.indexOf("@");
  if (at <= 0) return "***";
  const name = address.slice(0, at);
  const head = name.slice(0, 1);
  return `${head}${"*".repeat(Math.max(name.length - 1, 1))}${address.slice(at)}`;
}
