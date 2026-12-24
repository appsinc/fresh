/**
 * Sent when somebody is invited to a workspace.
 *
 * **One template, two readers.** An invitation has to work for an address with
 * no account yet — accepting is the first thing that happens after sign-up, or
 * the invite is silently lost (D-046). `hasAccount` switches what the middle of
 * the email says; it is the same invitation either way, so it is one component
 * rather than two that drift.
 *
 * The word is "workspace", never "team" or "organization" (D-048).
 */
import { Action, Facts, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type WorkspaceInvitationProps = {
  url: string;
  workspaceName: string;
  inviterName: string;
  /** The product label — "Can edit", not "admin" (D-048). */
  roleLabel: string;
  expiresInDays?: number;
  /** False when the address has no CANVAS account yet. */
  hasAccount?: boolean;
  /** Optional colour: "34 files in 6 folders". */
  fileSummary?: string;
};

export function WorkspaceInvitation({
  url,
  workspaceName,
  inviterName,
  roleLabel,
  expiresInDays = 7,
  hasAccount = true,
  fileSummary,
}: WorkspaceInvitationProps) {
  const rows = [
    { label: "Workspace", value: workspaceName },
    { label: "Invited by", value: inviterName },
    { label: "Your role", value: roleLabel },
    ...(fileSummary ? [{ label: "Files", value: fileSummary }] : []),
  ];

  return (
    <Layout
      preview={`${inviterName} invited you to ${workspaceName}.`}
      tone="quiet"
      eyebrow="Workspace invitation"
      claim={
        hasAccount
          ? `${inviterName} invited you to ${workspaceName}.`
          : `You're invited to ${workspaceName}.`
      }
      reason={`because ${inviterName} invited you to a workspace`}
    >
      <Paragraph>
        {hasAccount
          ? "You already have a CANVAS account, so accepting takes one click and the workspace appears in your sidebar."
          : "You do not have a CANVAS account on this address yet. Create one and you land straight in the workspace — the invitation waits for you either way."}
      </Paragraph>
      <Facts rows={rows} />
      <Action
        href={url}
        label={hasAccount ? "Accept invitation" : "Create an account and join"}
        caption={`This invitation expires in ${expiresInDays} days.`}
      />
      <Note>
        {hasAccount
          ? `${roleLabel} is a seat on this workspace — ${inviterName}'s, not yours. Your own files stay where they are.`
          : "CANVAS is a design tool where the design file is JSX and Tailwind. There is no export step and no handoff — engineers open the file you drew in."}
      </Note>
    </Layout>
  );
}

export function workspaceInvitationText({
  url,
  workspaceName,
  inviterName,
  roleLabel,
  expiresInDays = 7,
  hasAccount = true,
  fileSummary,
}: WorkspaceInvitationProps): string {
  return plain({
    claim: hasAccount
      ? `${inviterName} invited you to ${workspaceName}.`
      : `You're invited to ${workspaceName}.`,
    body: [
      hasAccount
        ? "You already have a CANVAS account, so accepting takes one click and the workspace appears in your sidebar."
        : "If you do not have a CANVAS account on this address yet, create one and you land straight in the workspace — the invitation waits for you either way.",
    ],
    facts: [
      { label: "Workspace", value: workspaceName },
      { label: "Invited by", value: inviterName },
      { label: "Your role", value: roleLabel },
      ...(fileSummary ? [{ label: "Files", value: fileSummary }] : []),
    ],
    action: {
      label: hasAccount ? "Accept invitation" : "Create an account and join",
      href: url,
    },
    note: `This invitation expires in ${expiresInDays} days.`,
    reason: `because ${inviterName} invited you to a workspace`,
  });
}

export default function Preview() {
  return (
    <WorkspaceInvitation
      url="https://app.canvas.design/invite/example"
      workspaceName="Northbound"
      inviterName="Puru"
      roleLabel="Can edit"
      fileSummary="34 files in 6 folders"
    />
  );
}
