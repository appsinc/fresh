//! Design tokens. **Generated — do not edit.**
//!
//! Source: `crates/ui/tokens.css`, exported from the Paper file Fresh with
//! `get_tokens(format: "tailwind")`. Regenerate with `cargo xtask tokens`.
//!
//! Tailwind v4 `@theme` is our variable system (D-032), so this file and the
//! document format share one set of names.

/// 8-bit RGBA. Deliberately not a `rune` type: tokens are data, and keeping them
/// free of the framework means `crates/canvas` could use them without breaking
/// D-006.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Linear `f32` components in 0.0..=1.0, the shape most render APIs want.
    #[must_use]
    pub const fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

/// Colours that differ between themes. One field, resolved once.
///
/// Callers take a `Palette` and never choose between a dark and a light
/// constant — that choice is what lets a surface miss a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub accent: Color,
    pub accept: Color,
    pub agent: Color,
    pub bg: Color,
    pub canvas: Color,
    pub caution: Color,
    pub line: Color,
    pub line_strong: Color,
    pub on_accent: Color,
    pub panel: Color,
    pub raised: Color,
    pub reject: Color,
    pub shadow: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub well: Color,
}

impl Palette {
    pub const DARK: Self = Self {
        accent: Color::rgba(236, 237, 238, 255),
        accept: Color::rgba(23, 201, 100, 255),
        agent: Color::rgba(168, 85, 247, 255),
        bg: Color::rgba(20, 20, 22, 255),
        canvas: Color::rgba(13, 13, 14, 255),
        caution: Color::rgba(245, 165, 36, 255),
        line: Color::rgba(255, 255, 255, 20),
        line_strong: Color::rgba(58, 58, 64, 255),
        on_accent: Color::rgba(20, 20, 22, 255),
        panel: Color::rgba(28, 28, 31, 255),
        raised: Color::rgba(46, 46, 51, 255),
        reject: Color::rgba(194, 14, 77, 255),
        shadow: Color::rgba(0, 0, 0, 102),
        text: Color::rgba(236, 237, 238, 255),
        text_dim: Color::rgba(161, 161, 170, 255),
        text_faint: Color::rgba(113, 113, 122, 255),
        well: Color::rgba(38, 38, 41, 255),
    };

    pub const LIGHT: Self = Self {
        accent: Color::rgba(17, 24, 28, 255),
        accept: Color::rgba(14, 121, 60, 255),
        agent: Color::rgba(126, 34, 206, 255),
        bg: Color::rgba(255, 255, 255, 255),
        canvas: Color::rgba(228, 228, 230, 255),
        caution: Color::rgba(147, 99, 22, 255),
        line: Color::rgba(17, 17, 17, 24),
        line_strong: Color::rgba(212, 212, 216, 255),
        on_accent: Color::rgba(255, 255, 255, 255),
        panel: Color::rgba(250, 250, 250, 255),
        raised: Color::rgba(255, 255, 255, 255),
        reject: Color::rgba(163, 9, 61, 255),
        shadow: Color::rgba(17, 24, 28, 36),
        text: Color::rgba(17, 24, 28, 255),
        text_dim: Color::rgba(82, 82, 91, 255),
        text_faint: Color::rgba(142, 142, 150, 255),
        well: Color::rgba(241, 241, 243, 255),
    };

    /// The only way to get a palette. `dark` comes from the app's theme state,
    /// never from a `cfg` or a guess.
    #[must_use]
    pub const fn new(dark: bool) -> Self {
        if dark { Self::DARK } else { Self::LIGHT }
    }
}

/// Colours that are the same in both themes.
///
/// Presence colours are deliberately here: a collaborator's colour is their
/// identity, not chrome, so it must not flip with the theme.
pub mod fixed {
    use super::Color;
    pub const ACCENT_BRIGHT: Color = Color::rgba(255, 255, 255, 255);
    pub const ACCENT_DIM: Color = Color::rgba(255, 255, 255, 31);
    pub const ACCENT_WASH: Color = Color::rgba(17, 24, 28, 20);
    pub const ACCEPT_BRIGHT: Color = Color::rgba(69, 212, 131, 255);
    pub const ACCEPT_DIM: Color = Color::rgba(5, 46, 22, 255);
    pub const AGENT_DIM: Color = Color::rgba(46, 16, 101, 255);
    pub const CAUTION_DIM: Color = Color::rgba(69, 26, 3, 255);
    pub const KNOB: Color = Color::rgba(255, 255, 255, 255);
    pub const REJECT_BRIGHT: Color = Color::rgba(245, 65, 128, 255);
    pub const REJECT_DIM: Color = Color::rgba(76, 5, 25, 255);
    pub const SELECT: Color = Color::rgba(13, 153, 255, 255);
}

/// Type scale, in points.
pub mod text {
    pub const BODY: f32 = 13.0;
    pub const DISPLAY: f32 = 32.0;
    pub const HEADING: f32 = 16.0;
    pub const LABEL: f32 = 11.0;
    pub const MICRO: f32 = 10.0;
    pub const TITLE: f32 = 20.0;
    pub const UI: f32 = 13.0;
}

/// Line heights, in points.
pub mod leading {
    pub const DISPLAY: f32 = 38.0;
    pub const HEADING: f32 = 22.0;
    pub const LABEL: f32 = 15.0;
    pub const MICRO: f32 = 13.0;
    pub const TITLE: f32 = 27.0;
    pub const UI: f32 = 17.0;
}

/// The spacing scale.
pub mod space {
    pub const S1: f32 = 2.0;
    pub const S2: f32 = 4.0;
    pub const S3: f32 = 6.0;
    pub const S4: f32 = 8.0;
    pub const S5: f32 = 12.0;
    pub const S6: f32 = 16.0;
    pub const S7: f32 = 20.0;
    pub const S8: f32 = 24.0;
    pub const S9: f32 = 32.0;
}

/// Corner radii.
pub mod radius {
    pub const CARD: f32 = 8.0;
    pub const CONTROL: f32 = 4.0;
    pub const MODAL: f32 = 14.0;
    pub const PANEL: f32 = 10.0;
    pub const PILL: f32 = 999.0;
}

/// Fixed chrome widths and heights.
pub mod container {
    pub const INSPECTOR: f32 = 264.0;
    pub const RAIL: f32 = 240.0;
    /// What the rail's docked foot needs, in points: the invite card, the
    /// account row and the footer link, plus the rail's own bottom padding.
    ///
    /// **This is a window constraint, not decoration.** The account block is
    /// how a person signs out and reaches Settings, so it is the one part of
    /// the rail that may never be scrolled or clipped away. The window's
    /// minimum height is built from it, which is why it is a number here
    /// rather than a shape that falls out of layout.
    pub const RAIL_DOCK: f32 = 210.0;
    pub const TOOLRAIL: f32 = 48.0;
    pub const TOPBAR: f32 = 48.0;
}

/// Design breakpoints.
pub mod breakpoint {
    pub const LG: f32 = 1440.0;
    pub const MD: f32 = 768.0;
    pub const SM: f32 = 390.0;
}

/// Letter spacing, in em.
pub mod tracking {
    pub const CAPS: f32 = 0.06;
    pub const TIGHT: f32 = -0.01;
}

/// Opacity levels, 0.0 to 1.0.
pub mod opacity {
    pub const DISABLED: f32 = 0.4;
    pub const MUTED: f32 = 0.6;
}

/// Font weights.
pub mod weight {
    pub const MEDIUM: u16 = 500;
    pub const REGULAR: u16 = 400;
    pub const SEMIBOLD: u16 = 600;
}

/// Font families.
pub mod font {
    pub const MONO: &str = "JetBrains Mono";
    pub const UI: &str = "Inter";
}
