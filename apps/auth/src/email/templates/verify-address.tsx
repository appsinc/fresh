/** Sent at sign-up. The account exists; this proves the address does. */
import { Action, Fallback, Heading, Layout, Paragraph } from "./layout";

export type VerifyAddressProps = { url: string; name?: string };

export function VerifyAddress({ url, name }: VerifyAddressProps) {
  return (
    <Layout preview="Confirm your email address">
      <Heading>Confirm your email address</Heading>
      <Paragraph>
        {name ? `Hi ${name} — ` : ""}
        confirm this address and your CANVAS account is ready.
      </Paragraph>
      <Action href={url} label="Confirm address" />
      <Fallback href={url} />
    </Layout>
  );
}

export function verifyAddressText({ url, name }: VerifyAddressProps): string {
  return [
    name ? `Hi ${name},` : "Hi,",
    "",
    "Confirm your email address and your CANVAS account is ready:",
    url,
    "",
    "If you were not expecting this email you can ignore it safely.",
  ].join("\n");
}

export default function Preview() {
  return <VerifyAddress url="https://auth.canvas.design/verify?token=example" name="Puru" />;
}
