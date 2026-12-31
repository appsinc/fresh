//! Real Chrome, headless, as the reference renderer.
//!
//! **Local Chrome rather than Cloudflare Browser Rendering**, which is what
//! `AGENTS.md` names. Browser Rendering is account-bound and billed, so a
//! golden suite built on it runs only where a token exists — which in practice
//! means not on a pull request, and a gate that does not run is not a gate. The
//! thing under test is pixel output, and that does not care who drove the
//! browser. The cost is named in the shipped record: CI's Chrome will drift
//! from a designer's, so the comparison carries a tolerance and the version is
//! reported on failure.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::image::Image;

/// Chrome executables, in the order we try them.
const CANDIDATES: [&str; 8] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium-browser",
];

/// Where Chrome is, honouring `CHROME` if it is set.
///
/// `None` when there is none to be found.
#[must_use]
pub fn find() -> Option<String> {
    // An explicit `CHROME` wins, but only if it is actually there. Returning a
    // path that does not exist turns "Chrome is not installed" into "chrome
    // exited with status 1" three frames later, which is a worse message and a
    // longer afternoon.
    if let Ok(explicit) = std::env::var("CHROME")
        && !explicit.is_empty()
    {
        if usable(&explicit) {
            return Some(explicit);
        }
        eprintln!("CHROME is set to {explicit}, which is not usable — looking elsewhere");
    }
    CANDIDATES
        .iter()
        .find(|c| usable(c))
        .map(|c| (*c).to_owned())
}

/// Whether this is a Chrome we can actually run.
fn usable(binary: &str) -> bool {
    if binary.starts_with('/') && !Path::new(binary).exists() {
        return false;
    }
    Command::new(binary)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// What Chrome calls itself, for a failure message.
#[must_use]
pub fn version(binary: &str) -> String {
    Command::new(binary)
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Render `html` at `width`x`height` and read the screenshot back.
///
/// # Errors
/// If Chrome cannot be run, or writes nothing.
pub fn render(
    binary: &str,
    html: &str,
    width: u32,
    height: u32,
    scratch: &Path,
) -> Result<Image, String> {
    std::fs::create_dir_all(scratch).map_err(|e| format!("scratch dir: {e}"))?;
    let page: PathBuf = scratch.join("page.html");
    let shot: PathBuf = scratch.join("chrome.png");
    let _ = std::fs::remove_file(&shot);
    std::fs::write(&page, html).map_err(|e| format!("writing html: {e}"))?;

    // Chrome's own scratch profile, under ours. Without it headless shares
    // the default profile, and the run dies with exit status 2 the moment
    // anyone on the machine has Chrome open interactively: the suite's
    // verdict must not depend on who is browsing.
    let profile = scratch.join("chrome-profile");
    std::fs::create_dir_all(&profile).map_err(|e| format!("profile dir: {e}"))?;
    let status = Command::new(binary)
        .args([
            "--headless",
            "--disable-gpu",
            "--no-first-run",
            &format!("--user-data-dir={}", profile.display()),
            "--hide-scrollbars",
            // 1 device pixel per CSS pixel. Without it a HiDPI machine
            // screenshots at 2x and the comparison fails on size, which reads
            // as a rendering difference and is not one.
            "--force-device-scale-factor=1",
            "--default-background-color=00000000",
            &format!("--screenshot={}", shot.display()),
            // Never ask for a window under 400 on either axis: below
            // roughly 200px of height, Chrome in the CI container (amd64
            // under emulation) lays the page out at a taller viewport and
            // hands back a capture squashed to the requested size, which
            // read as a 41% golden diff. The page body is a fixed-size box
            // on a transparent default background, so an oversized capture
            // cropped to the case is the same pixels as an exact one.
            &format!("--window-size={},{}", width.max(400), height.max(400)),
            &format!("file://{}", page.display()),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("running chrome: {e}"))?;
    if !status.success() {
        return Err(format!("chrome exited with {status}"));
    }

    let bytes = std::fs::read(&shot).map_err(|e| format!("reading the screenshot: {e}"))?;
    let full = decode_png(&bytes)?;
    Ok(crop(&full, width, height))
}

/// The top-left `width`x`height` of `image`. The capture is oversized on
/// purpose (see the window-size flag above); the case's pixels are the
/// top-left corner because the page body is anchored there.
fn crop(image: &Image, width: u32, height: u32) -> Image {
    if image.width == width && image.height == height {
        return Image {
            width,
            height,
            pixels: image.pixels.clone(),
        };
    }
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height.min(image.height) {
        let start = (row * image.width * 4) as usize;
        pixels
            .extend_from_slice(&image.pixels[start..start + (width.min(image.width) * 4) as usize]);
    }
    Image {
        width,
        height,
        pixels,
    }
}

/// Decode the PNG Chrome writes.
///
/// Only what Chrome actually emits: 8-bit RGB or RGBA, non-interlaced, with
/// deflate-compressed IDAT and per-row filters. Anything else is rejected
/// loudly rather than guessed at.
/// Decode a PNG into an [`Image`].
///
/// Shared rather than private to this module: a committed reference image is
/// read back exactly the way a browser capture is, and two decoders would be
/// two things that can disagree.
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("not a PNG".to_owned());
    }
    let mut pos = 8;
    let (mut width, mut height, mut colour, mut depth) = (0_u32, 0_u32, 0_u8, 0_u8);
    let mut idat = Vec::new();

    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = bytes
            .get(pos + 8..pos + 8 + len)
            .ok_or("truncated PNG chunk")?;
        match kind {
            b"IHDR" => {
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                depth = data[8];
                colour = data[9];
                if data[12] != 0 {
                    return Err("interlaced PNG".to_owned());
                }
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }

    if depth != 8 || (colour != 2 && colour != 6) {
        return Err(format!(
            "unsupported PNG: depth {depth}, colour type {colour}"
        ));
    }
    let channels = if colour == 6 { 4 } else { 3 };
    let raw = inflate(&idat)?;
    unfilter(&raw, width, height, channels)
}

/// Undo PNG's per-row filters and widen to RGBA.
fn unfilter(raw: &[u8], width: u32, height: u32, channels: usize) -> Result<Image, String> {
    let stride = (width as usize) * channels;
    let mut out = vec![0_u8; (width as usize) * (height as usize) * 4];
    let mut previous = vec![0_u8; stride];
    let mut current = vec![0_u8; stride];

    for y in 0..height as usize {
        let start = y * (stride + 1);
        let filter = *raw.get(start).ok_or("truncated image data")?;
        let row = raw
            .get(start + 1..start + 1 + stride)
            .ok_or("truncated image row")?;
        current.copy_from_slice(row);

        for i in 0..stride {
            let a = if i >= channels {
                current[i - channels]
            } else {
                0
            };
            let b = previous[i];
            let c = if i >= channels {
                previous[i - channels]
            } else {
                0
            };
            current[i] = match filter {
                0 => current[i],
                1 => current[i].wrapping_add(a),
                2 => current[i].wrapping_add(b),
                3 => current[i].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => current[i].wrapping_add(paeth(a, b, c)),
                other => return Err(format!("unknown PNG filter {other}")),
            };
        }

        for x in 0..width as usize {
            let s = x * channels;
            let d = (y * (width as usize) + x) * 4;
            out[d] = current[s];
            out[d + 1] = current[s + 1];
            out[d + 2] = current[s + 2];
            out[d + 3] = if channels == 4 { current[s + 3] } else { 0xFF };
        }
        previous.copy_from_slice(&current);
    }
    Ok(Image::new(width, height, out))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ai, bi, ci) = (i32::from(a), i32::from(b), i32::from(c));
    let p = ai + bi - ci;
    let (pa, pb, pc) = ((p - ai).abs(), (p - bi).abs(), (p - ci).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Just enough of inflate to read Chrome's PNGs: stored, fixed and dynamic
/// Huffman blocks.
fn inflate(zlib: &[u8]) -> Result<Vec<u8>, String> {
    if zlib.len() < 2 {
        return Err("empty zlib stream".to_owned());
    }
    let mut bits = BitReader::new(&zlib[2..]);
    let mut out = Vec::new();

    loop {
        let last = bits.bits(1)?;
        match bits.bits(2)? {
            0 => {
                bits.align();
                let len = bits.bytes_u16()? as usize;
                let _nlen = bits.bytes_u16()?;
                for _ in 0..len {
                    out.push(bits.byte()?);
                }
            }
            1 => {
                let (lit, dist) = fixed_tables();
                inflate_block(&mut bits, &lit, &dist, &mut out)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut bits)?;
                inflate_block(&mut bits, &lit, &dist, &mut out)?;
            }
            _ => return Err("reserved deflate block type".to_owned()),
        }
        if last == 1 {
            break;
        }
    }
    Ok(out)
}

/// Canonical Huffman decoding table: code lengths per symbol.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0_u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offsets = [0_u16; 16];
        for i in 1..16 {
            offsets[i] = offsets[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0_u16; lengths.len()];
        for (symbol, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offsets[l as usize] as usize] = symbol as u16;
                offsets[l as usize] += 1;
            }
        }
        Self { counts, symbols }
    }

    fn decode(&self, bits: &mut BitReader<'_>) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0_i32, 0_i32, 0_i32);
        for length in 1..16 {
            code |= bits.bits(1)? as i32;
            let count = i32::from(self.counts[length]);
            if code - count < first {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("bad Huffman code".to_owned())
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn inflate_block(
    bits: &mut BitReader<'_>,
    lit: &Huffman,
    dist: &Huffman,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    loop {
        let symbol = lit.decode(bits)?;
        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return Ok(()),
            _ => {
                let i = (symbol - 257) as usize;
                if i >= LENGTH_BASE.len() {
                    return Err("bad length symbol".to_owned());
                }
                let length = LENGTH_BASE[i] as usize + bits.bits(LENGTH_EXTRA[i] as u32)? as usize;
                let d = dist.decode(bits)? as usize;
                if d >= DIST_BASE.len() {
                    return Err("bad distance symbol".to_owned());
                }
                let distance = DIST_BASE[d] as usize + bits.bits(DIST_EXTRA[d] as u32)? as usize;
                if distance > out.len() {
                    return Err("distance before the start of the stream".to_owned());
                }
                let start = out.len() - distance;
                for k in 0..length {
                    let byte = out[start + k];
                    out.push(byte);
                }
            }
        }
    }
}

fn fixed_tables() -> (Huffman, Huffman) {
    let mut lengths = [0_u8; 288];
    for (i, l) in lengths.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    (Huffman::new(&lengths), Huffman::new(&[5_u8; 30]))
}

fn dynamic_tables(bits: &mut BitReader<'_>) -> Result<(Huffman, Huffman), String> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = bits.bits(5)? as usize + 257;
    let hdist = bits.bits(5)? as usize + 1;
    let hclen = bits.bits(4)? as usize + 4;

    let mut code_lengths = [0_u8; 19];
    for &slot in ORDER.iter().take(hclen) {
        code_lengths[slot] = bits.bits(3)? as u8;
    }
    let code_table = Huffman::new(&code_lengths);

    let mut lengths = vec![0_u8; hlit + hdist];
    let mut i = 0;
    while i < lengths.len() {
        let symbol = code_table.decode(bits)?;
        match symbol {
            0..=15 => {
                lengths[i] = symbol as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err("repeat with nothing to repeat".to_owned());
                }
                let previous = lengths[i - 1];
                for _ in 0..3 + bits.bits(2)? {
                    if i < lengths.len() {
                        lengths[i] = previous;
                        i += 1;
                    }
                }
            }
            17 => i += 3 + bits.bits(3)? as usize,
            18 => i += 11 + bits.bits(7)? as usize,
            _ => return Err("bad code-length symbol".to_owned()),
        }
    }
    Ok((
        Huffman::new(&lengths[..hlit]),
        Huffman::new(&lengths[hlit..]),
    ))
}

struct BitReader<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u32,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte: 0,
            bit: 0,
        }
    }

    fn bits(&mut self, count: u32) -> Result<u32, String> {
        let mut value = 0_u32;
        for i in 0..count {
            let byte = *self.data.get(self.byte).ok_or("ran out of input")?;
            value |= u32::from((byte >> self.bit) & 1) << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.byte += 1;
            }
        }
        Ok(value)
    }

    const fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }

    fn byte(&mut self) -> Result<u8, String> {
        let byte = *self.data.get(self.byte).ok_or("ran out of input")?;
        self.byte += 1;
        Ok(byte)
    }

    fn bytes_u16(&mut self) -> Result<u16, String> {
        Ok(u16::from(self.byte()?) | (u16::from(self.byte()?) << 8))
    }
}
