//! The seed themes: what a document's `@theme` holds before anyone edits it.
//!
//! Split from `document.rs` at the 800-line cap when the shadow scales
//! landed. Two tables, two moments: [`NEW_FILE_TOKENS`] seeds a brand-new
//! file the moment its first frame needs a theme, and [`TOKENS`] seeds the
//! D-16 demo document. Both are the document's own variables, never
//! `crates/ui/tokens.css`: artwork does not follow the app theme, and a
//! document whose colours came from our UI would be a different document on
//! a different build of the editor.

use doc::theme::Namespace;

/// The document's own variables.
///
/// Not `crates/ui/tokens.css`: that is the editor's chrome, and artwork does
/// not follow the app theme. A real file carries its own `@theme`, so the seed
/// does too, and a document whose colours came from our UI would be a
/// different document on a different build of the editor.
///
/// **Paired by mode rather than by suffix.** `--color-page` is white and the
/// page carries `dark:bg-ink` for the other mode, because `0004-tailwind-subset.md`
/// fixes mode as the `dark:` variant. The `-lt` suffix in `crates/ui/tokens.css`
/// is our chrome's convention and belongs to the editor, not to documents.
/// What a brand-new file's `@theme` holds.
///
/// **Deliberately four tokens, not forty.** A new document should be able to
/// draw something the moment it exists, and nothing more: a page to put frames
/// on, ink to write with, a line to separate things, and a muted grey. The
/// rest is the designer's to add, and a file pre-filled with a palette nobody
/// chose is a file that starts by arguing with them.
pub(crate) const NEW_FILE_TOKENS: &[(Namespace, &str, &str)] = &[
    (Namespace::Color, "page", "#FFFFFF"),
    (Namespace::Color, "ink", "#18181B"),
    (Namespace::Color, "line", "#E4E4E7"),
    (Namespace::Color, "muted", "#A1A1AA"),
    // The type scale, Tailwind's own numbers. Without these every `text-*`
    // and `font-*` class is rejected by the subset (a theme resolves them or
    // nothing does), and the canvas drew all text at 16/regular.
    (Namespace::Text, "xs", "12px"),
    (Namespace::Text, "sm", "14px"),
    (Namespace::Text, "base", "16px"),
    (Namespace::Text, "lg", "18px"),
    (Namespace::Text, "xl", "20px"),
    (Namespace::Text, "2xl", "24px"),
    (Namespace::Text, "3xl", "30px"),
    (Namespace::Text, "4xl", "36px"),
    // The leading and tracking scales, Tailwind v4's own values. Multiplier
    // leadings resolve against the size they sit beside, exactly as the CSS
    // custom properties do; the tracking tokens are em-based for the same
    // reason. Without these every leading-* and tracking-* token class is
    // rejected by the subset, like text-* before the type scale landed.
    (Namespace::Leading, "tight", "1.25"),
    (Namespace::Leading, "snug", "1.375"),
    (Namespace::Leading, "normal", "1.5"),
    (Namespace::Leading, "relaxed", "1.625"),
    (Namespace::Leading, "loose", "2"),
    (Namespace::Tracking, "tighter", "-0.05em"),
    (Namespace::Tracking, "tight", "-0.025em"),
    (Namespace::Tracking, "normal", "0em"),
    (Namespace::Tracking, "wide", "0.025em"),
    (Namespace::Tracking, "wider", "0.05em"),
    (Namespace::Tracking, "widest", "0.1em"),
    (Namespace::FontWeight, "normal", "400"),
    (Namespace::FontWeight, "medium", "500"),
    (Namespace::FontWeight, "semibold", "600"),
    (Namespace::FontWeight, "bold", "700"),
    (Namespace::Font, "sans", "\"Inter\""),
    (Namespace::Font, "mono", "\"JetBrains Mono\""),
    // The radius scale, for the same reason as the type scale: a `rounded-md`
    // in a fresh file resolves through the theme or not at all.
    (Namespace::Radius, "xs", "2px"),
    (Namespace::Radius, "sm", "4px"),
    (Namespace::Radius, "md", "6px"),
    (Namespace::Radius, "lg", "8px"),
    (Namespace::Radius, "xl", "12px"),
    (Namespace::Radius, "2xl", "16px"),
    (Namespace::Radius, "3xl", "24px"),
    // The shadow scale, Tailwind v4's own values. Without these every
    // `shadow-*` and `inset-shadow-*` token class is rejected by the subset,
    // exactly as `rounded-*` was before the radius scale above landed.
    (Namespace::Shadow, "2xs", "0 1px rgb(0 0 0 / 0.05)"),
    (Namespace::Shadow, "xs", "0 1px 2px 0 rgb(0 0 0 / 0.05)"),
    (
        Namespace::Shadow,
        "sm",
        "0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "md",
        "0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "lg",
        "0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "xl",
        "0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "2xl",
        "0 25px 50px -12px rgb(0 0 0 / 0.25)",
    ),
    (
        Namespace::InsetShadow,
        "2xs",
        "inset 0 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "xs",
        "inset 0 1px 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "sm",
        "inset 0 2px 4px rgb(0 0 0 / 0.05)",
    ),
    // The blur scale, Tailwind v4's own values, shared by `blur-*` and
    // `backdrop-blur-*` exactly as `--blur-*` is in Tailwind itself. Without
    // these every token blur class is rejected by the subset, the same gap
    // the shadow scale above closed for `shadow-*`.
    (Namespace::Blur, "xs", "4px"),
    (Namespace::Blur, "sm", "8px"),
    (Namespace::Blur, "md", "12px"),
    (Namespace::Blur, "lg", "16px"),
    (Namespace::Blur, "xl", "24px"),
    (Namespace::Blur, "2xl", "40px"),
    (Namespace::Blur, "3xl", "64px"),
];

pub(crate) const TOKENS: &[(Namespace, &str, &str)] = &[
    (Namespace::Color, "page", "#FFFFFF"),
    (Namespace::Color, "panel", "#F4F4F5"),
    (Namespace::Color, "line", "#E4E4E7"),
    (Namespace::Color, "ink", "#18181B"),
    (Namespace::Color, "muted", "#A1A1AA"),
    (Namespace::Color, "brand", "#2563EB"),
    // The dark mode of the same design. One file, two modes, which is the
    // whole argument for variables over two files that drift.
    (Namespace::Color, "page-dark", "#111113"),
    (Namespace::Color, "panel-dark", "#1C1C1F"),
    (Namespace::Color, "line-dark", "#2A2A2F"),
    (Namespace::Color, "ink-dark", "#F4F4F5"),
    (Namespace::Color, "muted-dark", "#71717A"),
    (Namespace::Color, "brand-dark", "#3B82F6"),
    (Namespace::Spacing, "0", "0px"),
    (Namespace::Spacing, "1", "4px"),
    (Namespace::Spacing, "2", "8px"),
    (Namespace::Spacing, "3", "12px"),
    (Namespace::Spacing, "4", "16px"),
    (Namespace::Spacing, "5", "20px"),
    (Namespace::Spacing, "6", "24px"),
    (Namespace::Spacing, "8", "32px"),
    (Namespace::Spacing, "10", "40px"),
    (Namespace::Spacing, "12", "48px"),
    (Namespace::Spacing, "16", "64px"),
    (Namespace::Spacing, "20", "80px"),
    (Namespace::Spacing, "24", "96px"),
    // The radius scale, Tailwind's own numbers. Without these every
    // `rounded-*` token class is rejected by the subset, exactly as `text-*`
    // was before the type scale above landed.
    (Namespace::Radius, "xs", "2px"),
    (Namespace::Radius, "sm", "4px"),
    (Namespace::Radius, "md", "6px"),
    (Namespace::Radius, "lg", "8px"),
    (Namespace::Radius, "xl", "12px"),
    (Namespace::Radius, "2xl", "16px"),
    (Namespace::Radius, "3xl", "24px"),
    // The type scale, Tailwind's own numbers. Without these every `text-*`
    // and `font-*` class is rejected by the subset (a theme resolves them or
    // nothing does), and the canvas drew all text at 16/regular.
    (Namespace::Text, "xs", "12px"),
    (Namespace::Text, "sm", "14px"),
    (Namespace::Text, "base", "16px"),
    (Namespace::Text, "lg", "18px"),
    (Namespace::Text, "xl", "20px"),
    (Namespace::Text, "2xl", "24px"),
    (Namespace::Text, "3xl", "30px"),
    (Namespace::Text, "4xl", "36px"),
    // The leading and tracking scales, Tailwind v4's own values. Multiplier
    // leadings resolve against the size they sit beside, exactly as the CSS
    // custom properties do; the tracking tokens are em-based for the same
    // reason. Without these every leading-* and tracking-* token class is
    // rejected by the subset, like text-* before the type scale landed.
    (Namespace::Leading, "tight", "1.25"),
    (Namespace::Leading, "snug", "1.375"),
    (Namespace::Leading, "normal", "1.5"),
    (Namespace::Leading, "relaxed", "1.625"),
    (Namespace::Leading, "loose", "2"),
    (Namespace::Tracking, "tighter", "-0.05em"),
    (Namespace::Tracking, "tight", "-0.025em"),
    (Namespace::Tracking, "normal", "0em"),
    (Namespace::Tracking, "wide", "0.025em"),
    (Namespace::Tracking, "wider", "0.05em"),
    (Namespace::Tracking, "widest", "0.1em"),
    (Namespace::FontWeight, "normal", "400"),
    (Namespace::FontWeight, "medium", "500"),
    (Namespace::FontWeight, "semibold", "600"),
    (Namespace::FontWeight, "bold", "700"),
    (Namespace::Font, "sans", "\"Inter\""),
    (Namespace::Font, "mono", "\"JetBrains Mono\""),
    // The shadow scale, Tailwind v4's own values. Without these every
    // `shadow-*` and `inset-shadow-*` token class is rejected by the subset,
    // exactly as `rounded-*` was before the radius scale above landed.
    (Namespace::Shadow, "2xs", "0 1px rgb(0 0 0 / 0.05)"),
    (Namespace::Shadow, "xs", "0 1px 2px 0 rgb(0 0 0 / 0.05)"),
    (
        Namespace::Shadow,
        "sm",
        "0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "md",
        "0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "lg",
        "0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "xl",
        "0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "2xl",
        "0 25px 50px -12px rgb(0 0 0 / 0.25)",
    ),
    (
        Namespace::InsetShadow,
        "2xs",
        "inset 0 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "xs",
        "inset 0 1px 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "sm",
        "inset 0 2px 4px rgb(0 0 0 / 0.05)",
    ),
    // The blur scale, Tailwind v4's own values, shared by `blur-*` and
    // `backdrop-blur-*` exactly as `--blur-*` is in Tailwind itself. Without
    // these every token blur class is rejected by the subset, the same gap
    // the shadow scale above closed for `shadow-*`.
    (Namespace::Blur, "xs", "4px"),
    (Namespace::Blur, "sm", "8px"),
    (Namespace::Blur, "md", "12px"),
    (Namespace::Blur, "lg", "16px"),
    (Namespace::Blur, "xl", "24px"),
    (Namespace::Blur, "2xl", "40px"),
    (Namespace::Blur, "3xl", "64px"),
];
