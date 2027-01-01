//! Image fills: the paint-record words and the texture atlas behind them.
//!
//! The CPU half of textured quads. [`ImageFill`] is what a [`crate::Node`]
//! carries; [`ImageStore`] is the renderer's cache of decoded pixels and
//! where each landed in the one shared atlas texture.
//!
//! **One shared atlas, not a texture per image.** Document order is paint
//! order, so a texture per image would need a bind-group switch at every
//! image node, splitting the one-draw-per-blend-run architecture into a
//! draw per image. The atlas keeps one binding and one draw call, and it
//! makes tiling plain shader arithmetic. `0005-canvas-renderer.md` says
//! measure before building anything fancier, so the packer is the simplest
//! one that works: shelves, first fit, a one-texel gutter.
//!
//! **The atlas format is `Rgba8Unorm`, not `Srgb`.** Every colour in this
//! pipeline stays encoded sRGB until the single linearisation at the end of
//! the fragment (D-065); a sampled image texel joins the composite in that
//! same encoded space. It is also the space Chrome filters images in, which
//! is what the goldens compare against.
//!
//! **A key is a hash so a node stays plain data.** `Node` is `Copy` and
//! rides a hot flatten; a `String` key would end that. [`ImageKey::of`] is
//! FNV-1a over the asset name, computed identically by the flatten and by
//! [`crate::Renderer::upload_image`], so the two meet without either
//! holding the name. A collision would draw the wrong image; at 64 bits
//! over a document's handful of asset names, that is a lottery we document
//! rather than guard.

use alloc::vec::Vec;
use std::collections::HashMap;

use rune_gpu as gpu;

use crate::scene::PaintRec;

/// The paint kind word for an image fill (`words[1].x`). Gradients own
/// 1 to 3; zero is a solid fill. See the table on [`PaintRec`].
pub const KIND_IMAGE: f32 = 4.0;

/// The atlas's starting side, texels. 4 MB of RGBA, which holds a couple
/// of hundred thumbnails before the first growth.
pub const INITIAL_SIDE: u32 = 1024;

/// The side the atlas refuses to grow past. 256 MB of RGBA, and a single
/// image larger than this is refused rather than silently dropped on the
/// floor: [`Upload::Refused`] is the caller's cue that the node will keep
/// drawing its plain fill.
pub const MAX_SIDE: u32 = 8192;

/// One texel between neighbours, so linear filtering at an entry's edge
/// cannot bleed the next image in. The shader also clamps its sample half a
/// texel inside the entry; the gutter is what makes that clamp sufficient.
const GUTTER: u32 = 1;

/// A stable identity for an uploaded image: FNV-1a of its asset name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageKey(pub u64);

impl ImageKey {
    /// The key for an asset name. The flatten and the uploader must call
    /// exactly this, or the two halves never meet.
    #[must_use]
    pub fn of(name: &str) -> Self {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in name.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        Self(hash)
    }
}

/// How the image is sized into its box, CSS `background-size` semantics.
/// The discriminants are the shader's switch, pinned by a test below.
#[repr(u32)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fit {
    /// Stretched to the box: `background-size: 100% 100%`. The default,
    /// and what the absence of an `object-*` keyword means.
    #[default]
    Fill = 0,
    /// The largest size that fits entirely, letterboxed.
    Contain = 1,
    /// The smallest size that covers the box, cropped.
    Cover = 2,
    /// The image's natural size, cropped or letterboxed.
    None = 3,
    /// Natural size, shrunk to fit when it would not: `min(none, contain)`.
    ScaleDown = 4,
}

impl Fit {
    /// The mode's word in the paint record.
    #[must_use]
    pub const fn index(self) -> f32 {
        self as u32 as f32
    }
}

/// An image fill on a node: the key it resolves by and how it sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageFill {
    pub key: ImageKey,
    pub fit: Fit,
    /// CSS `background-position` fractions: the offset is
    /// `(box - image) * fraction` per axis, so `[0.5, 0.5]` centres and
    /// `[1.0, 0.0]` is top right.
    pub position: [f32; 2],
    /// Tile the scaled image across the box (`bg-repeat`).
    pub tile: bool,
    /// The node's composed group opacity, riding here for the same reason
    /// a gradient's does: the layers composite at full strength and the
    /// result fades once, in the shader.
    pub opacity: f32,
}

impl ImageFill {
    /// Write this fill into the rows it owns (1 and 3).
    ///
    /// Rows 2 (atlas rect) and 4 (natural size) are the renderer's to
    /// write at upload time, once the key resolves against the store. Both
    /// zero means "not yet uploaded", and the shader paints the node's
    /// plain fill: the loading state is the fill, documented rather than a
    /// hole.
    pub fn write(&self, rec: &mut PaintRec) {
        rec.words[1] = [KIND_IMAGE, 0.0, self.opacity, 0.0];
        rec.words[3] = [
            self.fit.index(),
            self.position[0],
            self.position[1],
            f32::from(u8::from(self.tile)),
        ];
    }
}

/// One decoded image for [`crate::offscreen::render_full`]'s upload step:
/// the same arguments [`crate::Renderer::upload_image`] takes, as data, so
/// a golden can hand its images over beside its scene.
#[derive(Debug, Clone, Copy)]
pub struct ImageUpload<'a> {
    /// The asset name; the key is [`ImageKey::of`] it.
    pub key: &'a str,
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8, row-major, encoded sRGB.
    pub pixels: &'a [u8],
}

/// What one [`ImageStore::insert`] asks of the GPU texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upload {
    /// Same key, same pixels: nothing to do.
    Unchanged,
    /// The image landed (or was replaced in place) at this `[x, y, w, h]`:
    /// write that region.
    Region([u32; 4]),
    /// The atlas repacked, usually because it grew: recreate the texture at
    /// [`ImageStore::side`] and write every region again.
    Rebuilt,
    /// The image can never fit, even at [`MAX_SIDE`]. Nothing changed; the
    /// nodes referencing it keep drawing their plain fill.
    Refused,
}

/// One decoded image, kept on the CPU so a repack can re-upload it.
#[derive(Debug)]
struct Decoded {
    key: ImageKey,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Where an image sits in the atlas, for the shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The entry's `[u0, v0, u1, v1]`, normalised to the atlas side.
    pub uv: [f32; 4],
    /// The image's natural size in texels, which are canvas units: one
    /// image pixel is one CSS pixel at 100% zoom.
    pub natural: [u32; 2],
}

/// The decoded images and their packing. CPU only; the renderer owns the
/// texture and applies what [`ImageStore::insert`] returns.
#[derive(Debug)]
pub struct ImageStore {
    side: u32,
    entries: Vec<Decoded>,
    places: HashMap<ImageKey, [u32; 4]>,
}

impl Default for ImageStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            side: INITIAL_SIDE,
            entries: Vec::new(),
            places: HashMap::new(),
        }
    }

    /// The atlas texture's current side, texels.
    #[must_use]
    pub const fn side(&self) -> u32 {
        self.side
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Where `key`'s image sits, if it has been uploaded.
    #[must_use]
    pub fn placed(&self, key: ImageKey) -> Option<Placed> {
        let [x, y, w, h] = *self.places.get(&key)?;
        let side = self.side as f32;
        Some(Placed {
            uv: [
                x as f32 / side,
                y as f32 / side,
                (x + w) as f32 / side,
                (y + h) as f32 / side,
            ],
            natural: [w, h],
        })
    }

    /// Every entry's region and pixels, for rewriting a rebuilt texture.
    pub fn regions(&self) -> impl Iterator<Item = ([u32; 4], &[u8])> {
        self.entries
            .iter()
            .map(|entry| (self.places[&entry.key], entry.pixels.as_slice()))
    }

    /// Take `pixels` (straight RGBA8, row-major) as `key`'s image. The
    /// return value says what the texture now needs; see [`Upload`].
    pub fn insert(&mut self, key: ImageKey, width: u32, height: u32, pixels: &[u8]) -> Upload {
        if width == 0
            || height == 0
            || width + GUTTER > MAX_SIDE
            || height + GUTTER > MAX_SIDE
            || pixels.len() != (width as usize) * (height as usize) * 4
        {
            return Upload::Refused;
        }
        if let Some(at) = self.entries.iter().position(|e| e.key == key) {
            let entry = &mut self.entries[at];
            if entry.width == width && entry.height == height {
                if entry.pixels == pixels {
                    return Upload::Unchanged;
                }
                entry.pixels.clear();
                entry.pixels.extend_from_slice(pixels);
                return Upload::Region(self.places[&key]);
            }
            // A replacement at a different size invalidates its slot, and
            // reclaiming one hole is not worth a second packer: repack.
            self.entries.remove(at);
            self.entries.push(Decoded {
                key,
                width,
                height,
                pixels: pixels.to_vec(),
            });
            return if self.repack() {
                Upload::Rebuilt
            } else {
                self.remove(key);
                Upload::Refused
            };
        }
        self.entries.push(Decoded {
            key,
            width,
            height,
            pixels: pixels.to_vec(),
        });
        // The common path appends into the standing packing without moving
        // anything already placed.
        if let Some(rect) = self.extend(width, height) {
            self.places.insert(key, rect);
            return Upload::Region(rect);
        }
        if self.repack() {
            Upload::Rebuilt
        } else {
            self.remove(key);
            Upload::Refused
        }
    }

    fn remove(&mut self, key: ImageKey) {
        self.entries.retain(|e| e.key != key);
        let _ = self.repack();
    }

    /// Try to place one more image into the standing shelves without
    /// disturbing them. `None` means the atlas has to repack (and perhaps
    /// grow).
    fn extend(&mut self, width: u32, height: u32) -> Option<[u32; 4]> {
        let mut shelves = shelves_of(&self.places);
        place(&mut shelves, width, height, self.side)
    }

    /// Re-place every entry from scratch, growing the side until it fits or
    /// [`MAX_SIDE`] refuses. False leaves the store without a solution for
    /// the newest entry, and the caller must drop it.
    fn repack(&mut self) -> bool {
        let mut side = self.side;
        loop {
            let mut shelves: Vec<Shelf> = Vec::new();
            let mut places = HashMap::new();
            let mut fits = true;
            for entry in &self.entries {
                match place(&mut shelves, entry.width, entry.height, side) {
                    Some(rect) => {
                        places.insert(entry.key, rect);
                    }
                    None => {
                        fits = false;
                        break;
                    }
                }
            }
            if fits {
                self.side = side;
                self.places = places;
                return true;
            }
            if side >= MAX_SIDE {
                return false;
            }
            side *= 2;
        }
    }
}

/// One shelf: a horizontal strip of the atlas.
struct Shelf {
    y: u32,
    height: u32,
    x: u32,
}

/// First fit across the standing shelves, then a new shelf below them.
fn place(shelves: &mut Vec<Shelf>, width: u32, height: u32, side: u32) -> Option<[u32; 4]> {
    let (w, h) = (width + GUTTER, height + GUTTER);
    for shelf in shelves.iter_mut() {
        if h <= shelf.height && shelf.x + w <= side {
            let rect = [shelf.x, shelf.y, width, height];
            shelf.x += w;
            return Some(rect);
        }
    }
    let y = shelves.last().map_or(0, |s| s.y + s.height);
    if y + h <= side && w <= side {
        shelves.push(Shelf { y, height: h, x: w });
        return Some([0, y, width, height]);
    }
    None
}

/// Reconstruct the shelf cursors from the standing placements, so
/// [`ImageStore::extend`] can append without the store carrying mutable
/// packer state that a repack would have to keep coherent.
fn shelves_of(places: &HashMap<ImageKey, [u32; 4]>) -> Vec<Shelf> {
    let mut shelves: Vec<Shelf> = Vec::new();
    for [x, y, w, h] in places.values() {
        match shelves.iter_mut().find(|s| s.y == *y) {
            Some(shelf) => {
                shelf.x = shelf.x.max(x + w + GUTTER);
                shelf.height = shelf.height.max(h + GUTTER);
            }
            None => shelves.push(Shelf {
                y: *y,
                height: h + GUTTER,
                x: x + w + GUTTER,
            }),
        }
    }
    shelves.sort_by_key(|s| s.y);
    shelves
}

/// The atlas texture at `side`, and its view. `Rgba8Unorm` on purpose; the
/// module docs own the reasoning.
#[must_use]
pub(crate) fn texture(device: &gpu::Device, side: u32) -> (gpu::Texture, gpu::TextureView) {
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("canvas images"),
        size: gpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::Rgba8Unorm,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&gpu::TextureViewDescriptor::default());
    (texture, view)
}

/// Write one image's texels into its region of the atlas texture.
pub(crate) fn write_region(
    queue: &gpu::Queue,
    texture: &gpu::Texture,
    rect: [u32; 4],
    pixels: &[u8],
) {
    let [x, y, w, h] = rect;
    queue.write_texture(
        gpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: gpu::Origin3d { x, y, z: 0 },
            aspect: gpu::TextureAspect::All,
        },
        pixels,
        gpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        gpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(width: u32, height: u32, seed: u8) -> Vec<u8> {
        (0..width * height * 4)
            .map(|i| (i as u8).wrapping_add(seed))
            .collect()
    }

    /// The flatten and the uploader hash independently; the key is only an
    /// identity if the function is deterministic and name-sensitive.
    #[test]
    fn keys_are_stable_and_distinct() {
        assert_eq!(ImageKey::of("logo.png"), ImageKey::of("logo.png"));
        assert_ne!(ImageKey::of("logo.png"), ImageKey::of("logo2.png"));
        // The FNV-1a offset basis is the empty string's hash, so the
        // constant pair cannot drift without this noticing.
        assert_eq!(ImageKey::of("").0, 0xcbf2_9ce4_8422_2325);
    }

    /// The shader's switch is written against these numbers; a renumbered
    /// enum would letterbox where the document said crop.
    #[test]
    fn the_fit_indices_are_pinned() {
        assert_eq!(Fit::Fill.index(), 0.0);
        assert_eq!(Fit::Contain.index(), 1.0);
        assert_eq!(Fit::Cover.index(), 2.0);
        assert_eq!(Fit::None.index(), 3.0);
        assert_eq!(Fit::ScaleDown.index(), 4.0);
    }

    /// The rows an image fill writes, and nothing else: rows 2 and 4 are
    /// the renderer's and stay zero until the key resolves.
    #[test]
    fn a_fill_writes_exactly_its_own_rows() {
        let mut rec = PaintRec::default();
        rec.words[0] = [1.0, 2.0, 3.0, 4.0];
        ImageFill {
            key: ImageKey::of("a.png"),
            fit: Fit::Cover,
            position: [1.0, 0.5],
            tile: true,
            opacity: 0.5,
        }
        .write(&mut rec);
        assert_eq!(rec.words[0], [1.0, 2.0, 3.0, 4.0], "borders untouched");
        assert_eq!(rec.words[1], [KIND_IMAGE, 0.0, 0.5, 0.0]);
        assert_eq!(rec.words[2], [0.0; 4], "the atlas rect is the renderer's");
        assert_eq!(rec.words[3], [2.0, 1.0, 0.5, 1.0]);
        assert_eq!(rec.words[4], [0.0; 4], "the natural size is the renderer's");
    }

    #[test]
    fn entries_land_disjoint_and_inside_the_atlas() {
        let mut store = ImageStore::new();
        let sizes = [(64, 48), (300, 20), (64, 64), (500, 400), (16, 16)];
        for (i, (w, h)) in sizes.iter().enumerate() {
            let up = store.insert(ImageKey(i as u64), *w, *h, &rgba(*w, *h, i as u8));
            assert!(matches!(up, Upload::Region(_)), "{i}: {up:?}");
        }
        let rects: Vec<[u32; 4]> = (0..sizes.len())
            .map(|i| {
                let placed = store.placed(ImageKey(i as u64)).expect("placed");
                let side = store.side() as f32;
                [
                    (placed.uv[0] * side) as u32,
                    (placed.uv[1] * side) as u32,
                    (placed.uv[2] * side) as u32,
                    (placed.uv[3] * side) as u32,
                ]
            })
            .collect();
        for rect in &rects {
            assert!(
                rect[2] <= store.side() && rect[3] <= store.side(),
                "{rect:?}"
            );
        }
        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn placed_reports_uv_and_natural_size() {
        let mut store = ImageStore::new();
        store.insert(ImageKey(1), 64, 48, &rgba(64, 48, 0));
        let placed = store.placed(ImageKey(1)).expect("placed");
        assert_eq!(placed.natural, [64, 48]);
        let side = INITIAL_SIDE as f32;
        assert_eq!(placed.uv, [0.0, 0.0, 64.0 / side, 48.0 / side]);
        assert_eq!(store.placed(ImageKey(2)), None, "an unknown key is None");
    }

    /// Filling past the initial side grows the atlas and repacks; every
    /// standing entry survives the move.
    #[test]
    fn growth_repacks_and_keeps_every_entry() {
        let mut store = ImageStore::new();
        // 600x400 images: one per shelf, two shelves fill 1024, so the
        // third insert has to grow.
        for i in 0..3_u64 {
            store.insert(ImageKey(i), 600, 400, &rgba(600, 400, i as u8));
        }
        assert_eq!(store.side(), 2 * INITIAL_SIDE);
        for i in 0..3_u64 {
            assert!(store.placed(ImageKey(i)).is_some(), "{i} survived");
        }
    }

    /// The growth path reports `Rebuilt`, which is the caller's cue to
    /// recreate the texture and write every region again.
    #[test]
    fn the_insert_that_grows_says_rebuilt() {
        let mut store = ImageStore::new();
        assert!(matches!(
            store.insert(ImageKey(1), 600, 400, &rgba(600, 400, 1)),
            Upload::Region(_)
        ));
        assert!(matches!(
            store.insert(ImageKey(2), 600, 400, &rgba(600, 400, 2)),
            Upload::Region(_),
        ));
        assert!(matches!(
            store.insert(ImageKey(3), 600, 400, &rgba(600, 400, 3)),
            Upload::Rebuilt
        ));
    }

    #[test]
    fn an_impossible_image_is_refused_and_changes_nothing() {
        let mut store = ImageStore::new();
        store.insert(ImageKey(1), 64, 64, &rgba(64, 64, 0));
        assert_eq!(store.insert(ImageKey(2), MAX_SIDE, 2, &[]), Upload::Refused);
        assert_eq!(
            store.insert(ImageKey(3), 10, 10, &rgba(5, 5, 0)),
            Upload::Refused,
            "a pixel buffer that does not match its size is refused"
        );
        assert_eq!(store.side(), INITIAL_SIDE);
        assert!(store.placed(ImageKey(1)).is_some());
        assert!(store.placed(ImageKey(2)).is_none());
    }

    #[test]
    fn replacing_same_size_rewrites_in_place_and_unchanged_is_free() {
        let mut store = ImageStore::new();
        let first = store.insert(ImageKey(1), 32, 32, &rgba(32, 32, 0));
        let Upload::Region(rect) = first else {
            panic!("{first:?}");
        };
        assert_eq!(
            store.insert(ImageKey(1), 32, 32, &rgba(32, 32, 0)),
            Upload::Unchanged
        );
        assert_eq!(
            store.insert(ImageKey(1), 32, 32, &rgba(32, 32, 9)),
            Upload::Region(rect),
            "same size lands in the same slot"
        );
        assert_eq!(
            store.insert(ImageKey(1), 64, 16, &rgba(64, 16, 0)),
            Upload::Rebuilt,
            "a new size cannot reuse the slot"
        );
        assert_eq!(store.placed(ImageKey(1)).expect("placed").natural, [64, 16]);
    }

    /// `regions` is what a rebuild writes; it must cover every entry with
    /// the bytes that entry holds.
    #[test]
    fn regions_cover_every_entry() {
        let mut store = ImageStore::new();
        store.insert(ImageKey(1), 8, 8, &rgba(8, 8, 1));
        store.insert(ImageKey(2), 4, 4, &rgba(4, 4, 2));
        let regions: Vec<_> = store.regions().collect();
        assert_eq!(regions.len(), 2);
        for (rect, pixels) in regions {
            assert_eq!(pixels.len(), (rect[2] * rect[3] * 4) as usize);
        }
    }
}
