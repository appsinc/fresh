/**
 * The plain-text half of every email.
 *
 * **Not a fallback.** An HTML-only transactional email lands in spam and is
 * unreadable in a terminal client, so every template ships both and this is
 * where the text one gets its shape — otherwise eighteen templates invent
 * eighteen slightly different layouts and the footer drifts.
 *
 * Text mail is read in a monospace column of unknown width, so there are no
 * tables here: a fact is `Label: value` on its own line, and the link is on
 * its own line so a client can detect it without a trailing comma.
 */

export type PlainParts = {
  claim: string;
  /** One string per paragraph. Blank entries are dropped. */
  body?: string[];
  facts?: { label: string; value: string }[];
  action?: { label: string; href: string };
  /** Numbered list, for the welcome email. */
  steps?: { title: string; body: string }[];
  /** The caveat under the rule — "wasn't you", "nothing is deleted". */
  note?: string;
  /** Why this reached them. Matches the HTML footer. */
  reason?: string;
};

export function plain({
  claim,
  body = [],
  facts = [],
  action,
  steps = [],
  note,
  reason = "because you have a CANVAS account",
}: PlainParts): string {
  const out: string[] = [claim, ""];

  for (const paragraph of body) {
    if (paragraph.trim()) out.push(paragraph, "");
  }

  if (steps.length) {
    steps.forEach((step, i) => {
      out.push(`${String(i + 1).padStart(2, "0")}. ${step.title}`, `    ${step.body}`, "");
    });
  }

  if (facts.length) {
    for (const fact of facts) out.push(`${fact.label}: ${fact.value}`);
    out.push("");
  }

  if (action) {
    out.push(`${action.label}:`, action.href, "");
  }

  if (note) out.push(note, "");

  out.push(
    "—",
    `Sent to you ${reason}. This is an account email, not marketing.`,
    "Apps Inc · 2261 Market St, San Francisco, CA 94114",
  );

  return out.join("\n");
}
