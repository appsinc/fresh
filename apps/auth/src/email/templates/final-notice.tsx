/**
 * The last email before editing stops.
 *
 * The urgency is real, so it is stated plainly — and it lives in a caution
 * callout and in the copy, never in the masthead. The thing most people get
 * wrong here is implying the work is at risk. It is not: read-only is not
 * locked, and nothing is ever deleted for non-payment (D-050).
 */
import { Action, Callout, Facts, Layout, Paragraph, Strong } from "./layout";
import { plain } from "./text";

export type FinalNoticeProps = {
  url: string;
  workspaceName: string;
  amount: string;
  /** Days until read-only takes effect. */
  daysLeft: number;
  /** Human date, e.g. "27 January 2027". */
  readOnlyFrom: string;
  cardLabel?: string;
  affects?: string;
};

const NOT_LOCKED =
  "Every file stays readable, syncable and exportable, indefinitely. What stops is editing and inviting. Nothing is ever deleted for non-payment.";

export function FinalNotice({
  url,
  workspaceName,
  amount,
  daysLeft,
  readOnlyFrom,
  cardLabel,
  affects,
}: FinalNoticeProps) {
  return (
    <Layout
      preview={`Editing in ${workspaceName} stops in ${daysLeft} days unless a payment succeeds.`}
      tone="quiet"
      eyebrow={`${workspaceName} · Final notice`}
      claim={`Editing stops in ${daysLeft} days.`}
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        We have tried your card for three weeks and every attempt was declined. On{" "}
        <Strong>{readOnlyFrom}</Strong>, {workspaceName} becomes read-only.
      </Paragraph>
      <Callout tone="caution" title="Read-only is not locked.">
        {NOT_LOCKED}
      </Callout>
      <div style={{ height: "28px" }} />
      <Facts
        rows={[
          { label: "Outstanding", value: amount },
          ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
          { label: "Read-only from", value: readOnlyFrom },
          ...(affects ? [{ label: "Affects", value: affects }] : []),
        ]}
      />
      <Action
        href={url}
        label="Update payment method"
        caption="One successful payment stops this immediately."
      />
    </Layout>
  );
}

export function finalNoticeText({
  url,
  workspaceName,
  amount,
  daysLeft,
  readOnlyFrom,
  cardLabel,
  affects,
}: FinalNoticeProps): string {
  return plain({
    claim: `Editing stops in ${daysLeft} days.`,
    body: [
      `We have tried your card for three weeks and every attempt was declined. On ${readOnlyFrom}, "${workspaceName}" becomes read-only.`,
      `Read-only is not locked. ${NOT_LOCKED}`,
    ],
    facts: [
      { label: "Outstanding", value: amount },
      ...(cardLabel ? [{ label: "Card", value: cardLabel }] : []),
      { label: "Read-only from", value: readOnlyFrom },
      ...(affects ? [{ label: "Affects", value: affects }] : []),
    ],
    action: { label: "Update payment method", href: url },
    note: "One successful payment stops this immediately. Your work is never deleted or locked, and export always works.",
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return (
    <FinalNotice
      url="https://app.canvas.design/billing"
      workspaceName="Northbound"
      amount="$15.00"
      daysLeft={3}
      readOnlyFrom="27 January 2027"
      cardLabel="Visa ending 4242"
      affects="3 editors · 34 files"
    />
  );
}
