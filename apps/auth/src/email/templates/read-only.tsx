/**
 * Editing has stopped. This is the email that has to be trustworthy.
 *
 * It says exactly what still works and exactly what paused, because the reader
 * is deciding right now whether their work is safe. "Read-only, indefinitely"
 * is the whole promise: never locked, never deleted, export open in every
 * state including this one (D-050, `0002-business-model.md`).
 */
import { Action, Callout, Layout, Paragraph } from "./layout";
import { plain } from "./text";
import { Column, Row, Section, Text } from "@react-email/components";

export type ReadOnlyProps = {
  url: string;
  workspaceName: string;
};

const STILL_WORKS = "Opening files · syncing down · exporting · sharing links · commenting";
const PAUSED = "Editing · creating files · inviting members";
const PROMISE =
  "Your work is yours in every state, including this one. We said nothing is locked in, and a promise that lapses with a subscription was never a promise.";

export function ReadOnly({ url, workspaceName }: ReadOnlyProps) {
  return (
    <Layout
      preview={`${workspaceName} is read-only. Nothing is deleted and export still works.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="The workspace is now read-only."
      reason="because you handle billing for a CANVAS workspace"
    >
      <Paragraph>
        The retries are finished and none succeeded, so editing in {workspaceName} has stopped.
        This state lasts as long as it needs to — there is no deadline after it.
      </Paragraph>

      <Section className="mt-[28px] mb-0">
        <Row className="border-0 border-t border-solid border-line">
          <Column className="w-[90px] align-top py-[13px]">
            <Text className="text-accept text-[13px] leading-[22px] font-semibold m-0">
              Still works
            </Text>
          </Column>
          <Column className="align-top py-[13px]">
            <Text className="text-body text-[14px] leading-[22px] m-0">{STILL_WORKS}</Text>
          </Column>
        </Row>
        <Row className="border-0 border-t border-b border-solid border-line">
          <Column className="w-[90px] align-top py-[13px]">
            <Text className="text-caution text-[13px] leading-[22px] font-semibold m-0">
              Paused
            </Text>
          </Column>
          <Column className="align-top py-[13px]">
            <Text className="text-body text-[14px] leading-[22px] m-0">{PAUSED}</Text>
          </Column>
        </Row>
      </Section>

      <Callout tone="neutral" title="Nothing is deleted, and export never stops.">
        {PROMISE}
      </Callout>
      <Action
        href={url}
        label="Update payment method"
        caption="Editing resumes the moment a payment succeeds."
      />
    </Layout>
  );
}

export function readOnlyText({ url, workspaceName }: ReadOnlyProps): string {
  return plain({
    claim: "The workspace is now read-only.",
    body: [
      `The retries are finished and none succeeded, so editing in "${workspaceName}" has stopped. The workspace is read-only for now. This state lasts as long as it needs to — there is no deadline after it.`,
      `Still works: ${STILL_WORKS}`,
      `Paused: ${PAUSED}`,
      `Nothing is deleted, and export never stops. ${PROMISE}`,
    ],
    action: { label: "Update payment method", href: url },
    note: "Editing resumes the moment a payment succeeds. Your work is never deleted or locked, and export always works.",
    reason: "because you handle billing for a CANVAS workspace",
  });
}

export default function Preview() {
  return <ReadOnly url="https://app.canvas.design/billing" workspaceName="Northbound" />;
}
