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
//! Source of truth for the screens is the Paper file Fresh, not a screenshot in
//! a doc. See `docs/specs/0013-design-conventions.md`.

#![forbid(unsafe_code)]

pub mod artwork;
pub mod brand_marks;
pub mod chrome;
pub mod control;
pub mod icon;
pub mod menu;
pub mod presence;
pub mod tokens;

pub use control::{Emphasis, c, clear};

pub use tokens::{Color, Palette};

// Invariants of the generated token set, checked when the crate compiles rather
// than when a test runs. If a Paper export ever breaks one of these, the build
// stops — which is the right moment, because every screen downstream assumes them.
const _: () = {
    // The line token carries alpha. A silently opaque hairline is the kind of
    // defect that only shows at 2x.
    assert!(Palette::DARK.line.a < 255);
    assert!(Palette::LIGHT.line.a < 255);

    // The scales have to stay ordered, or "smaller" and "larger" stop meaning
    // anything at the call site.
    assert!(tokens::text::MICRO < tokens::text::BODY);
    assert!(tokens::text::BODY < tokens::text::DISPLAY);
    assert!(tokens::space::S1 < tokens::space::S4);
    assert!(tokens::space::S4 < tokens::space::S9);
    assert!(tokens::radius::CONTROL < tokens::radius::MODAL);
};

// A surface colour that equals the page background is invisible. `raised` and
// `bg` collide in the light palette, which is why selection uses `well` — this
// stops the next person rediscovering it in a screenshot.
const _: () = {
    assert!(
        Palette::LIGHT.well.r != Palette::LIGHT.bg.r
            || Palette::LIGHT.well.g != Palette::LIGHT.bg.g
    );
    assert!(
        Palette::DARK.well.r != Palette::DARK.bg.r || Palette::DARK.well.g != Palette::DARK.bg.g
    );
};

#[cfg(test)]
mod tests {
    use super::Color;
    use super::tokens::{Palette, fixed, font, opacity, radius};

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
        assert_eq!(fixed::SELECT.a, 255);
        // A switch knob is a physical object, white on either track, so it is
        // outside the palette too — and deliberately **not** `on_accent`, which
        // is emerald-950 in the dark theme and would have turned the knob into
        // a dark disc on a `#3A3A40` OFF track the moment the accent moved.
        //
        // The knob has never had a luminance step against either track (white
        // on `#D4D4D8` is 1.48:1), which is true of every platform switch: the
        // disc is read from its shadow and its position. `control::toggle` now
        // draws that shadow, which it did not before.
        assert_eq!(fixed::KNOB, Color::rgba(255, 255, 255, 255));
    }

    /// WCAG 2.1 relative luminance.
    fn luminance(c: Color) -> f64 {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
    }

    /// WCAG 2.1 contrast ratio between two opaque colours.
    fn contrast(a: Color, b: Color) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// **The accent has to be legible doing both of its jobs, in both themes.**
    ///
    /// This replaces an assertion that pinned `ON_ACCENT` to white. Pinning the
    /// value said nothing about whether the pairing worked — and it did not:
    /// white on a bright accent is 1.9:1. Asserting the *relationship* is what
    /// makes the next accent change safe, and it is the check that would have
    /// caught the old blue, whose 11px label sat at 3.95:1 on the dark ground.
    ///
    /// 4.5 is the AA threshold for text under 18pt, which every one of these is.
    #[test]
    fn the_accent_is_legible_as_text_and_as_a_fill() {
        for (name, p) in [("dark", Palette::DARK), ("light", Palette::LIGHT)] {
            let as_text = contrast(p.accent, p.bg);
            assert!(
                as_text >= 4.5,
                "{name}: the accent is a label on the page ground, {as_text:.2}:1"
            );
            let on_fill = contrast(p.on_accent, p.accent);
            assert!(
                on_fill >= 4.5,
                "{name}: on_accent is text sitting on the accent fill, {on_fill:.2}:1"
            );
        }
    }

    // Ordering and alpha are asserted at compile time above. This pins the exact
    // value, which the generator could get wrong without breaking an inequality.
    #[test]
    fn alpha_survives_generation() {
        assert_eq!(Palette::DARK.line.a, 0x14);
    }

    #[test]
    fn pill_radius_is_a_full_round() {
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
