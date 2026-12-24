/**
 * Sent when somebody is invited to a workspace.
 *
 * Works for an address with no account yet: accepting is the first thing that
 * happens after sign-up (D-046). The word is "workspace", never "team" or
 * "organization" (D-048).
 */
import { Action, Fallback, Heading, Layout, Muted, Paragraph } from "./layout";

export type WorkspaceInvitationProps = {
  url: string;
  workspaceName: string;
  inviterName: string;
  /** The product label — "Can edit", not "admin" (D-048). */
  roleLabel: string;
  expiresInDays?: number;
};

export function WorkspaceInvitation({
  url,
  workspaceName,
  inviterName,
  roleLabel,
  expiresInDays = 7,
}: WorkspaceInvitationProps) {
  return (
    <Layout preview={`${inviterName} invited you to ${workspaceName}`}>
      <Heading>
        {inviterName} invited you to {workspaceName}
      </Heading>
      <Paragraph>
        You have been added as <strong>{roleLabel}</strong>. If you do not have a CANVAS
        account yet, you will make one on the way in and land straight in the workspace.
      </Paragraph>
      <Action href={url} label="Open the workspace" />
      <Muted>This invitation expires in {expiresInDays} days.</Muted>
      <Fallback href={url} />
    </Layout>
  );
}

export function workspaceInvitationText({
  url,
  workspaceName,
  inviterName,
  roleLabel,
  expiresInDays = 7,
}: WorkspaceInvitationProps): string {
  return [
    `${inviterName} invited you to the workspace "${workspaceName}" as ${roleLabel}.`,
    "",
    "Open it here:",
    url,
    "",
    "If you do not have a CANVAS account yet, you will make one on the way in.",
    `This invitation expires in ${expiresInDays} days.`,
  ].join("\n");
}

export default function Preview() {
  return (
    <WorkspaceInvitation
      url="https://app.canvas.design/invite/example"
      workspaceName="Northbound"
      inviterName="Puru"
      roleLabel="Can edit"
    />
  );
}
