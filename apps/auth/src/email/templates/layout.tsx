/**
 * The shell every email is built in, so an eighteenth template is a component
 * rather than a copy-paste (D-051).
 *
 * **Tailwind, through React Email's `<Tailwind>`.** It compiles the classes and
 * inlines the result, which is what makes Tailwind safe in mail: what ships is
 * inline `style` attributes, not a stylesheet a client can strip.
 *
 * Three rules this file does not break, because email is not a browser:
 *
 * 1. **No `flex`, `grid`, `gap` or `space-*`.** Outlook renders through Word
 *    and ignores all of them. Columns come from `<Row>`/`<Column>`, which are
 *    real tables; spacing comes from padding and margin on block elements.
 * 2. **`pixelBasedPreset` is not optional.** Without it Tailwind emits `rem`,
 *    and a client with no root font size renders the whole email at a default
 *    nobody chose.
 * 3. **No SVG.** Gmail, Outlook and Yahoo all strip it. The logo is a PNG at an
 *    absolute https URL — see `assetUrl`.
 *
 * The design is `docs/specs/0032-billing.md` and Paper page `07 · Email`.
 */

import {
  Body,
  Button,
  Column,
  Container,
  Head,
  Hr,
  Html,
  Img,
  Preview,
  Row,
  Section,
  Tailwind,
  Text,
  pixelBasedPreset,
  type TailwindConfig,
} from "@react-email/components";
import type { ReactNode } from "react";

/**
 * Where the logo lives.
 *
 * Mail cannot reference a relative path or a local file, so this has to be an
 * absolute, publicly reachable URL — the recipient's client fetches it from
 * wherever they are, with no session and no headers from us.
 *
 * The source PNGs are committed at `apps/auth/assets/email/` and are served
 * from the `fresh-cdn` R2 bucket under `emails/`. Re-upload after changing
 * either file, or the mail keeps serving the old one — they are published with
 * a one-year immutable cache, so a changed logo wants a new filename rather
 * than an overwrite. That is why the Fresh lockup landed as
 * `fresh-wordmark*.png` beside the old `fresh-logo*.png` rather than replacing
 * it in place.
 *
 * **Now a custom domain**, `cdn.freshdesign.ai`. It was an `r2.dev` URL, which
 * Cloudflare rate-limits and does not intend for production traffic — and email
 * is the worst place to discover a rate limit, because the image fails for the
 * recipient silently, long after we sent it.
 *
 * Deliberately **not** `process.env`. This Worker takes a validated `Env`
 * object (`src/env.ts`) rather than reading ambient globals, and `process.env`
 * inside a Worker is a nodejs_compat shim that skips that validation. The
 * default is the real host, so templates render standalone in tests and in the
 * preview server; a deployment serving assets from somewhere else calls
 * `setAssetBase` once at startup.
 */
const DEFAULT_ASSET_BASE = "https://cdn.freshdesign.ai/emails";

let assetBase = DEFAULT_ASSET_BASE;

/** Point the templates at a different asset host. Call once, at startup. */
export function setAssetBase(base: string): void {
  assetBase = base.replace(/\/+$/, "");
}

export const assetUrl = (file: string) => `${assetBase}/${file}`;

/**
 * The palette, as literals.
 *
 * Email has no CSS custom properties, so the token set from the design file is
 * flattened here. Semantic colours are the product's own at their light values,
 * so an email and a screen mean the same thing by the same colour.
 */
export const palette = {
  page: "#EDEDEF",
  surface: "#FFFFFF",
  ink: "#111111",
  body: "#3F3F46",
  secondary: "#52525B",
  muted: "#71717A",
  faint: "#9A9AA2",
  line: "#E4E4E7",
  /**
   * The brand green for fills. Tailwind emerald-600, the same ramp the product
   * accent comes from (D-084) — the logo's old red survived a rename and was
   * still being sent on every transactional email.
   *
   * 3.77:1 on white, so it is a fill and never text.
   */
  brand: "#059669",
  /** The readable green, for the eyebrow. Emerald-700, 5.48:1 on white. */
  brandText: "#047857",
  caution: "#936316",
  cautionWash: "#FEF8EC",
  reject: "#A3093D",
  rejectWash: "#FDF0F4",
  accept: "#0E793C",
  acceptWash: "#EFF9F3",
  neutralWash: "#F7F7F8",
} as const;

/**
 * Inter and JetBrains Mono are the design's faces, but Gmail strips `@font-face`
 * and most clients have neither installed, so both stacks fall back to
 * something every platform already has.
 */
const sans = [
  "Inter",
  "-apple-system",
  "BlinkMacSystemFont",
  "Segoe UI",
  "Roboto",
  "Helvetica",
  "Arial",
  "sans-serif",
];
const mono = ["JetBrains Mono", "ui-monospace", "SFMono-Regular", "Menlo", "Consolas", "monospace"];

export const tailwindConfig: TailwindConfig = {
  // Without this every size ships as rem and renders at the client's default.
  presets: [pixelBasedPreset],
  theme: {
    extend: {
      colors: palette,
      fontFamily: { sans, mono },
    },
  },
};

/**
 * The masthead treatment, and which one a template gets is a product decision
 * rather than a styling one (`0032-billing.md`).
 *
 * `brand` is a full-bleed green block. **Nothing uses it.** At 600px wide a
 * saturated masthead reads as a banner before it reads as identity, which made the
 * welcome and invitation emails look like something had gone wrong. It is kept
 * for marketing mail, which is a different medium with a different contract.
 */
export type Tone = "ink" | "quiet" | "brand";

type LayoutProps = {
  /** The line shown in the inbox list before anything is opened. */
  preview: string;
  tone?: Tone;
  /** Small caps line above the claim, e.g. "Security" or the workspace name. */
  eyebrow?: string;
  /** The headline. Keep it one sentence — it sets at 42px, or 32px when long. */
  claim: string;
  /** Shown in the footer, so the reader knows why this reached them. */
  reason?: string;
  children: ReactNode;
};

export function Layout({
  preview,
  tone = "quiet",
  eyebrow,
  claim,
  reason = "because you have a Fresh account",
  children,
}: LayoutProps) {
  const reversed = tone !== "quiet";
  const mastheadBg = tone === "brand" ? "bg-brand" : tone === "ink" ? "bg-ink" : "bg-surface";
  // Long headlines step down rather than wrapping to three lines.
  const claimSize = claim.length > 36 ? "text-[32px] leading-[40px]" : "text-[42px] leading-[48px]";

  return (
    <Html lang="en">
      <Head />
      <Preview>{preview}</Preview>
      <Tailwind config={tailwindConfig}>
        <Body className="bg-page font-sans m-0 py-[40px]">
          <Container className="w-[600px] max-w-full mx-auto p-0">
            <Section className="bg-surface">
              <Section
                className={`${mastheadBg} px-[48px] pt-[44px] ${
                  reversed ? "pb-[44px]" : "pb-[32px] border-0 border-b border-solid border-line"
                }`}
              >
                <Img
                  src={assetUrl(
                    reversed ? "fresh-wordmark-reversed.png" : "fresh-wordmark.png",
                  )}
                  alt="Fresh"
                  width={93}
                  height={34}
                  className="block border-0"
                />
                {eyebrow ? (
                  <Text
                    className={`${
                      reversed ? "text-surface" : "text-brandText"
                    } text-[12px] leading-[18px] font-semibold tracking-[0.08em] uppercase m-0 ${
                      reversed ? "mt-[52px]" : "mt-[28px]"
                    }`}
                  >
                    {eyebrow}
                  </Text>
                ) : null}
                <Text
                  className={`${reversed ? "text-surface" : "text-ink"} ${claimSize} font-semibold tracking-[-0.03em] m-0 ${
                    eyebrow ? "mt-[14px]" : reversed ? "mt-[52px]" : "mt-[28px]"
                  }`}
                >
                  {claim}
                </Text>
              </Section>

              <Section className="px-[48px] pt-[40px] pb-[48px]">{children}</Section>
            </Section>

            <Section className="px-[48px] pt-[26px] pb-[8px]">
              <Text className="text-muted text-[13px] leading-[20px] m-0">
                <a href="https://fresh.new/docs" className="text-muted no-underline">
                  Docs
                </a>
                {"  ·  "}
                <a href="https://fresh.new/changelog" className="text-muted no-underline">
                  Changelog
                </a>
                {"  ·  "}
                <a href="https://fresh.new/settings/email" className="text-muted no-underline">
                  Email settings
                </a>
              </Text>
              <Text className="text-faint text-[12px] leading-[19px] mt-[12px] mb-0">
                {`Sent to you ${reason}. This is an account email, not marketing.`}
              </Text>
              <Text className="text-faint text-[12px] leading-[19px] mt-[12px] mb-0">
                Apps Inc · 2261 Market St, San Francisco, CA 94114
              </Text>
            </Section>
          </Container>
        </Body>
      </Tailwind>
    </Html>
  );
}

/** The opening line of a body — a statement, not a greeting. */
export function Heading({ children }: { children: ReactNode }) {
  return (
    <Text className="text-ink text-[20px] leading-[28px] font-semibold tracking-[-0.012em] mt-0 mb-[14px]">
      {children}
    </Text>
  );
}

export function Paragraph({ children }: { children: ReactNode }) {
  return <Text className="text-body text-[16px] leading-[27px] mt-0 mb-[18px]">{children}</Text>;
}

export function Muted({ children }: { children: ReactNode }) {
  return <Text className="text-muted text-[13px] leading-[21px] mt-0 mb-[10px]">{children}</Text>;
}

/** Emphasis inside a paragraph. A `<strong>` that keeps the design's ink. */
export function Strong({ children }: { children: ReactNode }) {
  return <strong className="text-ink font-semibold">{children}</strong>;
}

export function Action({
  href,
  label,
  caption,
  variant = "primary",
}: {
  href: string;
  label: string;
  caption?: string;
  variant?: "primary" | "secondary";
}) {
  const primary = variant === "primary";
  return (
    <Section className="mt-[30px] mb-0">
      <Button
        href={href}
        className={`${
          primary
            ? "bg-ink text-surface"
            : "bg-surface text-ink border border-solid border-[#D4D4D8]"
        } box-border w-full rounded-[6px] py-[17px] text-center text-[16px] leading-[20px] font-semibold no-underline`}
      >
        {label}
      </Button>
      {caption ? (
        <Text className="text-faint text-[13px] leading-[20px] text-center mt-[14px] mb-0">
          {caption}
        </Text>
      ) : null}
    </Section>
  );
}

/**
 * The same link, spelled out.
 *
 * Button markup is the first thing a strict client strips, and a reader who
 * cannot see the button has no other way to continue.
 */
export function Fallback({ href }: { href: string }) {
  return (
    <Section className="mt-[34px] pt-[34px] border-0 border-t border-solid border-line">
      <Text className="text-muted text-[13px] leading-[21px] m-0">
        Or paste this into your browser:
      </Text>
      <Text className="font-mono text-secondary text-[12px] leading-[20px] mt-[8px] mb-0 break-all">
        {href}
      </Text>
    </Section>
  );
}

/** A closing note under a rule — the caveat, the "wasn't you", the small print. */
export function Note({ children }: { children: ReactNode }) {
  return (
    <Section className="mt-[32px] pt-[32px] border-0 border-t border-solid border-line">
      <Text className="text-muted text-[13px] leading-[21px] m-0">{children}</Text>
    </Section>
  );
}

export type Fact = { label: string; value: string };

/**
 * Label and value rows.
 *
 * `<Row>`/`<Column>` because this is the one place the design has real columns,
 * and a table is the only thing every client agrees on.
 */
export function Facts({ rows, mono: isMono = false }: { rows: Fact[]; mono?: boolean }) {
  return (
    <Section className="mt-0 mb-0">
      {rows.map((row, i) => (
        <Row
          key={row.label}
          className={`border-0 border-b border-solid border-line ${
            i === 0 ? "border-t" : ""
          }`}
        >
          <Column className="w-[132px] align-top py-[13px]">
            <Text className="text-faint text-[14px] leading-[22px] m-0">{row.label}</Text>
          </Column>
          <Column className="align-top py-[13px]">
            <Text
              className={`text-ink ${
                isMono ? "font-mono text-[13px]" : "font-sans text-[14px] font-medium"
              } leading-[22px] m-0`}
            >
              {row.value}
            </Text>
          </Column>
        </Row>
      ))}
    </Section>
  );
}

export type CalloutTone = "caution" | "reject" | "accept" | "neutral";

/** A bordered aside. The urgency lives here rather than in the masthead. */
export function Callout({
  tone,
  title,
  children,
}: {
  tone: CalloutTone;
  title: string;
  children?: ReactNode;
}) {
  const wash =
    tone === "caution"
      ? "bg-cautionWash"
      : tone === "reject"
        ? "bg-rejectWash"
        : tone === "accept"
          ? "bg-acceptWash"
          : "bg-neutralWash";
  const rule =
    tone === "caution"
      ? "border-l-caution"
      : tone === "reject"
        ? "border-l-reject"
        : tone === "accept"
          ? "border-l-accept"
          : "border-l-[#D4D4D8]";

  return (
    <Section
      className={`${wash} ${rule} border-0 border-l-[3px] border-solid rounded-r-[6px] px-[18px] pt-[16px] pb-[17px] mt-[28px] mb-0`}
    >
      <Text className="text-ink text-[15px] leading-[23px] font-semibold m-0">{title}</Text>
      {children ? (
        <Text className="text-secondary text-[14px] leading-[23px] mt-[7px] mb-0">{children}</Text>
      ) : null}
    </Section>
  );
}

/** A numbered list. Only the welcome email uses it. */
export function Steps({ items }: { items: { title: string; body: string }[] }) {
  return (
    <Section className="mt-[34px] mb-0">
      {items.map((item, i) => (
        <Row key={item.title} className="border-0 border-t border-solid border-line">
          <Column className="w-[34px] align-top pt-[22px] pb-[22px]">
            <Text className="font-mono text-brandText text-[13px] leading-[26px] font-medium m-0">
              {String(i + 1).padStart(2, "0")}
            </Text>
          </Column>
          <Column className="align-top pt-[22px] pb-[22px]">
            <Text className="text-ink text-[16px] leading-[26px] font-semibold m-0">
              {item.title}
            </Text>
            <Text className="text-secondary text-[15px] leading-[25px] mt-[4px] mb-0">
              {item.body}
            </Text>
          </Column>
        </Row>
      ))}
      <Hr className="border-line m-0" />
    </Section>
  );
}
