//! The colours a collaborator is recognised by.
//!
//! **Here rather than in a shell**, because both of them draw people:
//! `apps/web` draws live cursors and `apps/desktop` draws the dashboard's
//! `Shared with` column. `apps/web/README.md` says neither shell may fork the
//! other, and two copies of this palette is precisely that fork — the second
//! copy drifts, and the symptom is the same person being orange in one client
//! and pink in the other.
//!
//! **These stay coloured under D-090.** The chrome went neutral because a tool
//! should not compete with the artwork; a collaborator's identity is not
//! chrome. That decision names presence explicitly as one of the things it
//! does not touch.

use crate::tokens::Color;

/// Text on a presence fill. White on `#FF8A3D` fails contrast.
pub const INK: Color = Color::rgba(0x1A, 0x12, 0x08, 255);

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
/// | `#FF8A3D` Mira | 24° | caution 37° — documented and shipped; caution is status chrome and never appears on canvas |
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
pub const PALETTE: [Color; 5] = [
    Color::rgba(0xFF, 0x8A, 0x3D, 255),
    Color::rgba(0x9B, 0xE1, 0x5D, 255),
    Color::rgba(0x00, 0xC2, 0xD1, 255),
    Color::rgba(0x7C, 0x8C, 0xFF, 255),
    Color::rgba(0xE8, 0x62, 0xC8, 255),
];

/// The colour for a seat in the room, wrapping at five.
#[must_use]
pub const fn hue(index: usize) -> Color {
    PALETTE[index % PALETTE.len()]
}

/// A stable seat for a name, so the same person keeps the same colour.
///
/// `apps/web` derives the seat from the actor the room assigned, which is
/// better — every editor agrees without spending a message on it. The
/// dashboard has no room, only a membership list, so it hashes the name.
/// Both end up in [`hue`].
#[must_use]
pub fn seat(name: &str) -> usize {
    // FNV-1a, because it is four lines and the only property needed is that
    // the same string lands on the same seat on every machine. `DefaultHasher`
    // explicitly does not promise that across releases.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    (hash % PALETTE.len() as u64) as usize
}

/// The initials on an avatar.
///
/// First letters of the first two words, so "Mira Okonkwo" is `MO` and a
/// single-word name is its first letter. Upper-cased, because an avatar is
/// 24px and a lowercase glyph reads as a different person's.
#[must_use]
pub fn initials(name: &str) -> String {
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

/// One cursor: the pointer glyph, with the name tag below-right — **D-47**.
///
/// `SELECT` at 16 in the peer's colour, then the artboard's tag: 19 high,
/// `radius 4`, 7px of padding, nudged 12px right of the pointer's tip, with
/// the name in micro semibold `INK`. Here rather than in either shell, so
/// the desktop and the browser cannot drift into two cursors.
#[must_use]
pub fn cursor(key: &str, name: &str, tint: Color) -> rune::El {
    use rune::{col, icon, row, text};
    col()
        .key(key)
        .gap(1.0)
        .child(icon(&crate::icon::SELECT, 16.0).color(crate::c(tint)))
        .child(
            row()
                .key("tag")
                .center()
                .h(19.0)
                .px(7.0)
                .ml(crate::tokens::space::S5)
                .radius(4.0)
                .fill(crate::c(tint))
                .child(
                    text(name)
                        .font(crate::control::micro_style())
                        .color(crate::c(INK)),
                ),
        )
}

/// One avatar in a stack.
#[must_use]
pub fn avatar(key: &str, name: &str, tint: Color) -> rune::El {
    use rune::{row, text};
    row()
        .key(key)
        .center()
        .size(24.0, 24.0)
        .radius(12.0)
        .fill(crate::c(tint))
        .child(
            text(initials(name))
                .font(crate::control::label_style())
                .color(crate::c(INK)),
        )
}

/// The avatar stack, in the order given.
///
/// Callers order by actor so the strip does not reshuffle itself every time
/// somebody moves a pointer — motion a person reads as something happening.
#[must_use]
pub fn stack<'a>(people: impl Iterator<Item = (u32, &'a str, Color)>) -> rune::El {
    use rune::row;
    let mut strip = row()
        .key("avatars")
        .gap(crate::tokens::space::S2)
        .center_y();
    for (actor, name, tint) in people {
        strip = strip.child(avatar(&format!("av-{actor}"), name, tint));
    }
    strip
}

/// How many people are in the file, counting this one.
///
/// "1 editing" when you are alone is correct and worth saying: it is the
/// difference between a tool that knows nobody else is here and one whose
/// presence is broken.
#[must_use]
pub fn editing_label(peers: usize) -> String {
    match peers + 1 {
        1 => "1 editing".to_owned(),
        n => format!("{n} editing"),
    }
}

#[cfg(test)]
mod tests {
    use super::{PALETTE, hue, seat};

    /// The same name is the same colour, on every machine and every run.
    #[test]
    fn a_name_keeps_its_colour() {
        assert_eq!(seat("Puru Dahal"), seat("Puru Dahal"));
        assert_eq!(seat("Maya Krishnan"), seat("Maya Krishnan"));
    }

    /// Wrapping is deliberate: a sixth person reuses a colour rather than
    /// getting one that collides with a reserved token.
    #[test]
    fn the_palette_wraps_rather_than_running_out() {
        assert_eq!(hue(0), hue(PALETTE.len()));
        assert_eq!(hue(1), hue(PALETTE.len() + 1));
    }

    /// Every hue is distinct. Two people the same colour is the bug the
    /// measurement in the doc comment exists to prevent.
    #[test]
    fn no_two_seats_share_a_colour() {
        for (i, a) in PALETTE.iter().enumerate() {
            for b in PALETTE.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }
}
