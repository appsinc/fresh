/**
 * Sent to the *new* address when somebody changes the one on their account.
 *
 * The old address gets its own notice, so the change cannot happen quietly —
 * an address change that only tells the new address is an account takeover
 * with a confirmation step.
 */
import { Action, Facts, Fallback, Layout, Note, Paragraph } from "./layout";
import { plain } from "./text";

export type VerifyNewAddressProps = {
  url: string;
  currentAddress: string;
  newAddress: string;
};

export function VerifyNewAddress({ url, currentAddress, newAddress }: VerifyNewAddressProps) {
  return (
    <Layout
      preview="Confirm your new email address for CANVAS."
      tone="ink"
      claim="Confirm your new address."
      reason="because it was added to a CANVAS account"
    >
      <Paragraph>
        You asked to move your CANVAS account to this address. Confirm it here and the change takes
        effect — until then, the old address still signs you in.
      </Paragraph>
      <Facts
        rows={[
          { label: "Current address", value: currentAddress },
          { label: "New address", value: newAddress },
        ]}
        mono
      />
      <Action href={url} label="Confirm this address" caption="This link expires in 24 hours." />
      <Fallback href={url} />
      <Note>
        Didn&rsquo;t request this? Ignore it. We also told the old address, so the change cannot
        happen quietly.
      </Note>
    </Layout>
  );
}

export function verifyNewAddressText({
  url,
  currentAddress,
  newAddress,
}: VerifyNewAddressProps): string {
  return plain({
    claim: "Confirm your new address.",
    body: [
      "You asked to move your CANVAS account to this address. Confirm it here and the change takes effect — until then, the old address still signs you in.",
    ],
    facts: [
      { label: "Current address", value: currentAddress },
      { label: "New address", value: newAddress },
    ],
    action: { label: "Confirm this address", href: url },
    note: "This link expires in 24 hours. Didn't request this? Ignore it — we also told the old address, so the change cannot happen quietly.",
    reason: "because it was added to a CANVAS account",
  });
}

export default function Preview() {
  return (
    <VerifyNewAddress
      url="https://auth.canvas.design/verify-change?token=example"
      currentAddress="puru@dahal.me"
      newAddress="puru@appsinc.dev"
    />
  );
}
