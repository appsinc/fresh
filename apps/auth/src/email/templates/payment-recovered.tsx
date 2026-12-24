/** A payment succeeded after a failure. The all-clear, and it should feel like one. */
import { Action, Callout, Facts, Layout, Paragraph } from "./layout";
import { plain } from "./text";

export type PaymentRecoveredProps = {
  url: string;
  workspaceName: string;
  amount: string;
  cardLabel?: string;
  nextInvoice?: string;
  editorCount?: number;
};

export function PaymentRecovered({
  url,
  workspaceName,
  amount,
  cardLabel,
  nextInvoice,
  editorCount,
}: PaymentRecoveredProps) {
  return (
    <Layout
      preview={`${workspaceName} is a normal workspace again. Editing is back on.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="Editing is back on."
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        The payment went through and {workspaceName} is a normal workspace again.
        {editorCount ? ` Your ${editorCount} editors can` : " Your editors can"} edit, create and
        invite as before.
      </Paragraph>
      <Callout tone="accept" title="Nothing was lost while it was read-only.">
        Edits queued offline sync up on their own. There is no restore step and nothing to recover.
      </Callout>
      <div style={{ height: "28px" }} />
      <Facts
        rows={[
          { label: "Paid", value: amount },
          ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
          ...(nextInvoice ? [{ label: "Next invoice", value: nextInvoice }] : []),
        ]}
      />
      <Action href={url} label={`Open ${workspaceName}`} variant="secondary" />
    </Layout>
  );
}

export function paymentRecoveredText({
  url,
  workspaceName,
  amount,
  cardLabel,
  nextInvoice,
  editorCount,
}: PaymentRecoveredProps): string {
  return plain({
    claim: "Editing is back on.",
    body: [
      `The payment went through and "${workspaceName}" is a normal workspace again.${
        editorCount ? ` Your ${editorCount} editors can` : " Your editors can"
      } edit, create and invite as before.`,
      "Nothing was lost while it was read-only. Edits queued offline sync up on their own — there is no restore step and nothing to recover.",
    ],
    facts: [
      { label: "Paid", value: amount },
      ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
      ...(nextInvoice ? [{ label: "Next invoice", value: nextInvoice }] : []),
    ],
    action: { label: `Open ${workspaceName}`, href: url },
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return (
    <PaymentRecovered
      url="https://app.canvas.design/w/northbound"
      workspaceName="Northbound"
      amount="$15.00"
      cardLabel="Mastercard ending 8801"
      nextInvoice="24 January 2027"
      editorCount={3}
    />
  );
}
