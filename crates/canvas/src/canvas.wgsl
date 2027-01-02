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
    // [0] = 1.0 when the target encodes sRGB on write; [1] = animation time in seconds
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
// Sparse 256-byte extra uniform records for live GPU shader fills and
// non-destructive photo grading. Indexed 1-based by `PaintRec.words[11].y`.
struct ExtraRec {
    words: array<vec4<f32>, 16>,
}
@group(0) @binding(5) var<storage, read> extras: array<ExtraRec>;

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
    // The flips (params.w, x is bit 1, y is bit 2) mirror the *local*
    // coordinate about the centre, in the unrotated frame: scale before
    // rotate, which is CSS's own transform order. The quad's position does
    // not move (a centre-flip of a rect is the same rect); what mirrors is
    // everything the fragment derives from `local`: gradients, images, the
    // radii quadrant select and the per-side border split, exactly the set
    // CSS `scale(-1)` mirrors.
    let flip_bits = u32(in.params.w + 0.5);
    let flip = vec2<f32>(
        select(1.0, -1.0, (flip_bits & 1u) == 1u),
        select(1.0, -1.0, (flip_bits & 2u) == 2u),
    );
    out.local = (corner - 0.5) * size_px * flip;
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

// ---- Dashed and dotted borders --------------------------------------------
//
// Chrome's measured pattern, mirrored from `dash.rs` (whose tests pin the
// numbers): dashed is a run of max(2w, 6px-css) with a nominal gap of
// run - w, dotted is square dots of w at a nominal gap of w, and each side
// fits n = round((L + G) / (D + G)) dashes corner to corner, stretching the
// gaps, with a full dash at both ends. All in device pixels here; the 6px
// floor is a CSS length, so it scales by the zoom. A side that cannot fit
// two dashes draws solid, Chrome's own degeneracy.

// (dash, period) for one side; period <= 0 means draw the side solid.
fn dash_pattern(width: f32, dotted: bool, length: f32, scale: f32) -> vec2<f32> {
    var d = width;
    var g0 = width;
    if !dotted {
        d = max(2.0 * width, 6.0 * scale);
        g0 = d - width;
    }
    if length < 2.0 * d || width <= 0.0 {
        return vec2<f32>(d, 0.0);
    }
    // floor(x + 0.5), not round(): WGSL rounds half to even and Chrome's
    // measured counts round half away from zero.
    let n = floor((length + g0) / (d + g0) + 0.5);
    if n < 2.0 {
        return vec2<f32>(d, 0.0);
    }
    let gap = (length - n * d) / (n - 1.0);
    if gap <= 0.0 {
        return vec2<f32>(d, 0.0);
    }
    return vec2<f32>(d, d + gap);
}

// Coverage of the dash pattern at `t` along a side of `length`, antialiased
// by one pixel at each run's end like every other edge in this shader.
fn dash_coverage(t: f32, width: f32, dotted: bool, length: f32, scale: f32) -> f32 {
    let p = dash_pattern(width, dotted, length, scale);
    if p.y <= 0.0 {
        return 1.0;
    }
    let f = t - floor(t / p.y) * p.y;
    var dist: f32;
    if f <= p.x {
        // Inside a dash: negative distance to its nearer end.
        dist = -min(f, p.x - f);
    } else {
        // In a gap: distance to the nearer of this dash's end and the next
        // dash's start, which wraps the period.
        dist = min(f - p.x, p.y - f);
    }
    return 1.0 - smoothstep(-0.5, 0.5, dist);
}

// A dotted side's coverage: **round dots**, which is what Chrome paints
// (verified by eye against a width-6 render; the dash form draws squares).
// Disks of diameter `width` centred on the border's centreline, at the
// fitted period; `dn` is the fragment's distance from that centreline.
fn dot_coverage(t: f32, dn: f32, width: f32, length: f32) -> f32 {
    let p = dash_pattern(width, true, length, 1.0);
    if p.y <= 0.0 {
        return 1.0;
    }
    let f = t - floor(t / p.y) * p.y;
    // Nearest dot centre: this period's, or the next one's across the wrap.
    let dt = min(abs(f - width * 0.5), abs(f - (p.y + width * 0.5)));
    let dist = sqrt(dt * dt + dn * dn) - width * 0.5;
    return 1.0 - smoothstep(-0.5, 0.5, dist);
}

// The dash mask for a border fragment: pick the side the fragment belongs
// to (the smallest penetration relative to that side's width, which is the
// miter split for uniform widths), then run that side's pattern along its
// axis. **The corner cut**: on a rounded corner `t` still advances by the
// axis, not the arc length, so a tight corner's dashes read slightly
// stretched; Chrome bends them around the curve instead. Exact on every
// straight run, and the goldens pin the square-cornered form.
fn dash_mask(local: vec2<f32>, half_size: vec2<f32>, bw: vec4<f32>, dotted: bool, scale: f32) -> f32 {
    let from_top = local.y + half_size.y;
    let from_right = half_size.x - local.x;
    let from_bottom = half_size.y - local.y;
    let from_left = local.x + half_size.x;
    // Penetration ratios; a zero-width side never claims a fragment.
    let eps = 1e-4;
    let rt = from_top / max(bw.x, eps);
    let rr = from_right / max(bw.y, eps);
    let rb = from_bottom / max(bw.z, eps);
    let rl = from_left / max(bw.w, eps);
    let horizontal_len = 2.0 * half_size.x;
    let vertical_len = 2.0 * half_size.y;
    let least = min(min(rt, rr), min(rb, rl));
    var t = from_left;
    var penetration = from_top;
    var width = bw.x;
    var length = horizontal_len;
    if least == rb {
        penetration = from_bottom;
        width = bw.z;
    } else if least == rr {
        t = from_top;
        penetration = from_right;
        width = bw.y;
        length = vertical_len;
    } else if least != rt {
        t = from_top;
        penetration = from_left;
        width = bw.w;
        length = vertical_len;
    }
    if dotted {
        return dot_coverage(t, penetration - width * 0.5, width, length);
    }
    return dash_coverage(t, width, false, length, scale);
}

// ---- End dashes ------------------------------------------------------------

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

// Its exact inverse, for a colour computed in linear light (a gradient
// midpoint) that has to rejoin the sRGB path every solid fill takes.
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// --- Gradients --------------------------------------------------------------
//
// Rows 1 to 5 of the paint record (see `scene::PaintRec`): kind and angle,
// three stop colours, stop positions and count. Interpolation is in **Oklab,
// premultiplied**, because that is what the document's CSS says: Tailwind v4
// emits every gradient utility with `in oklab` (behind an `@supports (in
// lab, ...)` every browser we diff against passes), and CSS interpolates
// stops premultiplied in the chosen space. The goldens' HTML twins declare
// `in oklab` explicitly, so Chrome paints the space this computes.

const TAU: f32 = 6.28318530717958647;

fn linear_to_oklab(c: vec3<f32>) -> vec3<f32> {
    let l = 0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b;
    let m = 0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b;
    let s = 0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b;
    let lc = pow(max(l, 0.0), 1.0 / 3.0);
    let mc = pow(max(m, 0.0), 1.0 / 3.0);
    let sc = pow(max(s, 0.0), 1.0 / 3.0);
    return vec3<f32>(
        0.2104542553 * lc + 0.7936177850 * mc - 0.0040720468 * sc,
        1.9779984951 * lc - 2.4285922050 * mc + 0.4505937099 * sc,
        0.0259040371 * lc + 0.7827717662 * mc - 0.8086757660 * sc,
    );
}

fn oklab_to_linear(lab: vec3<f32>) -> vec3<f32> {
    let lc = lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z;
    let mc = lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z;
    let sc = lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z;
    let l = lc * lc * lc;
    let m = mc * mc * mc;
    let s = sc * sc * sc;
    return vec3<f32>(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    );
}

// A stop (straight sRGB) into the interpolation space: Oklab plus alpha.
fn stop_to_oklab(stop: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(linear_to_oklab(srgb_to_linear(stop.rgb)), stop.a);
}

// Mix two stops the way CSS does: premultiplied in the interpolation space,
// so a fade to transparent does not drag the colour toward transparent
// black on its way.
fn mix_stop(a: vec4<f32>, b: vec4<f32>, t: f32) -> vec4<f32> {
    let m = mix(vec4<f32>(a.xyz * a.w, a.w), vec4<f32>(b.xyz * b.w, b.w), t);
    return vec4<f32>(m.xyz / max(m.w, 1e-6), m.w);
}

// Where `t` sits in the `a..b` segment, clamped. The epsilon makes two
// coincident stops a hard edge rather than a division by zero, which is
// CSS's own reading of an equal-position pair.
fn segment(t: f32, a: f32, b: f32) -> f32 {
    return clamp((t - a) / max(b - a, 1e-6), 0.0, 1.0);
}

// The gradient's colour at this fragment, straight alpha, **encoded sRGB**:
// the caller blends it with the solid fill in encoded space (where Chrome
// runs background-blend-mode) and the end of `shade` linearises once.
fn gradient_at(rec: PaintRec, local: vec2<f32>, half_size: vec2<f32>) -> vec4<f32> {
    let kind = rec.words[1].x;
    var t = 0.0;
    if kind < 1.5 {
        // CSS linear: 0deg points up, positive turns clockwise, and the
        // line's length is |w sin| + |h cos|, which puts its ends where the
        // corners project, exactly the spec's gradient line. `local` is the
        // unrotated frame, so a turned node's gradient turns with it.
        let a = rec.words[1].y;
        let dir = vec2<f32>(sin(a), -cos(a));
        let len = abs(2.0 * half_size.x * dir.x) + abs(2.0 * half_size.y * dir.y);
        t = dot(local, dir) / max(len, 1e-4) + 0.5;
    } else if kind < 2.5 {
        // CSS's default radial: a farthest-corner ellipse centred in the
        // box, which is the farthest-side ellipse (the half size) scaled
        // through the corner: sqrt(2) exactly, when centred.
        let radius = max(half_size * sqrt(2.0), vec2<f32>(1e-4));
        t = length(local / radius);
    } else {
        // Conic, swept clockwise from the given angle; fract wraps the way
        // the full turn does.
        let swept = atan2(local.x, -local.y) - rec.words[1].y;
        t = fract(swept / TAU);
    }
    let stops = rec.words[5];
    let c0 = stop_to_oklab(rec.words[2]);
    let c1 = stop_to_oklab(rec.words[3]);
    var lab = vec4<f32>(0.0);
    if stops.w > 2.5 {
        let c2 = stop_to_oklab(rec.words[4]);
        if t < stops.y {
            lab = mix_stop(c0, c1, segment(t, stops.x, stops.y));
        } else {
            lab = mix_stop(c1, c2, segment(t, stops.y, stops.z));
        }
    } else {
        lab = mix_stop(c0, c1, segment(t, stops.x, stops.y));
    }
    let rgb = clamp(linear_to_srgb(oklab_to_linear(lab.xyz)), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(rgb, clamp(lab.w, 0.0, 1.0));
}

// --- background-blend-mode ---------------------------------------------------
//
// The gradient layer over the solid fill, with both colours in hand, so the
// full CSS set is computable exactly (unlike `mix-blend-*`, which is limited
// to what the fixed-function blend unit expresses). Everything here runs on
// **encoded sRGB** values, which is the space Chrome's own background
// blending runs in; the result rejoins the solid-fill path and is linearised
// once, at the end of `shade`, like every other colour.

fn hard_light(cb: vec3<f32>, cs: vec3<f32>) -> vec3<f32> {
    let lo = 2.0 * cb * cs;
    let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - cb) * (vec3<f32>(1.0) - cs);
    return select(hi, lo, cs <= vec3<f32>(0.5));
}

fn dodge_channel(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        return 0.0;
    }
    if cs >= 1.0 {
        return 1.0;
    }
    return min(1.0, cb / (1.0 - cs));
}

fn burn_channel(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        return 1.0;
    }
    if cs <= 0.0 {
        return 0.0;
    }
    return 1.0 - min(1.0, (1.0 - cb) / cs);
}

fn soft_light_channel(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        return cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb);
    }
    var d = sqrt(cb);
    if cb <= 0.25 {
        d = ((16.0 * cb - 12.0) * cb + 4.0) * cb;
    }
    return cb + (2.0 * cs - 1.0) * (d - cb);
}

// The non-separable modes' helpers, from CSS Compositing 1 verbatim,
// including its legacy 0.3/0.59/0.11 luma weights (which are also what
// browsers run).
fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.3, 0.59, 0.11));
}

fn clip_colour(c: vec3<f32>) -> vec3<f32> {
    let l = lum(c);
    let lo = min(c.r, min(c.g, c.b));
    let hi = max(c.r, max(c.g, c.b));
    var out = c;
    if lo < 0.0 {
        out = vec3<f32>(l) + (out - vec3<f32>(l)) * l / max(l - lo, 1e-6);
    }
    if hi > 1.0 {
        out = vec3<f32>(l) + (out - vec3<f32>(l)) * (1.0 - l) / max(hi - l, 1e-6);
    }
    return out;
}

fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    return clip_colour(c + vec3<f32>(l - lum(c)));
}

fn sat(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

// SetSat: min to zero, max to s, mid scaled between, the spec's sort-free
// reading.
fn set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let lo = min(c.r, min(c.g, c.b));
    let hi = max(c.r, max(c.g, c.b));
    if hi > lo {
        return (c - vec3<f32>(lo)) * s / (hi - lo);
    }
    return vec3<f32>(0.0);
}

// B(Cb, Cs): the mode's mixed colour. The indices are
// `canvas::gradient::LayerBlend`'s, pinned by a test on the Rust side.
fn blend_mode(mode: u32, cb: vec3<f32>, cs: vec3<f32>) -> vec3<f32> {
    switch mode {
        case 1u: {
            return cb * cs;
        }
        case 2u: {
            return cb + cs - cb * cs;
        }
        case 3u: {
            // Overlay is hard-light with the layers swapped.
            return hard_light(cs, cb);
        }
        case 4u: {
            return min(cb, cs);
        }
        case 5u: {
            return max(cb, cs);
        }
        case 6u: {
            return vec3<f32>(
                dodge_channel(cb.r, cs.r),
                dodge_channel(cb.g, cs.g),
                dodge_channel(cb.b, cs.b),
            );
        }
        case 7u: {
            return vec3<f32>(
                burn_channel(cb.r, cs.r),
                burn_channel(cb.g, cs.g),
                burn_channel(cb.b, cs.b),
            );
        }
        case 8u: {
            return hard_light(cb, cs);
        }
        case 9u: {
            return vec3<f32>(
                soft_light_channel(cb.r, cs.r),
                soft_light_channel(cb.g, cs.g),
                soft_light_channel(cb.b, cs.b),
            );
        }
        case 10u: {
            return abs(cb - cs);
        }
        case 11u: {
            return cb + cs - 2.0 * cb * cs;
        }
        case 12u: {
            return set_lum(set_sat(cs, sat(cb)), lum(cb));
        }
        case 13u: {
            return set_lum(set_sat(cb, sat(cs)), lum(cb));
        }
        case 14u: {
            return set_lum(cs, lum(cb));
        }
        case 15u: {
            return set_lum(cb, lum(cs));
        }
        default: {
            return cs;
        }
    }
}

// The gradient layer blended over the solid fill, CSS Compositing 1: the
// source colour is first mixed toward B(Cb, Cs) by the backdrop's alpha,
// then composited source-over. Straight alpha in, straight alpha out. With
// no fill beneath (alpha 0) this is the gradient unchanged, which is why a
// gradient without `bg-*` needs no special case.
fn layered(mode: u32, grad: vec4<f32>, under: vec4<f32>) -> vec4<f32> {
    let mixed = mix(grad.rgb, blend_mode(mode, under.rgb, grad.rgb), under.a);
    let alpha = grad.a + under.a * (1.0 - grad.a);
    let colour = (grad.a * mixed + (1.0 - grad.a) * under.a * under.rgb) / max(alpha, 1e-6);
    return vec4<f32>(colour, alpha);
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

    let rec = paint[in.paint_index];
    var colour = in.fill;
    // A gradient paints over the solid fill the way CSS layers a
    // background-image over its background-color, through the node's
    // background-blend-mode. The composite then fades once by the group
    // opacity in the record: fading the layers separately before
    // compositing them would not be CSS. A zero kind word is a plain solid
    // fill and this branch never runs, so an untouched scene stays
    // byte-identical.
    // Kind 4 is an image, sampled from the shared atlas and composited over
    // the fill exactly the way the gradient layer is below: both are what a
    // CSS background-image can be. Before its bytes arrive `image_at` is
    // transparent and the composite leaves the plain fill, which is the
    // documented loading state; the group opacity still applies, so a
    // loading image node fades like a loaded one.
    let paint_kind = rec.words[1].x;
    if paint_kind > 4.5 && paint_kind < 5.5 {
        // Kind 5 is a live procedural GPU shader fill evaluated over normalized
        // box UV in encoded sRGB, composited over the fill cleanly.
        if rec.words[11].y > 0.5 {
            let uv = clamp(
                (in.local + in.half_size) / max(2.0 * in.half_size, vec2<f32>(1e-4)),
                vec2<f32>(0.0),
                vec2<f32>(1.0),
            );
            let e = extras[u32(round(rec.words[11].y)) - 1u];
            let sh = eval_builtin_shader(
                u32(round(rec.words[11].z)),
                uv,
                view.flags.y,
                e.words,
            );
            colour = layered(u32(round(rec.words[1].w)), sh, in.fill);
            colour.a = colour.a * rec.words[1].z;
        }
    } else if paint_kind > 3.5 {
        let img = image_at(rec, in.local, in.half_size, view.transform.x);
        colour = layered(u32(round(rec.words[1].w)), img, in.fill);
        colour.a = colour.a * rec.words[1].z;
    } else if paint_kind > 0.5 {
        let grad = gradient_at(rec, in.local, in.half_size);
        colour = layered(u32(round(rec.words[1].w)), grad, in.fill);
        colour.a = colour.a * rec.words[1].z;
    }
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
    let bw = rec.words[0] * view.transform.x;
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
        var on_border = smoothstep(-0.5, 0.5, inner);
        // A dashed or dotted style gates the border with its pattern; the
        // gaps show the fill beneath, which is CSS's own border-box
        // background-clip. Row 11's zero word is solid, so an untouched
        // scene multiplies by exactly 1.0 and stays byte-identical.
        let style = rec.words[11].x;
        if style > 0.5 && on_border > 0.0 {
            on_border = on_border
                * dash_mask(in.local, in.half_size, bw, style > 1.5, view.transform.x);
        }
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
