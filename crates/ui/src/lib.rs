//! Rune components: the editor chrome and the design-system primitives behind it.
//!
//! Draws only. App logic belongs in `client` — a component reaching for state is
//! a bug.
//!
//! Tailwind never appears in the editor UI (D-022): it is the serialisation, not
//! the interface. The Design panel matches Figma 1:1 — designers read `16`, not
//! `p-4`.
//!
//! Every surface exists in dark and light, and both come from one [`tokens`]
//! palette rather than two constants a caller picks between. `cargo xtask check`
//! fails on a literal colour in this crate for exactly that reason.
//!
//! All icons come from IconMCP, one icon per meaning — never hand-drawn, never
//! another library, never emoji.
//!
//! Source of truth for the screens is the Paper file CANVAS, not a screenshot in
//! a doc. See `docs/specs/0013-design-conventions.md`.

#![forbid(unsafe_code)]

pub mod tokens;

pub use tokens::{Color, Palette};

#[cfg(test)]
mod tests {
    use super::Color;
    use super::tokens::{Palette, fixed, font, opacity, radius, space, text};

    // The whole point of the pairing: one call site, two themes. If these were
    // ever equal, a theme switch would be invisible until a screenshot looked
    // wrong.
    #[test]
    fn the_two_themes_actually_differ() {
        let dark = Palette::new(true);
        let light = Palette::new(false);
        assert_ne!(dark.bg, light.bg);
        assert_ne!(dark.text, light.text);
        assert_ne!(dark.panel, light.panel);
    }

    #[test]
    fn new_resolves_the_right_palette() {
        assert_eq!(Palette::new(true), Palette::DARK);
        assert_eq!(Palette::new(false), Palette::LIGHT);
    }

    // Presence colours are identity, not chrome (D-031), so they sit outside the
    // palette and cannot flip with the theme.
    #[test]
    fn fixed_colours_are_outside_the_palette() {
        assert_eq!(fixed::ON_ACCENT, Color::rgba(255, 255, 255, 255));
        assert_eq!(fixed::SELECT.a, 255);
    }

    // The line token carries alpha, and it must survive the generator. A
    // silently opaque hairline is the kind of defect that only shows at 2x.
    #[test]
    fn alpha_survives_generation() {
        assert_eq!(Palette::DARK.line.a, 0x14);
        assert!(Palette::LIGHT.line.a < 255);
    }

    #[test]
    fn scales_are_ordered_and_sane() {
        assert!(text::MICRO < text::BODY && text::BODY < text::DISPLAY);
        assert!(space::S1 < space::S4 && space::S4 < space::S9);
        assert!(radius::CONTROL < radius::MODAL);
        assert_eq!(radius::PILL, 999.0);
    }

    #[test]
    fn percentages_become_fractions() {
        assert!((opacity::DISABLED - 0.4).abs() < f32::EPSILON);
        assert!((opacity::MUTED - 0.6).abs() < f32::EPSILON);
    }

    #[test]
    fn fonts_match_the_design_system() {
        assert_eq!(font::UI, "Inter");
        assert_eq!(font::MONO, "JetBrains Mono");
    }

    #[test]
    fn to_f32_is_normalised() {
        assert_eq!(Color::rgba(255, 0, 0, 255).to_f32(), [1.0, 0.0, 0.0, 1.0]);
    }
}
