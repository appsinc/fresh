/** Sent on request. Says when it expires, because that is the question people have. */
import { Action, Fallback, Heading, Layout, Muted, Paragraph } from "./layout";

export type ResetPasswordProps = { url: string; expiresInMinutes?: number };

export function ResetPassword({ url, expiresInMinutes = 60 }: ResetPasswordProps) {
  return (
    <Layout preview="Reset your password">
      <Heading>Reset your password</Heading>
      <Paragraph>Choose a new password for your CANVAS account.</Paragraph>
      <Action href={url} label="Choose a new password" />
      <Muted>This link expires in {expiresInMinutes} minutes and can be used once.</Muted>
      <Fallback href={url} />
    </Layout>
  );
}

export function resetPasswordText({ url, expiresInMinutes = 60 }: ResetPasswordProps): string {
  return [
    "Choose a new password for your CANVAS account:",
    url,
    "",
    `This link expires in ${expiresInMinutes} minutes and can be used once.`,
    "If you did not ask for this, your password has not changed and you can ignore this email.",
  ].join("\n");
}

export default function Preview() {
  return <ResetPassword url="https://auth.canvas.design/reset?token=example" />;
}
