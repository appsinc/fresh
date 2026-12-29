//! One texture holding every glyph the canvas has drawn.
//!
//! **A cache keyed by face, size and glyph**, because rasterizing is the
//! expensive half and a document redraws the same characters sixty times a
//! second. A miss rasterizes and packs; a hit is a lookup.
//!
//! The packing is a shelf: rows as tall as the tallest glyph placed in them,
//! filled left to right. It wastes some space at the end of each shelf and it
//! is a dozen lines, which is the right trade for an atlas holding a few
//! hundred glyphs. A document that somehow fills it stops caching rather than
//! growing without bound, because an atlas that grows on demand is a texture
//! reallocation in the middle of a frame.

use std::collections::BTreeMap;

use crate::{Face, raster};

/// The atlas's side, in pixels.
///
/// 1024 holds Inter's Latin range at every size the inspector offers several
/// times over. It is a power of two because some backends still care.
pub const SIDE: u32 = 1024;

/// Where one glyph sits in the atlas, and where it sits relative to the pen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Texture coordinates, 0..1, as `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
    /// The glyph's size in pixels.
    pub size: [f32; 2],
    /// Offset from the pen to the bitmap's left edge.
    pub left: f32,
    /// The bitmap's top edge, up from the baseline.
    pub top: f32,
}

/// What identifies a rasterized glyph.
///
/// **The size is quantised to a quarter pixel.** Without it a canvas being
/// zoomed smoothly rasterizes a new set of glyphs every frame and the atlas
/// fills in seconds; with it, a zoom settles onto cached entries almost at
/// once and the difference is invisible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    face: u8,
    size_quarters: u32,
    glyph: u16,
}

/// A glyph atlas: a coverage texture, and where everything is in it.
///
/// `Debug` skips the megabyte of pixels and prints what is useful instead.
pub struct Atlas {
    /// `SIDE * SIDE` bytes of coverage, row major.
    pixels: Vec<u8>,
    placed: BTreeMap<Key, Option<Placed>>,
    /// Shelf packing: the current shelf's left edge, its top, and its height.
    pen_x: u32,
    pen_y: u32,
    shelf_h: u32,
    /// Bumped whenever a pixel changes, so a renderer knows to re-upload.
    revision: u64,
    full: bool,
}

impl core::fmt::Debug for Atlas {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Atlas")
            .field("glyphs", &self.placed.len())
            .field("revision", &self.revision)
            .field("full", &self.full)
            .finish()
    }
}

impl Default for Atlas {
    fn default() -> Self {
        Self::new()
    }
}

impl Atlas {
    #[must_use]
    pub fn new() -> Self {
        Self {
            pixels: vec![0; (SIDE * SIDE) as usize],
            placed: BTreeMap::new(),
            pen_x: 0,
            pen_y: 0,
            shelf_h: 0,
            revision: 0,
            full: false,
        }
    }

    /// The coverage texture. One byte per pixel.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Bumped on every change, so an uploader can skip an unchanged atlas.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Where a glyph is, rasterizing and packing it if this is the first ask.
    ///
    /// `None` means the glyph has no ink: a space, or a character the face
    /// does not have. That is cached too, so a page of spaces does not
    /// re-rasterize nothing on every frame.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "atlas coordinates are bounded by SIDE"
    )]
    pub fn glyph(&mut self, face: Face, size: f32, glyph: u16) -> Option<Placed> {
        let key = Key {
            face: face as u8,
            size_quarters: (size * 4.0).round().max(0.0) as u32,
            glyph,
        };
        if let Some(found) = self.placed.get(&key) {
            return *found;
        }

        let quantised = key.size_quarters as f32 / 4.0;
        let placed = self.insert(face, quantised, glyph);
        self.placed.insert(key, placed);
        placed
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "atlas coordinates are bounded by SIDE"
    )]
    fn insert(&mut self, face: Face, size: f32, glyph: u16) -> Option<Placed> {
        let font = rune_font::FontRef::from_data(face.bytes()).ok()?;
        let cov = raster::rasterize(&font, rune_font::GlyphId(glyph), size)?;
        if self.full || cov.width > SIDE || cov.height > SIDE {
            return None;
        }

        // A one-pixel gutter, so bilinear sampling at the edge of one glyph
        // cannot pick up its neighbour.
        if self.pen_x + cov.width + 1 > SIDE {
            self.pen_x = 0;
            self.pen_y += self.shelf_h + 1;
            self.shelf_h = 0;
        }
        if self.pen_y + cov.height + 1 > SIDE {
            // **Stop caching rather than grow.** Reallocating a texture in the
            // middle of a frame is a stall; a document this dense will reuse
            // what is already placed.
            self.full = true;
            return None;
        }

        let (x, y) = (self.pen_x, self.pen_y);
        for row in 0..cov.height {
            let src = (row * cov.width) as usize;
            let dst = ((y + row) * SIDE + x) as usize;
            self.pixels[dst..dst + cov.width as usize]
                .copy_from_slice(&cov.alpha[src..src + cov.width as usize]);
        }
        self.pen_x += cov.width + 1;
        self.shelf_h = self.shelf_h.max(cov.height);
        self.revision += 1;

        let side = SIDE as f32;
        Some(Placed {
            uv: [
                x as f32 / side,
                y as f32 / side,
                (x + cov.width) as f32 / side,
                (y + cov.height) as f32 / side,
            ],
            size: [cov.width as f32, cov.height as f32],
            left: cov.left as f32,
            top: cov.top as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gid(ch: char) -> u16 {
        rune_font::FontRef::from_data(Face::Regular.bytes())
            .expect("parses")
            .cmap()
            .expect("a cmap")
            .map_codepoint(ch as u32)
            .expect("the face has it")
            .0
    }

    #[test]
    fn a_glyph_is_placed_once_and_found_again() {
        let mut atlas = Atlas::new();
        let first = atlas.glyph(Face::Regular, 16.0, gid('a')).expect("ink");
        let revision = atlas.revision();
        let again = atlas.glyph(Face::Regular, 16.0, gid('a')).expect("ink");
        assert_eq!(first, again, "the same glyph is the same placement");
        assert_eq!(
            atlas.revision(),
            revision,
            "a hit changes no pixels, so nothing re-uploads",
        );
    }

    /// **Sizes a quarter pixel apart share an entry.** Without this a smooth
    /// zoom rasterizes a fresh set of glyphs every frame and fills the atlas
    /// in seconds.
    #[test]
    fn nearly_equal_sizes_share_a_placement() {
        let mut atlas = Atlas::new();
        let a = atlas.glyph(Face::Regular, 16.0, gid('m')).expect("ink");
        let b = atlas.glyph(Face::Regular, 16.05, gid('m')).expect("ink");
        assert_eq!(a, b);
    }

    #[test]
    fn different_sizes_get_different_placements() {
        let mut atlas = Atlas::new();
        let small = atlas.glyph(Face::Regular, 12.0, gid('m')).expect("ink");
        let big = atlas.glyph(Face::Regular, 48.0, gid('m')).expect("ink");
        assert_ne!(small.uv, big.uv);
        assert!(big.size[0] > small.size[0]);
    }

    /// Two glyphs never overlap, which is the one thing a packer must get
    /// right: an overlap draws half of one letter inside another.
    #[test]
    fn placements_do_not_overlap() {
        let mut atlas = Atlas::new();
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        for ch in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars() {
            if let Some(p) = atlas.glyph(Face::Regular, 24.0, gid(ch)) {
                boxes.push(p.uv);
            }
        }
        assert!(boxes.len() > 50, "most of the alphabet has ink");
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    /// A space caches its own absence, so a page of them does not re-rasterize
    /// nothing on every frame.
    #[test]
    fn an_inkless_glyph_is_cached_as_absent() {
        let mut atlas = Atlas::new();
        assert!(atlas.glyph(Face::Regular, 16.0, gid(' ')).is_none());
        let revision = atlas.revision();
        assert!(atlas.glyph(Face::Regular, 16.0, gid(' ')).is_none());
        assert_eq!(atlas.revision(), revision);
    }

    /// The pixels a placement points at are the glyph's, not its neighbour's.
    #[test]
    fn a_placement_points_at_its_own_ink() {
        let mut atlas = Atlas::new();
        for ch in "iiiii".chars() {
            let _ = atlas.glyph(Face::Regular, 32.0, gid(ch));
        }
        let m = atlas.glyph(Face::Regular, 32.0, gid('M')).expect("ink");
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "test"
        )]
        let inked = {
            let x0 = (m.uv[0] * SIDE as f32).round() as u32;
            let y0 = (m.uv[1] * SIDE as f32).round() as u32;
            let (w, h) = (m.size[0] as u32, m.size[1] as u32);
            (0..h)
                .flat_map(|row| (0..w).map(move |col| (row, col)))
                .filter(|(row, col)| atlas.pixels()[((y0 + row) * SIDE + x0 + col) as usize] > 8)
                .count()
        };
        assert!(
            inked > 20,
            "the M's box contains the M: {inked} inked pixels"
        );
    }
}
