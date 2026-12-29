/**
 * Rendering the templates and handing them to the sender.
 *
 * One function per email so a caller never assembles a subject line, and the
 * text alternative is never forgotten — `render` returns HTML only, so pairing
 * the two has to happen somewhere, and this is the somewhere.
 *
 * **The four original signatures are a contract.** `src/auth.ts` calls
 * `verifyAddressEmail`, `resetPasswordEmail`, `workspaceInvitationEmail` and
 * `paymentFailedEmail` from better-auth's hooks and the Stripe webhook. They
 * stay `(to, props) => Promise<Email>`, and every prop added since is optional,
 * so no call site had to change when the set grew from four to eighteen.
 */

// **`render` comes from its own package, not from `@react-email/components`.**
//
// `@react-email/render` declares a `workerd` export condition and ships an
// edge build; `@react-email/components` re-exports it with no such condition,
// so the bundle took the browser build and `render` arrived as something that
// is not a function. Production logged `TypeError: render2 is not a function`
// on every email it ever tried to send — invitations, verification, password
// resets — and the only visible symptom was mail that never arrived.
import { render } from "@react-email/render";
import type { Email, Sender } from "./send";
import { sendQuietly } from "./send";

import { Welcome, welcomeText, type WelcomeProps } from "./templates/welcome";
import { VerifyAddress, verifyAddressText } from "./templates/verify-address";
import { ResetPassword, resetPasswordText } from "./templates/reset-password";
import {
  PasswordChanged,
  passwordChangedText,
  type PasswordChangedProps,
} from "./templates/password-changed";
import { NewSignIn, newSignInText, type NewSignInProps } from "./templates/new-sign-in";
import {
  VerifyNewAddress,
  verifyNewAddressText,
  type VerifyNewAddressProps,
} from "./templates/verify-new-address";
import {
  WorkspaceInvitation,
  workspaceInvitationText,
  type WorkspaceInvitationProps,
} from "./templates/workspace-invitation";
import {
  InvitationAccepted,
  invitationAcceptedText,
  type InvitationAcceptedProps,
} from "./templates/invitation-accepted";
import { RoleChanged, roleChangedText, type RoleChangedProps } from "./templates/role-changed";
import {
  RemovedFromWorkspace,
  removedFromWorkspaceText,
  type RemovedFromWorkspaceProps,
} from "./templates/removed-from-workspace";
import {
  AgentAuthorized,
  agentAuthorizedText,
  type AgentAuthorizedProps,
} from "./templates/agent-authorized";
import {
  PaymentFailed,
  paymentFailedText,
  type PaymentFailedProps,
} from "./templates/payment-failed";
import { FinalNotice, finalNoticeText, type FinalNoticeProps } from "./templates/final-notice";
import { ReadOnly, readOnlyText, type ReadOnlyProps } from "./templates/read-only";
import {
  PaymentRecovered,
  paymentRecoveredText,
  type PaymentRecoveredProps,
} from "./templates/payment-recovered";
import { SeatsChanged, seatsChangedText, type SeatsChangedProps } from "./templates/seats-changed";
import {
  SubscriptionCancelled,
  subscriptionCancelledText,
  type SubscriptionCancelledProps,
} from "./templates/subscription-cancelled";

// --- account ---------------------------------------------------------------

export async function welcomeEmail(to: string, props: WelcomeProps): Promise<Email> {
  return {
    to,
    subject: "Your Fresh account is ready",
    html: await render(<Welcome {...props} />),
    text: welcomeText(props),
  };
}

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
  props: { url: string; expiresInMinutes?: number; address?: string },
): Promise<Email> {
  return {
    to,
    subject: "Reset your password",
    html: await render(<ResetPassword {...props} />),
    text: resetPasswordText(props),
  };
}

export async function passwordChangedEmail(
  to: string,
  props: PasswordChangedProps,
): Promise<Email> {
  return {
    to,
    subject: "Your Fresh password was changed",
    html: await render(<PasswordChanged {...props} />),
    text: passwordChangedText(props),
  };
}

export async function newSignInEmail(to: string, props: NewSignInProps): Promise<Email> {
  return {
    to,
    subject: "New sign-in to your Fresh account",
    html: await render(<NewSignIn {...props} />),
    text: newSignInText(props),
  };
}

export async function verifyNewAddressEmail(
  to: string,
  props: VerifyNewAddressProps,
): Promise<Email> {
  return {
    to,
    subject: "Confirm your new email address",
    html: await render(<VerifyNewAddress {...props} />),
    text: verifyNewAddressText(props),
  };
}

// --- workspace -------------------------------------------------------------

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

export async function invitationAcceptedEmail(
  to: string,
  props: InvitationAcceptedProps,
): Promise<Email> {
  return {
    to,
    subject: `${props.memberName} joined ${props.workspaceName}`,
    html: await render(<InvitationAccepted {...props} />),
    text: invitationAcceptedText(props),
  };
}

export async function roleChangedEmail(to: string, props: RoleChangedProps): Promise<Email> {
  return {
    to,
    subject: `Your role in ${props.workspaceName} changed`,
    html: await render(<RoleChanged {...props} />),
    text: roleChangedText(props),
  };
}

export async function removedFromWorkspaceEmail(
  to: string,
  props: RemovedFromWorkspaceProps,
): Promise<Email> {
  return {
    to,
    subject: `You no longer have access to ${props.workspaceName}`,
    html: await render(<RemovedFromWorkspace {...props} />),
    text: removedFromWorkspaceText(props),
  };
}

export async function agentAuthorizedEmail(
  to: string,
  props: AgentAuthorizedProps,
): Promise<Email> {
  return {
    to,
    subject: `${props.agentName} was given access to your Fresh account`,
    html: await render(<AgentAuthorized {...props} />),
    text: agentAuthorizedText(props),
  };
}

// --- billing ---------------------------------------------------------------

/**
 * The dunning sequence is three emails, not one with a flag.
 *
 * `readOnly` is kept because `auth.ts` passes it today and because the
 * distinction it draws is real — but the lapsed state is its own template now,
 * since "we will retry" and "editing has stopped" are different emails doing
 * different jobs, not two phrasings of one.
 */
export async function paymentFailedEmail(
  to: string,
  props: PaymentFailedProps & { readOnly?: boolean },
): Promise<Email> {
  if (props.readOnly) {
    return readOnlyEmail(to, { url: props.url, workspaceName: props.workspaceName });
  }
  return {
    to,
    subject: `Payment failed for ${props.workspaceName}`,
    html: await render(<PaymentFailed {...props} />),
    text: paymentFailedText(props),
  };
}

export async function finalNoticeEmail(to: string, props: FinalNoticeProps): Promise<Email> {
  return {
    to,
    subject: `${props.workspaceName} goes read-only in ${props.daysLeft} days`,
    html: await render(<FinalNotice {...props} />),
    text: finalNoticeText(props),
  };
}

export async function readOnlyEmail(to: string, props: ReadOnlyProps): Promise<Email> {
  return {
    to,
    subject: `${props.workspaceName} is now read-only`,
    html: await render(<ReadOnly {...props} />),
    text: readOnlyText(props),
  };
}

export async function paymentRecoveredEmail(
  to: string,
  props: PaymentRecoveredProps,
): Promise<Email> {
  return {
    to,
    subject: `${props.workspaceName} is back to normal`,
    html: await render(<PaymentRecovered {...props} />),
    text: paymentRecoveredText(props),
  };
}

export async function seatsChangedEmail(to: string, props: SeatsChangedProps): Promise<Email> {
  return {
    to,
    subject: `Your next invoice for ${props.workspaceName} changes`,
    html: await render(<SeatsChanged {...props} />),
    text: seatsChangedText(props),
  };
}

export async function subscriptionCancelledEmail(
  to: string,
  props: SubscriptionCancelledProps,
): Promise<Email> {
  return {
    to,
    subject: `Your Fresh subscription for ${props.workspaceName} is cancelled`,
    html: await render(<SubscriptionCancelled {...props} />),
    text: subscriptionCancelledText(props),
  };
}

export { sendQuietly };
export type { Email, Sender };
