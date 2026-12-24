/**
 * The seat count moved, so the invoice will.
 *
 * Informational by design — it asks for nothing. Seat count is derived, never
 * stored, so this email is a report of a fact rather than a request to confirm
 * one (`0032-billing.md`).
 */
import { Action, Facts, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type SeatsChangedProps = {
  url: string;
  workspaceName: string;
  /** "Dan Okafor · now Can edit", or "Dan Okafor · removed". */
  change: string;
  seatsNow: number;
  seatsWas: number;
  wasMonthly: string;
  nowMonthly: string;
  nextInvoice?: string;
};

export function SeatsChanged({
  url,
  workspaceName,
  change,
  seatsNow,
  seatsWas,
  wasMonthly,
  nowMonthly,
  nextInvoice,
}: SeatsChangedProps) {
  const added = seatsNow > seatsWas;
  return (
    <Layout
      preview={`${workspaceName} now bills ${nowMonthly}.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="Your next invoice changes."
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        {added ? "An editor was added to" : "An editor was removed from"} {workspaceName}, so the
        workspace bills for {added ? "one more seat" : "one fewer seat"}. We are telling you because
        the amount changed, not to ask for anything.
      </Paragraph>
      <Facts
        rows={[
          { label: "Change", value: change },
          { label: "Editor seats", value: `${seatsNow} (was ${seatsWas})` },
          { label: "Was", value: wasMonthly },
          { label: "Now", value: nowMonthly },
          ...(nextInvoice ? [{ label: "Next invoice", value: nextInvoice }] : []),
        ]}
      />
      <Note>
        Stripe prorates mid-cycle, so this invoice charges only for the days that remain. Only
        owners and editors are seats — people who can comment or view are free and unlimited.
      </Note>
      <Action href={url} label="See billing" variant="secondary" />
    </Layout>
  );
}

export function seatsChangedText({
  url,
  workspaceName,
  change,
  seatsNow,
  seatsWas,
  wasMonthly,
  nowMonthly,
  nextInvoice,
}: SeatsChangedProps): string {
  const added = seatsNow > seatsWas;
  return plain({
    claim: "Your next invoice changes.",
    body: [
      `${added ? "An editor was added to" : "An editor was removed from"} "${workspaceName}", so the workspace bills for ${
        added ? "one more seat" : "one fewer seat"
      }. We are telling you because the amount changed, not to ask for anything.`,
    ],
    facts: [
      { label: "Change", value: change },
      { label: "Editor seats", value: `${seatsNow} (was ${seatsWas})` },
      { label: "Was", value: wasMonthly },
      { label: "Now", value: nowMonthly },
      ...(nextInvoice ? [{ label: "Next invoice", value: nextInvoice }] : []),
    ],
    action: { label: "See billing", href: url },
    note: "Stripe prorates mid-cycle, so this invoice charges only for the days that remain. Only owners and editors are seats — people who can comment or view are free and unlimited.",
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return (
    <SeatsChanged
      url="https://app.canvas.design/settings/billing"
      workspaceName="Northbound"
      change="Dan Okafor · now Can edit"
      seatsNow={3}
      seatsWas={2}
      wasMonthly="$10.00 / month"
      nowMonthly="$15.00 / month"
      nextInvoice="24 January 2027"
    />
  );
}
