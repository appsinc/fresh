/** Somebody's role in a shared workspace changed. Says what that actually means. */
import { Action, Facts, Layout, Paragraph } from "./layout";
import { plain } from "./text";
import { Section, Text } from "@react-email/components";

export type RoleChangedProps = {
  url: string;
  workspaceName: string;
  wasLabel: string;
  nowLabel: string;
  changedBy: string;
  /** What the new role lets them do, in the product's words (D-048). */
  meaning: string;
};

export function RoleChanged({
  url,
  workspaceName,
  wasLabel,
  nowLabel,
  changedBy,
  meaning,
}: RoleChangedProps) {
  return (
    <Layout
      preview={`Your role in ${workspaceName} is now ${nowLabel}.`}
      tone="quiet"
      eyebrow={workspaceName}
      claim="Your role changed."
      reason="because your role in a shared workspace changed"
    >
      <Paragraph>
        {changedBy} changed what you can do in {workspaceName}. It takes effect the next time you
        open the workspace.
      </Paragraph>
      <Facts
        rows={[
          { label: "Was", value: wasLabel },
          { label: "Now", value: nowLabel },
          { label: "Changed by", value: changedBy },
        ]}
      />
      <Section className="mt-[28px] mb-0">
        <Text className="text-ink text-[15px] leading-[24px] font-semibold m-0">
          What changes for you
        </Text>
        <Text className="text-secondary text-[14px] leading-[24px] mt-[10px] mb-0">{meaning}</Text>
      </Section>
      <Action href={url} label={`Open ${workspaceName}`} variant="secondary" />
    </Layout>
  );
}

export function roleChangedText({
  url,
  workspaceName,
  wasLabel,
  nowLabel,
  changedBy,
  meaning,
}: RoleChangedProps): string {
  return plain({
    claim: "Your role changed.",
    body: [
      `${changedBy} changed what you can do in "${workspaceName}". It takes effect the next time you open the workspace.`,
      `What changes for you: ${meaning}`,
    ],
    facts: [
      { label: "Was", value: wasLabel },
      { label: "Now", value: nowLabel },
      { label: "Changed by", value: changedBy },
    ],
    action: { label: `Open ${workspaceName}`, href: url },
    reason: "because your role in a shared workspace changed",
  });
}

export default function Preview() {
  return (
    <RoleChanged
      url="https://app.canvas.design/w/northbound"
      workspaceName="Northbound"
      wasLabel="Can comment"
      nowLabel="Can edit"
      changedBy="Mira Castellan"
      meaning="You can now create, edit and delete files, and invite people who can comment or view. You could already read and comment, and that has not changed."
    />
  );
}
