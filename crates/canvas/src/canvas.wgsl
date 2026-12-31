// The canvas pipeline: one instanced rounded rectangle per node.
//
// Reads the words of rune-paint's 128-byte Instance that we currently own:
// rect, radii, fill, border, params[0] as the border width, params[1] as the
// kind, params[2] as the rotation (Rune's shadow sigma, unused on both sides
// of ours), and clip as the rectangle an overflow-hidden ancestor cuts this
// node to (all zeroes is "no clip", the ABI's own encoding). fade arrives as
// an attribute because the ABI is fixed, and is deliberately unread.
//
// Pan and zoom are entirely in `view.transform`, so a viewport change is one
// uniform write and never a vertex-buffer rebuild.

struct View {
    // canvas→pixel scale xy, then translate xy (the slot origin is folded in)
    transform: vec4<f32>,
    // target size xy, then the slot's size xy
    viewport: vec4<f32>,
    // [0] = 1.0 when the target encodes sRGB on write
    flags: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
// The glyph atlas: one byte of coverage per pixel. Bound always, even when the
// scene has no text, because a pipeline's bind group layout is fixed and a
// conditional binding would mean two pipelines.
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
// Per-instance paint words, row-for-row beside the instance buffer: the
// values the fixed 128-byte ABI has no room for. Row 0 is border widths
// (top, right, bottom, left, canvas units); rows 1 to 5 belong to gradients
// and rows 6 to 11 to shadows, per the layout table on `scene::PaintRec`.
struct PaintRec {
    words: array<vec4<f32>, 12>,
}
@group(0) @binding(3) var<storage, read> paint: array<PaintRec>;

struct In {
    @location(0) rect: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) border: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) uv: vec4<f32>,
    @location(6) clip: vec4<f32>,
    @location(7) fade: vec4<u32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    // Position within the rectangle, in pixels, for the distance field.
    @location(0) local: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    // Per-corner radii in pixels: top-left, top-right, bottom-right,
    // bottom-left, matching rune-paint's own shader.
    @location(2) radii: vec4<f32>,
    @location(3) border_width: f32,
    @location(4) fill: vec4<f32>,
    @location(5) border: vec4<f32>,
    // Where in the atlas this quad samples from, and whether it does at all.
    @location(6) uv: vec2<f32>,
    @location(7) kind: f32,
    // The clip rect in target pixels, so the fragment can test its own
    // position against it. Zero extent means unclipped.
    @location(8) clip: vec4<f32>,
    // Which paint record this quad reads. Flat: one instance, one record.
    @location(9) @interpolate(flat) paint_index: u32,
}

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) instance: u32, in: In) -> Out {
    // A triangle strip: (0,0) (1,0) (0,1) (1,1).
    let corner = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));

    let scale = view.transform.xy;
    let translate = view.transform.zw;

    let size_px = in.rect.zw * scale;

    // Rotation about the rect's own centre, in canvas units, before the view
    // transform: params.z carries the composed angle in radians, clockwise
    // positive like CSS in this y-down space. The *position* turns while
    // `local` below stays in the unrotated frame: interpolation is linear,
    // so the fragment's distance field never has to know the quad turned.
    let angle = in.params.z;
    let centre = in.rect.xy + in.rect.zw * 0.5;
    let offset = (corner - vec2<f32>(0.5)) * in.rect.zw;
    let c = cos(angle);
    let s = sin(angle);
    let turned = vec2<f32>(offset.x * c - offset.y * s, offset.x * s + offset.y * c);
    let at_px = (centre + turned) * scale + translate;

    // Pixels to clip space. y is flipped because the target's origin is top-left.
    let ndc = at_px / view.viewport.xy * 2.0 - 1.0;

    var out: Out;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.half_size = size_px * 0.5;
    out.local = (corner - 0.5) * size_px;
    // Radii are in canvas units, so they scale with zoom like everything else,
    // and none can exceed half the shorter side.
    let radius_cap = min(out.half_size.x, out.half_size.y);
    out.radii = min(in.radii * scale.x, vec4<f32>(radius_cap));
    out.border_width = in.params.x * scale.x;
    out.fill = in.fill;
    out.border = in.border;
    // The atlas rect spans the quad, so the corner picks the texel.
    out.uv = mix(in.uv.xy, in.uv.zw, corner);
    out.kind = in.params.y;
    // The clip arrives in canvas units and the fragment compares against its
    // own pixel position, so it goes through the same transform the quad did.
    out.clip = vec4<f32>(in.clip.xy * scale + translate, in.clip.zw * scale + translate);
    // instance_index starts at the draw call's first_instance, which is
    // exactly the run's offset into the shared buffers.
    out.paint_index = instance;
    return out;
}

// Signed distance to a rounded rectangle, negative inside. Each fragment picks
// the radius of the quadrant it sits in: local y grows downward, so negative y
// is the top row and negative x the left column.
fn rounded_box(local: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    var radius = radii.x;
    if local.x < 0.0 {
        radius = select(radii.x, radii.w, local.y > 0.0);
    } else {
        radius = select(radii.y, radii.z, local.y > 0.0);
    }
    let q = abs(local) - half_size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// Coverage against the clip rect: one antialiased pixel at its edge, the same
// treatment the box's own rim gets, so a cut edge does not stair-step where
// the box edge beside it would not. A zero-extent rect is "no clip"; the
// flatten never emits an empty one, it skips the node instead.
fn clip_coverage(clip: vec4<f32>, at: vec2<f32>) -> f32 {
    if clip.z <= clip.x || clip.w <= clip.y {
        return 1.0;
    }
    let d = max(max(clip.x - at.x, at.x - clip.z), max(clip.y - at.y, at.y - clip.w));
    return 1.0 - smoothstep(-0.5, 0.5, d);
}

// ---- Shadows: the analytic rounded-rectangle Gaussian ---------------------
//
// Evan Wallace's technique: along x a closed-form 1D Gaussian integral via an
// erf approximation, along y a numerical integral of four Gaussian-weighted
// samples. Sigma is the CSS blur radius halved, converted to pixels by the
// caller. Self-contained on purpose: nothing below reads these unless a
// shadow row is set, so a zero paint record paints what it always painted.

// The normalised Gaussian, for the y-axis samples.
fn shadow_gaussian(x: f32, sigma: f32) -> f32 {
    let pi = 3.141592653589793;
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (sqrt(2.0 * pi) * sigma);
}

// Abramowitz-Stegun's four-term erf approximation, both ends at once.
fn shadow_erf(x: vec2<f32>) -> vec2<f32> {
    let s = sign(x);
    let a = abs(x);
    var r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r = r * r;
    return s - s / (r * r);
}

// The blurred coverage of one row of the rounded box: the exact integral of
// the Gaussian across the row's horizontal extent, whose half-width shrinks
// as the row enters the corner circle.
fn shadow_row(x: f32, y: f32, sigma: f32, corner: f32, half_size: vec2<f32>) -> f32 {
    let delta = min(half_size.y - corner - abs(y), 0.0);
    let curved = half_size.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    let integral = 0.5 + 0.5 * shadow_erf((vec2<f32>(x) + vec2<f32>(-curved, curved)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}

// Blurred coverage of a rounded box of `half_size` centred at the origin,
// sampled at `point`, all in pixels. The corner radius is the quadrant's,
// picked the way `rounded_box` picks it, and clamped so the geometry stays a
// box. Sigma has a small floor so a zero-blur shadow is a sharp edge with
// one pixel of softness rather than a division by zero.
fn shadow_mask(point: vec2<f32>, half_size: vec2<f32>, sigma: f32, radii: vec4<f32>) -> f32 {
    if half_size.x <= 0.0 || half_size.y <= 0.0 {
        return 0.0;
    }
    var corner = radii.y;
    if point.x < 0.0 {
        corner = select(radii.x, radii.w, point.y > 0.0);
    } else {
        corner = select(radii.y, radii.z, point.y > 0.0);
    }
    corner = min(corner, min(half_size.x, half_size.y));
    let s = max(sigma, 0.35);

    // The Gaussian is effectively zero past three sigma, so integrate y over
    // the part of that window the box actually covers.
    let low = point.y - half_size.y;
    let high = point.y + half_size.y;
    let start = clamp(-3.0 * s, low, high);
    let end = clamp(3.0 * s, low, high);

    // Eight midpoint samples. Evan Wallace ships four; the extra four cost
    // a handful of ALU on shadow fragments alone and halve the integration
    // step, which is what lets the inset golden meet the Chrome bar honestly
    // instead of by widening a tolerance.
    let step = (end - start) / 8.0;
    var y = start + step * 0.5;
    var value = 0.0;
    for (var i = 0; i < 8; i++) {
        value += shadow_row(point.x, point.y - y, s, corner, half_size) * shadow_gaussian(y, s) * step;
        y += step;
    }
    return clamp(value, 0.0, 1.0);
}

// One inner shadow layer composited over `colour` (straight alpha, sRGB
// values, the space the fill arrives in). `geom` is offset xy, sigma, spread
// in canvas units; a zero-alpha tint is the absent layer.
fn inner_shadow_layer(
    colour: vec4<f32>,
    geom: vec4<f32>,
    tint: vec4<f32>,
    local: vec2<f32>,
    half_size: vec2<f32>,
    radii: vec4<f32>,
    scale: f32,
) -> vec4<f32> {
    if tint.a <= 0.0 {
        return colour;
    }
    let inner_half = max(half_size - vec2<f32>(geom.w * scale), vec2<f32>(0.0));
    let inner_radii = max(radii - vec4<f32>(geom.w * scale), vec4<f32>(0.0));
    let covered = shadow_mask(local - geom.xy * scale, inner_half, geom.z * scale, inner_radii);
    let sa = tint.a * (1.0 - covered);
    let out_a = sa + colour.a * (1.0 - sa);
    let rgb = (tint.rgb * sa + colour.rgb * colour.a * (1.0 - sa)) / max(out_a, 0.00001);
    return vec4<f32>(rgb, out_a);
}

// ---- End shadows ----------------------------------------------------------

// The exact piecewise sRGB EOTF, not `pow(2.2)`.
//
// The approximation was wrong by up to 9/255, and worst in the dark end:
// `#18181B` reached an export as `#111114`, which is a designer's token
// altered on its way into their own repository. The hardware encodes with
// the exact curve, so the decode has to match it (`0038-srgb-exact`).
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// The whole fragment, shared by both entry points below. Returns straight
// (non-premultiplied) alpha, in linear light when the target encodes sRGB on
// write and in sRGB when it does not, exactly as `fs` always has.
fn shade(in: Out) -> vec4<f32> {
    // The clip cuts glyphs and boxes alike: text inside an overflow-hidden
    // frame is content like any other.
    let clipped = clip_coverage(in.clip, in.position.xy);
    if clipped <= 0.0 {
        discard;
    }

    // **A glyph is the same quad with its coverage sampled rather than
    // computed.** Text on its own pass would be text that cannot interleave
    // with the boxes it sits inside, so it rides this pipeline and branches
    // here. `KIND_GLYPH` is 2.0 in rune-paint's ABI; the comparison is a range
    // because these arrive as floats.
    if in.kind > 1.5 && in.kind < 2.5 {
        let coverage = textureSample(atlas, atlas_sampler, in.uv).r;
        if coverage <= 0.0 {
            discard;
        }
        let glyph_rgb = select(
            in.fill.rgb,
            srgb_to_linear(in.fill.rgb),
            view.flags.x > 0.5,
        );
        return vec4<f32>(glyph_rgb, in.fill.a * coverage * clipped);
    }

    // ---- Shadows: a drop-shadow quad shades the Gaussian and returns -----
    // Row 6 marks it: the quad's rect is the shadowed box expanded by `pad`
    // (row 6 z, canvas units) so the falloff has room, and the inner box is
    // recovered here by shrinking the quad back. Sigma rides in row 6 y.
    let shadow_word = paint[in.paint_index].words[6];
    if shadow_word.x > 0.5 {
        let scale = view.transform.x;
        let inner_half = in.half_size - vec2<f32>(shadow_word.z * scale);
        let mask = shadow_mask(in.local, inner_half, shadow_word.y * scale, in.radii);
        if mask * clipped <= 0.0 {
            discard;
        }
        let shadow_rgb = select(
            in.fill.rgb,
            srgb_to_linear(in.fill.rgb),
            view.flags.x > 0.5,
        );
        return vec4<f32>(shadow_rgb, in.fill.a * mask * clipped);
    }
    // ---- End shadows ------------------------------------------------------

    let d = rounded_box(in.local, in.half_size, in.radii);

    // One pixel of analytic coverage at the outer edge. Without this a zoomed
    // canvas shows stair-stepped corners, which reads as a rendering bug rather
    // than a sampling choice.
    let coverage = 1.0 - smoothstep(-0.5, 0.5, d);
    if coverage <= 0.0 {
        discard;
    }

    var colour = in.fill;
    // ---- Shadows: inner layers shade the node's own fragment -------------
    // Rows 7 to 10, two layers, composited over the fill before the border:
    // inside the box, darkening toward the edges, source-over in the same
    // sRGB values the fill arrives in (which is where a browser composites
    // box-shadow too). A zero-alpha layer is absent, so a zero record leaves
    // the fill untouched.
    colour = inner_shadow_layer(
        colour,
        paint[in.paint_index].words[7],
        paint[in.paint_index].words[8],
        in.local,
        in.half_size,
        in.radii,
        view.transform.x,
    );
    colour = inner_shadow_layer(
        colour,
        paint[in.paint_index].words[9],
        paint[in.paint_index].words[10],
        in.local,
        in.half_size,
        in.radii,
        view.transform.x,
    );
    // ---- End shadows ------------------------------------------------------
    // Border widths per side (top, right, bottom, left), canvas units in the
    // paint record, scaled to pixels here like every other length. The
    // border region is the gap between the outer box and an inner rounded
    // box inset by each side's width, the way CSS draws uneven borders:
    // with four equal widths the inner box is the uniform inset, and its
    // distance field equals the old `d + width` ring exactly, so the
    // uniform case is pixel-identical to what this shader always drew.
    let bw = paint[in.paint_index].words[0] * view.transform.x;
    if bw.x > 0.0 || bw.y > 0.0 || bw.z > 0.0 || bw.w > 0.0 {
        let inner_offset = vec2<f32>((bw.w - bw.y) * 0.5, (bw.x - bw.z) * 0.5);
        let inner_half = max(
            in.half_size - vec2<f32>((bw.w + bw.y) * 0.5, (bw.x + bw.z) * 0.5),
            vec2<f32>(0.0),
        );
        // Each inner corner loses the larger of its two adjacent widths,
        // CSS's circular approximation of the elliptical inner edge.
        let inner_radii = max(
            in.radii - vec4<f32>(max(bw.x, bw.w), max(bw.x, bw.y), max(bw.z, bw.y), max(bw.z, bw.w)),
            vec4<f32>(0.0),
        );
        let inner = rounded_box(in.local - inner_offset, inner_half, inner_radii);
        let on_border = smoothstep(-0.5, 0.5, inner);
        // `colour`, not `in.fill`: the border sits over the inner-shadowed
        // fill (a one-word shadow edit; identical when no shadow rows are
        // set, because colour is then exactly in.fill).
        colour = mix(colour, in.border, on_border);
    }

    // `Instance.fill` is **sRGB**, because that is what every caller writes:
    // `#2563EB` straight off a design token.
    //
    // An sRGB target encodes linear -> sRGB on write, so the shader has to hand
    // it *linear* and let the hardware put the gamma back. A plain Unorm target
    // encodes nothing, so the sRGB value goes through untouched.
    //
    // These two branches were the wrong way round. It is invisible on white and
    // on near-black, and it is exactly a de-gamma everywhere else: a measured
    // `#2563EB` came back `#0420D5` in a `--snap` capture, while Rune's own
    // chrome in the same image was pixel-exact.
    let rgb = select(colour.rgb, srgb_to_linear(colour.rgb), view.flags.x > 0.5);
    return vec4<f32>(rgb, colour.a * coverage * clipped);
}

// The normal (source-over) pipelines: straight alpha, blended by the
// fixed-function `ALPHA_BLENDING` state. Untouched by the blend-mode work so
// the common case stays byte-identical to what it drew before.
@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return shade(in);
}

// The blend-mode pipelines: the same shading, **premultiplied**.
//
// Multiply, screen and plus-lighter are fixed-function blend states, and their
// factors only come out right when the source colour already carries its
// alpha: `Dst` as a source factor multiplies the destination by the *colour*,
// so a half-transparent multiply node must arrive as half its colour, not as
// full colour with the alpha alongside. The premultiply happens here, in the
// same space the blend unit works in (linear on an sRGB target), so it is one
// multiply the fixed-function math can rely on.
@fragment
fn fs_premul(in: Out) -> @location(0) vec4<f32> {
    let c = shade(in);
    return vec4<f32>(c.rgb * c.a, c.a);
}
