/** Sent once the address is verified. The only email that explains the product. */
import { Action, Heading, Layout, Paragraph, Steps } from "./layout";
import { plain } from "./text";

export type WelcomeProps = { url: string; name?: string };

const STEPS = [
  {
    title: "Draw a screen",
    body: "Frames, auto-layout, components, a real inspector. It is the tool you already know how to use.",
  },
  {
    title: "Connect your agent",
    body: "One MCP command, and your agent edits the same file you have open. Not a copy of it.",
  },
  {
    title: "Open the code",
    body: "There is no export step. Your engineer opens the file you drew in, and it is already JSX.",
  },
];

export function Welcome({ name }: WelcomeProps) {
  return (
    <Layout
      preview="The design file is the code. Here is where to start."
      tone="quiet"
      eyebrow="Welcome"
      claim="The design file is the code."
      reason="because you created a CANVAS account"
    >
      <Heading>{name ? `Your account is ready, ${name}.` : "Your account is ready."}</Heading>
      <Paragraph>
        What you draw is real JSX and real Tailwind — not an approximation of it. Three things worth
        doing in the first ten minutes.
      </Paragraph>
      <Steps items={STEPS} />
      <Action
        href="https://app.canvas.design"
        label="Open CANVAS"
        caption="Free forever for one person, including unlimited MCP."
      />
    </Layout>
  );
}

export function welcomeText({ name }: WelcomeProps): string {
  return plain({
    claim: "The design file is the code.",
    body: [
      name ? `Your account is ready, ${name}.` : "Your account is ready.",
      "What you draw is real JSX and real Tailwind — not an approximation of it. Three things worth doing in the first ten minutes.",
    ],
    steps: STEPS,
    action: { label: "Open CANVAS", href: "https://app.canvas.design" },
    note: "Free forever for one person, including unlimited MCP.",
    reason: "because you created a CANVAS account",
  });
}

export default function PreviewWelcome() {
  return <Welcome url="https://app.canvas.design" name="Puru" />;
}
