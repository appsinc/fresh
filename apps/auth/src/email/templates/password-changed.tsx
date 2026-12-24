/** Sent after a reset completes. Nobody asked for it; that is the point. */
import { Action, Callout, Facts, Layout, Paragraph } from "./layout";
import { plain } from "./text";

export type PasswordChangedProps = {
  url: string;
  when: string;
  device?: string;
  near?: string;
};

export function PasswordChanged({ url, when, device, near }: PasswordChangedProps) {
  const rows = [
    { label: "When", value: when },
    ...(device ? [{ label: "Device", value: device }] : []),
    ...(near ? [{ label: "Near", value: near }] : []),
  ];

  return (
    <Layout
      preview="The password on your CANVAS account was changed."
      tone="ink"
      eyebrow="Security"
      claim="Your password was changed."
      reason="because your CANVAS password was changed"
    >
      <Paragraph>
        The password on your CANVAS account was just changed. Every other session was signed out.
      </Paragraph>
      <Facts rows={rows} mono />
      <Callout tone="reject" title="Wasn't you?">
        Reset the password immediately and we will lock the account while you do.
      </Callout>
      <Action href={url} label="Secure my account" variant="secondary" />
    </Layout>
  );
}

export function passwordChangedText({ url, when, device, near }: PasswordChangedProps): string {
  return plain({
    claim: "Your password was changed.",
    body: [
      "The password on your CANVAS account was just changed. Every other session was signed out.",
    ],
    facts: [
      { label: "When", value: when },
      ...(device ? [{ label: "Device", value: device }] : []),
      ...(near ? [{ label: "Near", value: near }] : []),
    ],
    action: { label: "Wasn't you? Secure my account", href: url },
    note: "If this was not you, reset the password immediately and we will lock the account while you do.",
    reason: "because your CANVAS password was changed",
  });
}

export default function Preview() {
  return (
    <PasswordChanged
      url="https://auth.canvas.design/security"
      when="24 Dec 2026, 14:08 GMT"
      device="macOS · CANVAS 1.0"
      near="Kathmandu, NP"
    />
  );
}
