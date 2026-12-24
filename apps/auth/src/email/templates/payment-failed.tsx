/**
 * Sent on Stripe's first failure, and again before read-only takes effect.
 *
 * The tone matters: the person whose card expired is frequently not the person
 * who loses access, and nothing is deleted or locked (D-050). Say that
 * plainly — a billing email that reads as a threat costs more trust than the
 * invoice is worth.
 */
import { Action, Heading, Layout, Muted, Paragraph } from "./layout";

export type PaymentFailedProps = {
  url: string;
  workspaceName: string;
  /** Whole dollars, already summed across seats. */
  amount: string;
  /** How long until the workspace becomes read-only. Omitted once it already is. */
  graceDays?: number;
  readOnly?: boolean;
};

export function PaymentFailed({
  url,
  workspaceName,
  amount,
  graceDays = 21,
  readOnly = false,
}: PaymentFailedProps) {
  return (
    <Layout preview={`Payment failed for ${workspaceName}`}>
      <Heading>Payment failed for {workspaceName}</Heading>
      <Paragraph>
        We could not charge {amount} for this workspace. Updating the card fixes it
        immediately.
      </Paragraph>
      <Action href={url} label="Update payment method" />
      <Paragraph>
        {readOnly
          ? "The workspace is read-only for now. Every file is still there, still readable, and still exportable — nothing has been deleted."
          : `Nothing changes yet. If payment has not gone through in ${graceDays} days the workspace becomes read-only: files stay readable and exportable, but editing and inviting pause until it is sorted.`}
      </Paragraph>
      <Muted>Your work is never deleted or locked, and export always works.</Muted>
    </Layout>
  );
}

export function paymentFailedText({
  url,
  workspaceName,
  amount,
  graceDays = 21,
  readOnly = false,
}: PaymentFailedProps): string {
  return [
    `We could not charge ${amount} for the workspace "${workspaceName}".`,
    "",
    "Update the payment method here:",
    url,
    "",
    readOnly
      ? "The workspace is read-only for now. Every file is still there, still readable and still exportable — nothing has been deleted."
      : `Nothing changes yet. If payment has not gone through in ${graceDays} days the workspace becomes read-only: files stay readable and exportable, but editing and inviting pause.`,
    "",
    "Your work is never deleted or locked, and export always works.",
  ].join("\n");
}

export default function Preview() {
  return (
    <PaymentFailed url="https://app.canvas.design/billing" workspaceName="Northbound" amount="$10" />
  );
}
