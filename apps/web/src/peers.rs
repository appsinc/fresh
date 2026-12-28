//! Drawing the people in the file — **D-47**.
//!
//! The design is `apps/desktop/src/screens/collab.rs`, which belongs to
//! another track and lives in a binary, so it can be read and not imported.
//! Everything below is therefore redrawn from the same `crates/ui` parts
//! rather than approximated: the `SELECT` glyph at 16, a 16-high tag with
//! `radius 4` and `space::S3` of padding, label text in `#1A1208`, and a
//! 24-square avatar at `radius 12`.
//!
//! # The palette does not flip with the theme
//!
//! A collaborator's colour is their identity, not chrome
//! (`0013-design-conventions.md`), so these are literal and the light pass
//! leaves them alone.

use rune::{El, col, icon, row, text};
use sync::Present;
use ui::c;
use ui::control::{label_style, ui_style};
use ui::tokens::{Color, Palette, space};

/// Text on a presence fill. White on `#FF8A3D` fails contrast.
const INK: Color = Color::rgba(0x1A, 0x12, 0x08, 255);

/// The presence palette.
///
/// `0013-design-collaboration.md` defines **two** collaborator colours, Mira
/// and Theo, and a room has more people than that. The three additions were
/// chosen by measuring hue and lightness against every reserved token rather
/// than by eye, because "looks different enough" is how two people end up the
/// same colour on somebody else's monitor.
///
/// | | hue | nearest reserved |
/// |---|---|---|
/// | `#FF8A3D` Mira | 24° | caution 37° — **documented and shipped**; caution is status chrome and never appears on canvas |
/// | `#9BE15D` lime | 92° | pin 42°, 50° clear |
/// | `#00C2D1` Theo | 184° | select 205°, 21° clear |
/// | `#7C8CFF` periwinkle | 233° | select 205°, 28° clear |
/// | `#E862C8` magenta | 314° | reject 339°, 25° apart and 24 points lighter |
///
/// **Five, not six.** A sixth was tried and dropped: every remaining hue sat
/// on a reserved token — a sand `#FFD166` is *hue-identical* to the comment
/// pin `#FFC53D`, and an aqua `#5EEAD4` lands 13° from Theo, which is the one
/// collision that matters most because both are presence. Shipping a sixth
/// colour that collides is worse than wrapping at five.
pub(crate) const PALETTE: [Color; 5] = [
    Color::rgba(0xFF, 0x8A, 0x3D, 255),
    Color::rgba(0x9B, 0xE1, 0x5D, 255),
    Color::rgba(0x00, 0xC2, 0xD1, 255),
    Color::rgba(0x7C, 0x8C, 0xFF, 255),
    Color::rgba(0xE8, 0x62, 0xC8, 255),
];

/// A peer's colour.
///
/// Derived from the actor the room assigned, so every editor agrees about who
/// is orange without a message being spent on it.
#[must_use]
pub(crate) fn colour(peer: &Present) -> Color {
    PALETTE[peer.colour(PALETTE.len())]
}

/// The initials on an avatar.
///
/// First letters of the first two words, so "Mira Okonkwo" is `MO` and a
/// single-word name is its first letter. Upper-cased, because an avatar is
/// 24px and a lowercase glyph reads as a different person's.
#[must_use]
pub(crate) fn initials(name: &str) -> String {
    let mut out: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    out.make_ascii_uppercase();
    if out.is_empty() {
        // Rather than an empty circle, which reads as a rendering bug.
        out.push('?');
    }
    out
}

/// One cursor: the pointer glyph, with the name under it.
///
/// Matching D-47 exactly — `SELECT` at 16 in the peer's colour, then a 16-high
/// tag with `radius 4`, `space::S3` of padding and `INK` label text.
#[must_use]
pub(crate) fn cursor(key: &str, name: &str, tint: Color) -> El {
    col()
        .key(key)
        .gap(1.0)
        .child(icon(&ui::icon::SELECT, 16.0).color(c(tint)))
        .child(
            row()
                .key("tag")
                .center()
                .h(16.0)
                .px(space::S3)
                .radius(4.0)
                .fill(c(tint))
                .child(text(name).font(label_style()).color(c(INK))),
        )
}

/// One avatar in the stack.
#[must_use]
pub(crate) fn avatar(key: &str, name: &str, tint: Color) -> El {
    row()
        .key(key)
        .center()
        .size(24.0, 24.0)
        .radius(12.0)
        .fill(c(tint))
        .child(text(initials(name)).font(label_style()).color(c(INK)))
}

/// The avatar stack, in join order.
///
/// Ordered by actor so it does not reshuffle itself every time somebody moves
/// a pointer — which is the kind of motion a person reads as something having
/// happened.
#[must_use]
pub(crate) fn stack<'a>(peers: impl Iterator<Item = &'a Present>) -> El {
    let mut strip = row().key("avatars").gap(space::S2).center_y();
    for peer in peers {
        strip = strip.child(avatar(
            &format!("av-{}", peer.actor),
            &peer.name,
            colour(peer),
        ));
    }
    strip
}

/// How many people are in the file, counting this one.
///
/// "1 editing" when you are alone is correct and worth saying: it is the
/// difference between a tool that knows nobody else is here and one whose
/// presence is broken.
#[must_use]
pub(crate) fn editing_label(peers: usize) -> String {
    match peers + 1 {
        1 => "1 editing".to_owned(),
        n => format!("{n} editing"),
    }
}

/// The caption's own label for the local editor, so a screenshot says which
/// tab it is.
#[must_use]
pub(crate) fn you(name: &str, p: Palette) -> El {
    row()
        .key("you")
        .center_y()
        .gap(space::S2)
        // Your own colour is always the accent, never a presence hue
        // (`0013-design-collaboration.md`), so you are findable in your own
        // window regardless of who else is here.
        .child(avatar("you-av", name, p.accent))
        .child(text(name).font(ui_style()).color(c(p.text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_the_first_two_words() {
        assert_eq!(initials("Mira Okonkwo"), "MO");
        assert_eq!(initials("Theo"), "T");
        assert_eq!(initials("ada b c"), "AB");
    }

    #[test]
    fn initials_are_upper_cased() {
        assert_eq!(
            initials("mira"),
            "M",
            "a lowercase glyph reads as someone else"
        );
    }

    #[test]
    fn a_nameless_peer_still_gets_a_glyph() {
        assert_eq!(initials(""), "?", "an empty circle reads as a bug");
        assert_eq!(initials("   "), "?");
    }

    /// Two editors must agree about who is orange without negotiating it.
    #[test]
    fn colour_follows_the_actor() {
        let peer = |actor| Present {
            actor,
            name: "x".to_owned(),
            cursor: None,
            following: None,
            last_seen: 0.0,
        };
        assert_eq!(colour(&peer(1)), PALETTE[0]);
        assert_eq!(colour(&peer(2)), PALETTE[1]);
        assert_eq!(
            colour(&peer(1 + PALETTE.len() as u32)),
            PALETTE[0],
            "and it wraps rather than panicking"
        );
    }

    /// Every colour **this file added** must be far enough from every reserved
    /// token that nobody mistakes a collaborator for a status.
    ///
    /// Scoped to the additions on purpose. The two documented colours are not
    /// ours to move — they are shipped across D-47 to D-51 and belong to the
    /// design track — and one of them does not pass this bar: see
    /// [`the_shipped_colours_are_exactly_as_specified`] below.
    #[test]
    fn the_colours_this_file_added_clear_the_reserved_tokens() {
        // Hue in degrees and lightness in percent, from the colour itself so
        // this fails if someone edits a constant.
        fn hsl(col: Color) -> (f32, f32) {
            let [r, g, b] = [
                f32::from(col.r) / 255.0,
                f32::from(col.g) / 255.0,
                f32::from(col.b) / 255.0,
            ];
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            let h = if d == 0.0 {
                0.0
            } else if max == r {
                60.0 * (((g - b) / d) % 6.0)
            } else if max == g {
                60.0 * ((b - r) / d + 2.0)
            } else {
                60.0 * ((r - g) / d + 4.0)
            };
            ((h + 360.0) % 360.0, (max + min) / 2.0 * 100.0)
        }
        fn apart(a: Color, b: Color) -> (f32, f32) {
            let ((ha, la), (hb, lb)) = (hsl(a), hsl(b));
            let dh = (ha - hb).abs();
            (dh.min(360.0 - dh), (la - lb).abs())
        }

        // On-canvas tokens. `caution` is status chrome and never shares a
        // surface with a cursor, which is why the shipped Mira orange is
        // allowed to sit 13 degrees from it.
        let reserved = [
            // `select`, not `accent`. This entry held `#006FEE` — the accent as
            // it was two changes ago — and went stale twice without failing:
            // once when D-084 moved the accent to emerald, again when D-091
            // made it ink. A neutral has no hue for this test to measure, so
            // the right reserved blue is the one that is actually on the canvas
            // beside a cursor: the selection ring.
            ("select", Color::rgba(13, 153, 255, 255)),
            ("agent", Color::rgba(168, 85, 247, 255)),
            ("accept", Color::rgba(23, 201, 100, 255)),
            ("reject", Color::rgba(194, 14, 77, 255)),
            ("pin", Color::rgba(0xFF, 0xC5, 0x3D, 255)),
        ];

        // Slots 1, 3 and 4 — lime, periwinkle and magenta — are the ones
        // chosen here.
        for i in [1usize, 3, 4] {
            for (name, theirs) in reserved {
                let (dh, dl) = apart(PALETTE[i], theirs);
                assert!(
                    dh >= 20.0 || dl >= 20.0,
                    "presence slot {i} is {dh:.0} degrees and {dl:.0} points from {name}"
                );
            }
        }
    }

    /// The two documented colours are reproduced exactly, so a drift from
    /// `0013-design-collaboration.md` fails here rather than in a screenshot
    /// somebody compares by eye.
    #[test]
    fn the_shipped_colours_are_exactly_as_specified() {
        assert_eq!(PALETTE[0], Color::rgba(0xFF, 0x8A, 0x3D, 255), "Mira");
        assert_eq!(PALETTE[2], Color::rgba(0x00, 0xC2, 0xD1, 255), "Theo");
    }

    /// **A finding, pinned so it is not lost.**
    ///
    /// Mira's `#FF8A3D` sits 18 degrees from the comment pin `#FFC53D` at the
    /// same lightness, and **both are drawn on the canvas** — a cursor and a
    /// pin, side by side, in nearly the same orange.
    ///
    /// `0013-design-collaboration.md` reasoned about the pin against
    /// `--color-caution` and concluded they never share a surface. It did not
    /// consider the pin against a collaborator colour, which does.
    ///
    /// Nothing collides *today*: comment pins are D-49 and D-50 and no code
    /// draws one yet. This test exists so that the day somebody does, they
    /// find this rather than a bug report about two orange things. Moving
    /// Mira is the design track's call, not this file's.
    #[test]
    fn the_pin_and_the_first_collaborator_are_a_known_near_collision() {
        fn hsl(col: Color) -> (f32, f32) {
            let [r, g, b] = [
                f32::from(col.r) / 255.0,
                f32::from(col.g) / 255.0,
                f32::from(col.b) / 255.0,
            ];
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            let h = if d == 0.0 {
                0.0
            } else if max == r {
                60.0 * (((g - b) / d) % 6.0)
            } else if max == g {
                60.0 * ((b - r) / d + 2.0)
            } else {
                60.0 * ((r - g) / d + 4.0)
            };
            ((h + 360.0) % 360.0, (max + min) / 2.0 * 100.0)
        }
        let (mira, _) = hsl(PALETTE[0]);
        let (pin, _) = hsl(Color::rgba(0xFF, 0xC5, 0x3D, 255));
        let apart = (mira - pin).abs();
        assert!(
            apart < 20.0,
            "if this now passes, the palette moved and this note should go: {apart:.0} degrees"
        );
    }

    /// And from each other, which is the collision that matters most.
    #[test]
    fn the_palette_is_distinguishable_from_itself() {
        for (i, a) in PALETTE.iter().enumerate() {
            for (j, b) in PALETTE.iter().enumerate().skip(i + 1) {
                assert_ne!(a, b, "slots {i} and {j} are the same colour");
            }
        }
    }

    #[test]
    fn the_count_includes_you() {
        assert_eq!(editing_label(0), "1 editing", "alone, and we know it");
        assert_eq!(editing_label(1), "2 editing");
        assert_eq!(editing_label(4), "5 editing");
    }
}
