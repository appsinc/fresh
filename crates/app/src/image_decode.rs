//! Asset bytes to straight RGBA8, by extension.
//!
//! The one place the desktop decodes an image. The pipeline's closed
//! content-type list (png, jpg, gif, webp, svg) is wider than what this
//! build can decode: gif and webp come back `None` and their nodes keep
//! the renderer's documented loading state, the plain fill. Stated here
//! rather than silently dropped; the decoders are first-party Rune crates
//! and the two gaps close when rune-codecs' gif module and a webp decoder
//! are wired, not by changing this seam.
//!
//! SVG rasterises at its intrinsic size through `rune-svg`, the strategy
//! `0005-canvas-renderer.md` names ("rasterize SVG subtrees to texture and
//! move on"). Re-rasterising at zoom buckets is an open sharpness
//! refinement, not a correctness gap: the canvas samples the texture with
//! the same filtering every other image gets.

/// Ceilings for a decode: an asset is capped at 10 MiB by the pipeline,
/// and a decoded surface larger than 8192 on a side could not enter the
/// renderer's atlas anyway.
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_BYTES: usize = 10 * 1024 * 1024;

/// Decode `bytes` for the asset `name`, routing on its extension.
///
/// `None` is "this build cannot draw it", which the caller records so the
/// decode is not retried on every scan.
pub(crate) fn decode(name: &str, bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let ext = name.rsplit_once('.').map(|(_, e)| e)?;
    match ext {
        "png" => {
            let limits = rune_codecs::DecodeLimits::new(MAX_SIDE, MAX_SIDE, MAX_PIXELS, MAX_BYTES);
            let decoded = rune_codecs::png::decode_rgba8(bytes, limits).ok()?;
            Some((decoded.info.width, decoded.info.height, decoded.pixels))
        }
        "jpg" | "jpeg" => {
            let limits = rune_jpeg::DecodeLimits::new(MAX_SIDE, MAX_SIDE, MAX_PIXELS, MAX_BYTES);
            let decoded = rune_jpeg::decode_rgba8(bytes, limits).ok()?;
            Some((decoded.info.width, decoded.info.height, decoded.pixels))
        }
        // An uploaded `.svg` asset rasterises with rune-svg's own default
        // ink; a pasted svg *node* goes through [`rasterise`] below with the
        // colour its classes resolved to (`crate::svg_raster`).
        "svg" => rasterise(bytes, [0, 0, 0, 255]),
        _ => None,
    }
}

/// Rasterise SVG source at double density with a resolved `currentColor`.
///
/// The preflight reports rune-svg's 2x raster size, and that is the size we
/// keep: double-density texels are what keeps a vector crisp on a retina
/// canvas, and the node's box comes from its classes, not from the texture.
pub(crate) fn rasterise(bytes: &[u8], current: [u8; 4]) -> Option<(u32, u32, Vec<u8>)> {
    let options = rune_svg::SvgOptions {
        current_color: current,
        ..rune_svg::SvgOptions::default()
    };
    let (iw, ih) = rune_svg::preflight_svg_dimensions(bytes, &options).ok()?;
    let px = iw.max(ih).clamp(1, MAX_SIDE);
    let (w, h, _, rgba) = rune_svg::render_svg_rgba(bytes, px, &options).ok()?;
    Some((w, h, rgba))
}

#[cfg(test)]
mod tests {
    /// A PNG round-trips through the same encoder the export path uses,
    /// which is what proves the decoder reads what this app writes.
    #[test]
    fn a_png_round_trips() {
        let image = canvas::image::Image {
            width: 2,
            height: 2,
            pixels: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
            ],
        };
        let bytes = image.to_png();
        let (w, h, pixels) = super::decode("x.png", &bytes).expect("decodes");
        assert_eq!((w, h), (2, 2));
        assert_eq!(pixels, image.pixels);
    }

    /// An SVG rasterises at rune-svg's double-density size, aspect kept.
    #[test]
    fn an_svg_rasterises() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="#2563EB"/></svg>"##;
        let (w, h, pixels) = super::decode("x.svg", svg).expect("rasterises");
        assert_eq!((w, h), (16, 8));
        assert_eq!(&pixels[0..4], &[0x25, 0x63, 0xEB, 0xFF]);
    }

    /// The two formats this build cannot draw say so instead of guessing.
    #[test]
    fn webp_and_gif_refuse_quietly() {
        assert!(super::decode("x.webp", &[0; 16]).is_none());
        assert!(super::decode("x.gif", &[0; 16]).is_none());
    }
}
