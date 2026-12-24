/**
 * To the inviter, when somebody accepts.
 *
 * It exists because accepting can change the bill — an editor is a seat — and
 * the owner should learn that from us rather than from the invoice (D-047).
 */
import { Action, Facts, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type InvitationAcceptedProps = {
  url: string;
  workspaceName: string;
  memberName: string;
  memberAddress: string;
  roleLabel: string;
  /** Present only when the new member takes a seat. */
  seats?: { now: number; was: number; monthly: string };
};

export function InvitationAccepted({
  url,
  workspaceName,
  memberName,
  memberAddress,
  roleLabel,
  seats,
}: InvitationAcceptedProps) {
  const billed = Boolean(seats);
  return (
    <Layout
      preview={`${memberName} joined ${workspaceName}.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim={`${memberName} joined the workspace.`}
      reason="because you invited them to a workspace you own"
    >
      <Paragraph>
        {memberName} accepted the invitation you sent.{" "}
        {billed
          ? "They can edit, so the workspace now bills for one more seat."
          : "Their role is free and unlimited, so nothing about your bill changes."}
      </Paragraph>
      <Facts
        rows={[
          { label: "Member", value: `${memberName} · ${memberAddress}` },
          { label: "Role", value: roleLabel },
          ...(seats
            ? [
                { label: "Editor seats", value: `${seats.now} (was ${seats.was})` },
                { label: "From next invoice", value: seats.monthly },
              ]
            : []),
        ]}
      />
      <Action href={url} label="Manage members" variant="secondary" />
      <Note>
        {billed
          ? "Stripe prorates the change, so this invoice is charged for the part of the month that remains. Viewers and commenters are always free."
          : "Only owners and editors are seats. People who can comment or view are free and unlimited."}
      </Note>
    </Layout>
  );
}

export function invitationAcceptedText({
  url,
  workspaceName,
  memberName,
  memberAddress,
  roleLabel,
  seats,
}: InvitationAcceptedProps): string {
  return plain({
    claim: `${memberName} joined the workspace.`,
    body: [
      `${memberName} accepted the invitation you sent to "${workspaceName}". ${
        seats
          ? "They can edit, so the workspace now bills for one more seat."
          : "Their role is free and unlimited, so nothing about your bill changes."
      }`,
    ],
    facts: [
      { label: "Member", value: `${memberName} · ${memberAddress}` },
      { label: "Role", value: roleLabel },
      ...(seats
        ? [
            { label: "Editor seats", value: `${seats.now} (was ${seats.was})` },
            { label: "From next invoice", value: seats.monthly },
          ]
        : []),
    ],
    action: { label: "Manage members", href: url },
    note: "Only owners and editors are seats. People who can comment or view are free and unlimited.",
    reason: "because you invited them to a workspace you own",
  });
}

export default function Preview() {
  return (
    <InvitationAccepted
      url="https://app.canvas.design/settings/members"
      workspaceName="Northbound"
      memberName="Dan Okafor"
      memberAddress="dan@northbound.co"
      roleLabel="Can edit"
      seats={{ now: 3, was: 2, monthly: "$15.00 / month" }}
    />
  );
}
