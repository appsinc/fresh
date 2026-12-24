/**
 * The subscription is cancelled.
 *
 * The one thing this email exists to say is that **export stays available**.
 * Not for thirty days, not while a grace period runs — in every state,
 * including this one. That is the promise in `0002-business-model.md`, and a
 * promise that lapses with a subscription was never a promise (D-050).
 */
import { Action, Callout, Facts, Layout, Paragraph, Strong } from "./layout";
import { plain } from "./text";

export type SubscriptionCancelledProps = {
  url: string;
  workspaceName: string;
  /** Human date the paid period ends, e.g. "24 January". */
  editableUntil: string;
  cancelledOn?: string;
  filesKept?: string;
};

const EXPORT_PROMISE =
  "Not for 30 days, not while a grace period runs — in every state, including this one. Your files are JSX and Tailwind in a git repository, and you can take all of it whenever you want.";

export function SubscriptionCancelled({
  url,
  workspaceName,
  editableUntil,
  cancelledOn,
  filesKept,
}: SubscriptionCancelledProps) {
  return (
    <Layout
      preview={`${workspaceName} stays editable until ${editableUntil}. Export stays available permanently.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="Your subscription is cancelled."
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        {cancelledOn ? `You cancelled on ${cancelledOn}. ` : ""}
        {workspaceName} stays fully editable until <Strong>{editableUntil}</Strong>, the end of the
        period you have already paid for, and becomes read-only after that.
      </Paragraph>
      <Callout tone="neutral" title="Export stays available. Permanently.">
        {EXPORT_PROMISE}
      </Callout>
      <div style={{ height: "28px" }} />
      <Facts
        rows={[
          { label: "Editable until", value: editableUntil },
          { label: "Then", value: "Read-only, indefinitely" },
          { label: "Final invoice", value: "None — the period is paid" },
          ...(filesKept ? [{ label: "Files kept", value: filesKept }] : []),
        ]}
      />
      <Action
        href={url}
        label="Export my files"
        caption="Or resubscribe any time — nothing is deleted in the meantime."
      />
    </Layout>
  );
}

export function subscriptionCancelledText({
  url,
  workspaceName,
  editableUntil,
  cancelledOn,
  filesKept,
}: SubscriptionCancelledProps): string {
  return plain({
    claim: "Your subscription is cancelled.",
    body: [
      `${cancelledOn ? `You cancelled on ${cancelledOn}. ` : ""}"${workspaceName}" stays fully editable until ${editableUntil}, the end of the period you have already paid for, and becomes read-only after that.`,
      `Export stays available, permanently. ${EXPORT_PROMISE}`,
    ],
    facts: [
      { label: "Editable until", value: editableUntil },
      { label: "Then", value: "Read-only, indefinitely" },
      { label: "Final invoice", value: "None — the period is paid" },
      ...(filesKept ? [{ label: "Files kept", value: filesKept }] : []),
    ],
    action: { label: "Export my files", href: url },
    note: "Or resubscribe any time — nothing is deleted in the meantime. Your work is never deleted or locked, and export always works.",
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return (
    <SubscriptionCancelled
      url="https://app.canvas.design/settings/billing"
      workspaceName="Northbound"
      editableUntil="24 January 2027"
      cancelledOn="24 December"
      filesKept="34 files in 6 folders"
    />
  );
}
