//! Image comparison that explains itself.
//!
//! The [`Image`] type and the PNG encoder live in `crates/canvas` now — the
//! export path (D-34) uses them at runtime — and this file keeps the half
//! that is purely a test concern.

pub use canvas::image::Image;

#[derive(Debug)]
pub struct Difference {
    /// Pixels differing by more than the tolerance.
    pub differing: usize,
    /// The largest per-channel difference seen anywhere.
    pub worst_channel: u8,
    /// Where the worst pixel is, and what the two sides said.
    pub worst_at: (u32, u32),
    pub worst_pair: ([u8; 4], [u8; 4]),
    /// A visual diff: differing pixels in magenta over a dimmed original.
    pub map: Image,
}

impl Difference {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.differing == 0
    }
}

/// Compare two images channel by channel.
///
/// `tolerance` is a per-channel allowance. It is not there to paper over a
/// wrong colour — the de-gamma bug moved a channel by 0x40 and any sane
/// tolerance catches it — but because a GPU and a browser round subpixel
/// coverage differently on an antialiased edge.
///
/// # Panics
/// If the two images are different sizes, which is a harness bug rather than a
/// rendering difference and should not be reported as one.
#[must_use]
pub fn compare(a: &Image, b: &Image, tolerance: u8) -> Difference {
    assert_eq!((a.width, a.height), (b.width, b.height), "size mismatch");

    let mut differing = 0;
    let mut worst_channel = 0;
    let mut worst_at = (0, 0);
    let mut worst_pair = ([0; 4], [0; 4]);
    let mut map = a.clone();

    for y in 0..a.height {
        for x in 0..a.width {
            let (pa, pb) = (a.at(x, y), b.at(x, y));
            let delta = (0..4)
                .map(|c| pa[c].abs_diff(pb[c]))
                .max()
                .unwrap_or_default();
            if delta > worst_channel {
                worst_channel = delta;
                worst_at = (x, y);
                worst_pair = (pa, pb);
            }
            let i = ((y as usize) * (a.width as usize) + (x as usize)) * 4;
            if delta > tolerance {
                differing += 1;
                map.pixels[i] = 0xFF;
                map.pixels[i + 1] = 0x00;
                map.pixels[i + 2] = 0xFF;
                map.pixels[i + 3] = 0xFF;
            } else {
                for c in 0..3 {
                    map.pixels[i + c] /= 3;
                }
            }
        }
    }

    Difference {
        differing,
        worst_channel,
        worst_at,
        worst_pair,
        map,
    }
}
