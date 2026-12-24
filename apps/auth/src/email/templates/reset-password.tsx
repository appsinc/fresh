/** Sent on request. Says when it expires, because that is the question people have. */
import { Action, Fallback, Layout, Note, Paragraph, Strong } from "./layout";
import { plain } from "./text";

export type ResetPasswordProps = { url: string; expiresInMinutes?: number; address?: string };

export function ResetPassword({ url, expiresInMinutes = 60, address }: ResetPasswordProps) {
  return (
    <Layout
      preview="Choose a new password for your CANVAS account."
      tone="ink"
      claim="Reset your password."
      reason="because a password reset was requested for your account"
    >
      <Paragraph>
        Somebody asked to reset the password{address ? " for " : ""}
        {address ? <Strong>{address}</Strong> : ""}. If that was you, choose a new one now.
      </Paragraph>
      <Action
        href={url}
        label="Choose a new password"
        caption={`This link expires in ${expiresInMinutes} minutes and works once.`}
      />
      <Fallback href={url} />
      <Note>
        Didn&rsquo;t ask for this? Your password has not changed and no action is needed.
      </Note>
    </Layout>
  );
}

export function resetPasswordText({
  url,
  expiresInMinutes = 60,
  address,
}: ResetPasswordProps): string {
  return plain({
    claim: "Reset your password.",
    body: [
      `Somebody asked to reset the password${address ? ` for ${address}` : ""} on your CANVAS account. If that was you, choose a new one now.`,
    ],
    action: { label: "Choose a new password", href: url },
    note: `This link expires in ${expiresInMinutes} minutes and works once. Didn't ask for this? Your password has not changed and no action is needed.`,
    reason: "because a password reset was requested for your account",
  });
}

export default function Preview() {
  return <ResetPassword url="https://auth.canvas.design/reset?token=example" address="puru@dahal.me" />;
}
