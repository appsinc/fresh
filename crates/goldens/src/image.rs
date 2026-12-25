//! An 8-bit RGBA image, a PNG encoder, and a comparison that explains itself.
//!
//! The PNG encoder is written here rather than pulled in: it needs to store
//! uncompressed data and nothing else, which is a zlib "stored" block and two
//! checksums. A dependency would be larger than the code.

/// Straight RGBA8, row-major, no padding.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl core::fmt::Debug for Image {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

impl Image {
    #[must_use]
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            (width as usize) * (height as usize) * 4,
            "pixel buffer does not match {width}x{height}"
        );
        Self {
            width,
            height,
            pixels,
        }
    }

    /// The pixel at `(x, y)` as `[r, g, b, a]`.
    #[must_use]
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Write a PNG.
    ///
    /// # Errors
    /// Whatever the filesystem says.
    pub fn write_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_png())
    }

    /// Encode as a PNG with a single uncompressed IDAT.
    #[must_use]
    pub fn to_png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.pixels.len() + self.height as usize);
        for y in 0..self.height {
            // Filter byte 0: no filtering. The point is a readable artefact,
            // not a small one.
            raw.push(0);
            let start = (y as usize) * (self.width as usize) * 4;
            raw.extend_from_slice(&self.pixels[start..start + (self.width as usize) * 4]);
        }

        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);

        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&self.width.to_be_bytes());
        ihdr.extend_from_slice(&self.height.to_be_bytes());
        // 8-bit, colour type 6 (RGBA), deflate, no filter, no interlace.
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        chunk(&mut png, b"IDAT", &zlib_stored(&raw));
        chunk(&mut png, b"IEND", &[]);
        png
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

/// A zlib stream of stored (uncompressed) deflate blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut rest = data;
    loop {
        let take = rest.len().min(0xFFFF);
        let (block, tail) = rest.split_at(take);
        let last = u8::from(tail.is_empty());
        out.push(last);
        let len = u16::try_from(take).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
        if tail.is_empty() {
            break;
        }
        rest = tail;
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0_u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// How two images differ.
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
