/**
 * An MCP harness completed OAuth 2.1 and can now act as the user.
 *
 * This is a security notice, not a feature announcement. An agent with
 * `files:write` can change any file the user can change, so the email names
 * exactly what it reached and makes revoking one click away.
 */
import { Action, Callout, Facts, Layout, Paragraph } from "./layout";
import { plain } from "./text";

export type AgentAuthorizedProps = {
  url: string;
  agentName: string;
  authorizedAt: string;
  /** Workspaces the grant covers, already formatted. */
  reaches: string;
  scopes: string;
};

export function AgentAuthorized({
  url,
  agentName,
  authorizedAt,
  reaches,
  scopes,
}: AgentAuthorizedProps) {
  return (
    <Layout
      preview={`${agentName} can now read and edit your CANVAS files over MCP.`}
      tone="ink"
      eyebrow="Security"
      claim="An agent was given access."
      reason="because an agent was authorized on your CANVAS account"
    >
      <Paragraph>
        {agentName} completed authorization and can now read and edit your files over MCP. It acts
        as you, so we tell you every time one connects.
      </Paragraph>
      <Facts
        rows={[
          { label: "Agent", value: agentName },
          { label: "Authorized", value: authorizedAt },
          { label: "Can reach", value: reaches },
          { label: "Scopes", value: scopes },
        ]}
        mono
      />
      <Callout tone="reject" title="Didn't authorize this?">
        Revoke it now. An agent with write access can change any file you can change, in every
        workspace listed above.
      </Callout>
      <Action href={url} label="Review connected agents" variant="secondary" />
    </Layout>
  );
}

export function agentAuthorizedText({
  url,
  agentName,
  authorizedAt,
  reaches,
  scopes,
}: AgentAuthorizedProps): string {
  return plain({
    claim: "An agent was given access.",
    body: [
      `${agentName} completed authorization and can now read and edit your CANVAS files over MCP. It acts as you, so we tell you every time one connects.`,
    ],
    facts: [
      { label: "Agent", value: agentName },
      { label: "Authorized", value: authorizedAt },
      { label: "Can reach", value: reaches },
      { label: "Scopes", value: scopes },
    ],
    action: { label: "Review connected agents", href: url },
    note: "Didn't authorize this? Revoke it now — an agent with write access can change any file you can change.",
    reason: "because an agent was authorized on your CANVAS account",
  });
}

export default function Preview() {
  return (
    <AgentAuthorized
      url="https://app.canvas.design/settings/agents"
      agentName="Claude Code"
      authorizedAt="24 Dec 2026, 16:22 GMT"
      reaches="Personal · Northbound"
      scopes="files:read files:write"
    />
  );
}
