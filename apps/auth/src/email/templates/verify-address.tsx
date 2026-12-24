/** Sent at sign-up. The account exists; this proves the address does. */
import { Action, Fallback, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type VerifyAddressProps = { url: string; name?: string };

export function VerifyAddress({ url, name }: VerifyAddressProps) {
  return (
    <Layout
      preview="Confirm your email address and your CANVAS account is ready."
      tone="ink"
      claim="Confirm this is you."
      reason="because someone signed up for CANVAS with it"
    >
      <Paragraph>
        {name ? `Hi ${name} — one click ` : "One click "}
        and your account is live. We ask so that nobody can sign up with an address they do not own.
      </Paragraph>
      <Action href={url} label="Verify my address" caption="This link expires in 24 hours." />
      <Fallback href={url} />
      <Note>
        Didn&rsquo;t sign up? Ignore this and nothing happens — the account is never created.
      </Note>
    </Layout>
  );
}

export function verifyAddressText({ url, name }: VerifyAddressProps): string {
  return plain({
    claim: "Confirm this is you.",
    body: [
      `${name ? `Hi ${name} — one click ` : "One click "}and your CANVAS account is live. We ask so that nobody can sign up with an address they do not own.`,
    ],
    action: { label: "Verify my address", href: url },
    note: "This link expires in 24 hours. Didn't sign up? Ignore this and nothing happens — the account is never created.",
    reason: "because someone signed up for CANVAS with it",
  });
}

export default function Preview() {
  return <VerifyAddress url="https://auth.canvas.design/verify?token=example" name="Puru" />;
}
