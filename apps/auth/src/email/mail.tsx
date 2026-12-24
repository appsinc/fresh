/**
 * Rendering the templates and handing them to the sender.
 *
 * One function per email so a caller never assembles a subject line, and the
 * text alternative is never forgotten — `render` returns HTML only, so pairing
 * the two has to happen somewhere, and this is the somewhere.
 */

import { render } from "@react-email/components";
import type { Email, Sender } from "./send";
import { sendQuietly } from "./send";
import { VerifyAddress, verifyAddressText } from "./templates/verify-address";
import { ResetPassword, resetPasswordText } from "./templates/reset-password";
import {
  WorkspaceInvitation,
  workspaceInvitationText,
  type WorkspaceInvitationProps,
} from "./templates/workspace-invitation";
import { PaymentFailed, paymentFailedText, type PaymentFailedProps } from "./templates/payment-failed";

export async function verifyAddressEmail(
  to: string,
  props: { url: string; name?: string },
): Promise<Email> {
  return {
    to,
    subject: "Confirm your email address",
    html: await render(<VerifyAddress {...props} />),
    text: verifyAddressText(props),
  };
}

export async function resetPasswordEmail(
  to: string,
  props: { url: string; expiresInMinutes?: number },
): Promise<Email> {
  return {
    to,
    subject: "Reset your password",
    html: await render(<ResetPassword {...props} />),
    text: resetPasswordText(props),
  };
}

export async function workspaceInvitationEmail(
  to: string,
  props: WorkspaceInvitationProps,
): Promise<Email> {
  return {
    to,
    subject: `${props.inviterName} invited you to ${props.workspaceName}`,
    html: await render(<WorkspaceInvitation {...props} />),
    text: workspaceInvitationText(props),
  };
}

export async function paymentFailedEmail(to: string, props: PaymentFailedProps): Promise<Email> {
  return {
    to,
    subject: `Payment failed for ${props.workspaceName}`,
    html: await render(<PaymentFailed {...props} />),
    text: paymentFailedText(props),
  };
}

export { sendQuietly };
export type { Email, Sender };
