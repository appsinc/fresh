/** A device we have not seen before signed in. Usually benign; occasionally not. */
import { Action, Callout, Facts, Layout, Paragraph } from "./layout";
import { plain } from "./text";

export type NewSignInProps = {
  url: string;
  when: string;
  device?: string;
  near?: string;
  ip?: string;
};

export function NewSignIn({ url, when, device, near, ip }: NewSignInProps) {
  const rows = [
    { label: "When", value: when },
    ...(device ? [{ label: "Device", value: device }] : []),
    ...(near ? [{ label: "Near", value: near }] : []),
    ...(ip ? [{ label: "IP", value: ip }] : []),
  ];

  return (
    <Layout
      preview="Your CANVAS account was signed in to from a new device."
      tone="ink"
      eyebrow="Security"
      claim="New sign-in to your account."
      reason="because your CANVAS account was signed in to on a new device"
    >
      <Paragraph>
        Your account was signed in to from a device we have not seen before. If that was you,
        nothing to do.
      </Paragraph>
      <Facts rows={rows} mono />
      <Callout tone="reject" title="Don't recognise this?">
        Sign out every device and change your password. The sign-in is already recorded, so you can
        act on it now.
      </Callout>
      <Action href={url} label="Review active sessions" variant="secondary" />
    </Layout>
  );
}

export function newSignInText({ url, when, device, near, ip }: NewSignInProps): string {
  return plain({
    claim: "New sign-in to your account.",
    body: [
      "Your CANVAS account was signed in to from a device we have not seen before. If that was you, nothing to do.",
    ],
    facts: [
      { label: "When", value: when },
      ...(device ? [{ label: "Device", value: device }] : []),
      ...(near ? [{ label: "Near", value: near }] : []),
      ...(ip ? [{ label: "IP", value: ip }] : []),
    ],
    action: { label: "Review active sessions", href: url },
    note: "Don't recognise this? Sign out every device and change your password.",
    reason: "because your CANVAS account was signed in to on a new device",
  });
}

export default function Preview() {
  return (
    <NewSignIn
      url="https://auth.canvas.design/sessions"
      when="24 Dec 2026, 09:41 GMT"
      device="Chrome 141 · Windows"
      near="Frankfurt, DE"
      ip="81.169.145.12"
    />
  );
}
