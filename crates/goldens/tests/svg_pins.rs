//! The recoloured svg, pinned by value (0045).
//!
//! The image cases diff fit arithmetic against Chrome; this pins the other
//! half of the svg story: a `currentColor` icon rasterised through
//! `rune-svg` with a resolved fill reaches the target as **exactly** that
//! hex, through the same `upload_image` and textured-quad path the
//! desktop's svg nodes take. Value-pinned rather than Chrome-diffed
//! because the reference here is the resolved colour itself: the exact
//! path promises the byte, and "close enough" is not a thing a recolour
//! can be (the same stance `a_flat_fill_is_not_de_gammaed` takes).
//!
//! The icon is an axis-aligned rect drawn at the raster's own texel size,
//! so almost every pixel is either the background or the fill; up to 12
//! pixels of edge anti-aliasing are tolerated, the stability bar across
//! Metal and llvmpipe.

use goldens::offscreen;

/// The fill the classes would resolve: `fill-[#17C964]`.
const FILL: [u8; 4] = [0x17, 0xC9, 0x64, 0xFF];

#[test]
fn a_current_color_icon_rasterises_as_the_resolved_hex() {
    let gpu = offscreen::gpu().expect("a GPU");

    // The icon: a hollow-root, currentColor icon the way every icon
    // library ships one. Rasterised exactly as the desktop does it: the
    // resolved fill as `current_color`, at rune-svg's double-density size.
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" fill="none"><rect x="4" y="4" width="8" height="8" fill="currentColor"/></svg>"##;
    let options = rune_svg::SvgOptions {
        current_color: FILL,
        ..rune_svg::SvgOptions::default()
    };
    let (iw, ih) = rune_svg::preflight_svg_dimensions(svg, &options).expect("a size");
    assert_eq!((iw, ih), (32, 32), "double density of a 16px icon");
    let (w, h, _, pixels) = rune_svg::render_svg_rgba(svg, iw.max(ih), &options).expect("a raster");

    let mut scene = canvas::Scene::new();
    scene.push(canvas::Node {
        // At the raster's own texel size, so sampling is 1:1 and the pin
        // is about colour, not about a resampling filter.
        rect: [16.0, 16.0, w as f32, h as f32],
        fill: [0.0, 0.0, 0.0, 0.0],
        image: Some(canvas::ImageFill {
            key: canvas::ImageKey::of("svg/pin"),
            fit: canvas::Fit::Fill,
            position: [0.5, 0.5],
            tile: false,
            opacity: 1.0,
        }),
        ..canvas::Node::default()
    });

    let uploads = [canvas::ImageUpload {
        key: "svg/pin",
        width: w,
        height: h,
        pixels: &pixels,
    }];
    let shown = offscreen::render_full(&gpu, &scene, 64, 64, [1.0, 1.0, 1.0, 1.0], None, &uploads)
        .expect("a render");

    let mut exact = 0usize;
    let mut background = 0usize;
    let mut other = 0usize;
    for px in shown.pixels.chunks(4) {
        if px[0] == FILL[0] && px[1] == FILL[1] && px[2] == FILL[2] {
            exact += 1;
        } else if px[0] == 255 && px[1] == 255 && px[2] == 255 {
            background += 1;
        } else {
            other += 1;
        }
    }
    // The rect covers 8 of 16 CSS px, 16 of 32 texels: 256 pixels at 1:1.
    assert_eq!(
        exact, 256,
        "the resolved fill reaches the target unchanged: {exact} exact px, {other} other",
    );
    assert!(
        other <= 12,
        "everything else is background or inside the AA budget: {other} stray px",
    );
    assert_eq!(exact + background + other, 64 * 64);
}
