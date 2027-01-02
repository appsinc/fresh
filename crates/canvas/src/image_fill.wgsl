// The image-fill half of the canvas shader, appended to canvas.wgsl at
// build time (WGSL module-scope declarations are order-independent, so
// `shade` over there calls `image_at` here).
//
// Paint kind 4 (see `scene::PaintRec`'s table): row 2 is the image's atlas
// rect, row 3 is fit, position and tile, row 4 its natural size in canvas
// units. Rows 2 and 4 are written by the renderer at upload, once the key's
// bytes have arrived; both zero means "not uploaded yet" and `image_at`
// returns transparent, which leaves the node's plain fill as the loading
// state.

// The shared image atlas. One texture for every image fill, so the whole
// scene stays one draw call per blend run; `images.rs` owns the packing.
// `Rgba8Unorm`, so a sample arrives as encoded sRGB with straight alpha,
// the same space the fill and gradient colours travel in until the single
// linearisation at the end of `shade`.
@group(0) @binding(4) var image_atlas: texture_2d<f32>;

// The image fill's colour at this fragment, straight alpha, encoded sRGB.
//
// CSS background semantics throughout: the fit scales the image's natural
// size into the box like `background-size` (fill, contain, cover, none,
// scale-down), the position fractions place the scaled image like a
// `background-position` percentage pair (offset = (box - image) * p), and
// tiling repeats at the scaled size like `background-repeat`. Outside the
// image, and before the bytes arrive, the answer is transparent: the
// caller's composite then shows the fill beneath, which is both CSS's
// answer and the documented loading state.
fn image_at(rec: PaintRec, local: vec2<f32>, half_size: vec2<f32>, scale: f32) -> vec4<f32> {
    // Natural size arrives in canvas units (one image texel is one CSS
    // pixel at 100% zoom), so it scales with the view like every length.
    let natural = rec.words[4].xy * scale;
    if natural.x <= 0.0 || natural.y <= 0.0 {
        return vec4<f32>(0.0);
    }
    let box_size = 2.0 * half_size;
    let fit = rec.words[3].x;
    var dest = box_size;
    if fit > 0.5 && fit < 1.5 {
        // contain: the largest size that fits entirely.
        dest = natural * min(box_size.x / natural.x, box_size.y / natural.y);
    } else if fit > 1.5 && fit < 2.5 {
        // cover: the smallest size that covers the box.
        dest = natural * max(box_size.x / natural.x, box_size.y / natural.y);
    } else if fit > 2.5 && fit < 3.5 {
        // none: the natural size.
        dest = natural;
    } else if fit > 3.5 {
        // scale-down: natural, shrunk to fit when it would not.
        dest = natural * min(1.0, min(box_size.x / natural.x, box_size.y / natural.y));
    }
    // Into the image's own 0..1, via the position fractions.
    let p = local + half_size;
    let offset = (box_size - dest) * rec.words[3].yz;
    var t = (p - offset) / max(dest, vec2<f32>(1e-4));
    if rec.words[3].w > 0.5 {
        t = fract(t);
    } else if t.x < 0.0 || t.x > 1.0 || t.y < 0.0 || t.y > 1.0 {
        return vec4<f32>(0.0);
    }
    // Into the atlas, clamped half a texel inside the entry so linear
    // filtering cannot read the neighbour across the gutter.
    let r = rec.words[2];
    let atlas_size = vec2<f32>(textureDimensions(image_atlas));
    let half_texel = 0.5 / atlas_size;
    let uv = clamp(mix(r.xy, r.zw, t), r.xy + half_texel, r.zw - half_texel);
    // Level 0 explicitly: a tiled wrap makes the implicit-derivative form
    // discontinuous at the seam, and the atlas has one mip anyway.
    var col = textureSampleLevel(image_atlas, atlas_sampler, uv, 0.0);
    // Optional non-destructive GPU photo grade attached via ExtraRec (@binding(5)).
    if rec.words[11].y > 0.5 {
        let e = extras[u32(round(rec.words[11].y)) - 1u];
        let g = array<vec4<f32>, 12>(
            e.words[0], e.words[1], e.words[2], e.words[3],
            e.words[4], e.words[5], e.words[6], e.words[7],
            e.words[8], e.words[9], e.words[10], e.words[11],
        );
        col = apply_photo_grade(col, clamp(t, vec2<f32>(0.0), vec2<f32>(1.0)), g);
    }
    return col;
}
