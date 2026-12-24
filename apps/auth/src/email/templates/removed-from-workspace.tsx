/**
 * Access to a shared workspace ended.
 *
 * The anxious question is "did I lose my own work", so that is answered before
 * anything else. We cannot restore access from our side and the email says so,
 * rather than inviting a support thread that ends the same way.
 */
import { Action, Callout, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type RemovedFromWorkspaceProps = {
  url: string;
  workspaceName: string;
  removedBy: string;
  when?: string;
};

export function RemovedFromWorkspace({
  url,
  workspaceName,
  removedBy,
  when,
}: RemovedFromWorkspaceProps) {
  return (
    <Layout
      preview={`You no longer have access to ${workspaceName}. Your own files are untouched.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="You no longer have access."
      reason="because your access to a shared workspace ended"
    >
      <Paragraph>
        {removedBy} removed you from {workspaceName}
        {when ? ` on ${when}` : ""}. The workspace and its files are no longer in your sidebar.
      </Paragraph>
      <Callout tone="neutral" title="Your own files are untouched.">
        Anything in your personal workspace stays yours, including files you created before joining
        this one. Your CANVAS account is unaffected.
      </Callout>
      <Action href={url} label="Open my workspace" variant="secondary" />
      <Note>
        Think this is a mistake? Ask {removedBy} to invite you again — we cannot restore access from
        our side.
      </Note>
    </Layout>
  );
}

export function removedFromWorkspaceText({
  url,
  workspaceName,
  removedBy,
  when,
}: RemovedFromWorkspaceProps): string {
  return plain({
    claim: "You no longer have access.",
    body: [
      `${removedBy} removed you from "${workspaceName}"${when ? ` on ${when}` : ""}. The workspace and its files are no longer in your sidebar.`,
      "Your own files are untouched. Anything in your personal workspace stays yours, including files you created before joining this one. Your CANVAS account is unaffected.",
    ],
    action: { label: "Open my workspace", href: url },
    note: `Think this is a mistake? Ask ${removedBy} to invite you again — we cannot restore access from our side.`,
    reason: "because your access to a shared workspace ended",
  });
}

export default function Preview() {
  return (
    <RemovedFromWorkspace
      url="https://app.canvas.design"
      workspaceName="Northbound"
      removedBy="Mira Castellan"
      when="24 December"
    />
  );
}
