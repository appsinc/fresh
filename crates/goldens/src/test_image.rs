//! The deterministic test image the image-fill goldens share.
//!
//! Generated in code so the bytes cannot drift: both renderers get exactly
//! these texels, the canvas through `Renderer::upload_image` and Chrome as a
//! base64 data URI (the same trick the typography suite plays with its
//! font). The content is chosen to make every fit, position, tile and flip
//! mistake visible:
//!
//! - **asymmetric size** (64x48), so a swapped axis changes the picture;
//! - **ramps** across both axes (red by x, green by y), so a stretch or a
//!   crop moves broad regions rather than a hairline;
//! - **four distinct corner markers** (blue, white, black, yellow), so a
//!   flip or a wrong position is a solid block in the wrong place, not a
//!   subtle shift.

use crate::image::Image;

/// The image's asset name: the canvas key and nothing else, since Chrome
/// receives the bytes inline.
pub const NAME: &str = "golden-ramp.png";

/// Natural size, texels. Deliberately not a multiple of the boxes it is
/// drawn into, and not square.
pub const WIDTH: u32 = 64;
pub const HEIGHT: u32 = 48;

/// One corner marker's side.
const MARK: u32 = 12;

/// The image itself. Pure arithmetic, so the two renderers' copies are the
/// same bytes by construction.
#[must_use]
pub fn test_image() -> Image {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let marker = corner_marker(x, y);
            let [r, g, b] = marker.unwrap_or([
                (x * 255 / (WIDTH - 1)) as u8,
                (y * 255 / (HEIGHT - 1)) as u8,
                96,
            ]);
            pixels.extend_from_slice(&[r, g, b, 0xFF]);
        }
    }
    Image::new(WIDTH, HEIGHT, pixels)
}

/// The marker colour at `(x, y)`, if it is inside one.
fn corner_marker(x: u32, y: u32) -> Option<[u8; 3]> {
    let left = x < MARK;
    let right = x >= WIDTH - MARK;
    let top = y < MARK;
    let bottom = y >= HEIGHT - MARK;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some([0x00, 0x00, 0xFF]),
        (_, true, true, _) => Some([0xFF, 0xFF, 0xFF]),
        (true, _, _, true) => Some([0x00, 0x00, 0x00]),
        (_, true, _, true) => Some([0xFF, 0xFF, 0x00]),
        _ => None,
    }
}

/// The same image as the CSS url a twin declares.
#[must_use]
pub fn data_uri() -> String {
    format!("data:image/png;base64,{}", base64(&test_image().to_png()))
}

/// Plain base64, for the data URI. Twenty lines beats a dependency.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes are the deliverable: a drifted generator would re-baseline
    /// every image golden silently.
    #[test]
    fn the_image_is_deterministic_and_asymmetric() {
        let a = test_image();
        let b = test_image();
        assert_eq!(a.pixels, b.pixels);
        assert_eq!((a.width, a.height), (WIDTH, HEIGHT));
        // The four corners are the four distinct markers.
        assert_eq!(a.at(0, 0), [0x00, 0x00, 0xFF, 0xFF]);
        assert_eq!(a.at(WIDTH - 1, 0), [0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(a.at(0, HEIGHT - 1), [0x00, 0x00, 0x00, 0xFF]);
        assert_eq!(a.at(WIDTH - 1, HEIGHT - 1), [0xFF, 0xFF, 0x00, 0xFF]);
    }

    #[test]
    fn base64_matches_the_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
