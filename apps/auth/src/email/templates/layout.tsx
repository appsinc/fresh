/**
 * The shell every email is built in, so a fifth template is a component rather
 * than a copy-paste (D-051).
 *
 * Deliberately plain. Transactional mail is read in a hundred clients that
 * each support a different decade of HTML, so this uses tables-era layout
 * primitives from React Email and inline styles, and nothing clever.
 */

import {
  Body,
  Container,
  Head,
  Hr,
  Html,
  Preview,
  Section,
  Text,
} from "@react-email/components";
import type { ReactNode } from "react";

/** Pulled from the design file's token set, as literals: email has no CSS variables. */
export const ink = {
  bg: "#FFFFFF",
  panel: "#F7F7F8",
  text: "#111113",
  faint: "#6B6B75",
  line: "#E4E4E8",
  accent: "#0B74E5",
  onAccent: "#FFFFFF",
} as const;

const font =
  '-apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, Helvetica, Arial, sans-serif';

export function Layout({ preview, children }: { preview: string; children: ReactNode }) {
  return (
    <Html lang="en">
      <Head />
      {/* The line shown in the inbox list before anything is opened. */}
      <Preview>{preview}</Preview>
      <Body style={{ backgroundColor: ink.panel, fontFamily: font, margin: 0, padding: "24px 0" }}>
        <Container
          style={{
            backgroundColor: ink.bg,
            border: `1px solid ${ink.line}`,
            borderRadius: "10px",
            margin: "0 auto",
            maxWidth: "520px",
            padding: "32px",
          }}
        >
          <Text style={{ color: ink.text, fontSize: "15px", fontWeight: 600, margin: "0 0 24px" }}>
            CANVAS
          </Text>
          {children}
          <Hr style={{ borderColor: ink.line, margin: "28px 0 16px" }} />
          <Section>
            <Text style={{ color: ink.faint, fontSize: "12px", lineHeight: "18px", margin: 0 }}>
              If you were not expecting this email you can ignore it safely.
            </Text>
          </Section>
        </Container>
      </Body>
    </Html>
  );
}

export function Heading({ children }: { children: ReactNode }) {
  return (
    <Text style={{ color: ink.text, fontSize: "22px", fontWeight: 600, lineHeight: "30px", margin: "0 0 12px" }}>
      {children}
    </Text>
  );
}

export function Paragraph({ children }: { children: ReactNode }) {
  return (
    <Text style={{ color: ink.text, fontSize: "14px", lineHeight: "22px", margin: "0 0 16px" }}>
      {children}
    </Text>
  );
}

export function Muted({ children }: { children: ReactNode }) {
  return (
    <Text style={{ color: ink.faint, fontSize: "13px", lineHeight: "20px", margin: "0 0 8px" }}>
      {children}
    </Text>
  );
}

export function Action({ href, label }: { href: string; label: string }) {
  return (
    <Section style={{ margin: "8px 0 20px" }}>
      <a
        href={href}
        style={{
          backgroundColor: ink.accent,
          borderRadius: "7px",
          color: ink.onAccent,
          display: "inline-block",
          fontSize: "14px",
          fontWeight: 500,
          padding: "11px 18px",
          textDecoration: "none",
        }}
      >
        {label}
      </a>
    </Section>
  );
}

/**
 * The same link, spelled out.
 *
 * Button markup is the first thing a strict mail client strips, and a user who
 * cannot see the button has no other way to continue.
 */
export function Fallback({ href }: { href: string }) {
  return (
    <Muted>
      Or paste this into your browser:
      <br />
      <span style={{ color: ink.accent, wordBreak: "break-all" }}>{href}</span>
    </Muted>
  );
}
