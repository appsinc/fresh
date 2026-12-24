/**
 * Stripe's first failure. Nothing has changed yet, and the email says so.
 *
 * The tone matters: the person whose card expired is frequently not the person
 * who loses access, and nothing is deleted or locked (D-050). A billing email
 * that reads as a threat costs more trust than the invoice is worth — which is
 * why this one and its two successors use the quiet masthead rather than a
 * field of colour.
 */
import { Action, Facts, Layout, Note, Paragraph, Strong } from "./layout";
import { plain } from "./text";

export type PaymentFailedProps = {
  url: string;
  workspaceName: string;
  /** Already summed across seats. */
  amount: string;
  /** How long until the workspace becomes read-only. */
  graceDays?: number;
  cardLabel?: string;
  declineReason?: string;
  nextRetry?: string;
};

/** D-050, in the copy. If this sentence goes, the promise goes with it. */
const PROMISE = "Your work is never deleted or locked, and export always works.";

export function PaymentFailed({
  url,
  workspaceName,
  amount,
  graceDays = 21,
  cardLabel,
  declineReason,
  nextRetry,
}: PaymentFailedProps) {
  return (
    <Layout
      preview={`We couldn't charge your card for ${workspaceName}. Nothing has changed yet.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="We couldn't charge your card."
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        The payment for {workspaceName} was declined. <Strong>Nothing changes yet</Strong> —
        everyone can still edit, and we will keep retrying for about {graceDays} days.
      </Paragraph>
      <Facts
        rows={[
          { label: "Workspace", value: workspaceName },
          { label: "Amount", value: amount },
          ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
          ...(declineReason ? [{ label: "Reason given", value: declineReason }] : []),
          ...(nextRetry ? [{ label: "Next retry", value: nextRetry }] : []),
        ]}
      />
      <Action
        href={url}
        label="Update payment method"
        caption="Updating the card retries straight away."
      />
      <Note>
        If the retries all fail, the workspace becomes read-only — never locked, never deleted.
        We will warn you before that happens. {PROMISE}
      </Note>
    </Layout>
  );
}

export function paymentFailedText({
  url,
  workspaceName,
  amount,
  graceDays = 21,
  cardLabel,
  declineReason,
  nextRetry,
}: PaymentFailedProps): string {
  return plain({
    claim: "We couldn't charge your card.",
    body: [
      `The payment for "${workspaceName}" was declined. Nothing changes yet — everyone can still edit, and we will keep retrying for about ${graceDays} days.`,
    ],
    facts: [
      { label: "Workspace", value: workspaceName },
      { label: "Amount", value: amount },
      ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
      ...(declineReason ? [{ label: "Reason given", value: declineReason }] : []),
      ...(nextRetry ? [{ label: "Next retry", value: nextRetry }] : []),
    ],
    action: { label: "Update payment method", href: url },
    note: `If the retries all fail, the workspace becomes read-only — never locked, never deleted. ${PROMISE}`,
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return (
    <PaymentFailed
      url="https://app.canvas.design/billing"
      workspaceName="Northbound"
      amount="$15.00"
      cardLabel="Visa ending 4242"
      declineReason="Insufficient funds"
      nextRetry="27 December"
    />
  );
}
