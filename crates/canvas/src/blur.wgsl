// The blur passes: a separable Gaussian over an offscreen copy, and the
// composite that puts the result back into the main pass.
//
// Everything in the offscreen textures is **premultiplied, encoded sRGB**:
// the region render writes encoded values (its view uniform's srgb flag is
// off) through the ordinary alpha blend, which over a transparent clear
// leaves premultiplied colour. Blurring premultiplied encoded values is what
// a browser does for `filter: blur()` and `backdrop-filter` (CSS filters
// default to sRGB interpolation), so the falloff bands match Chrome's rather
// than a linear-light Gaussian's. The composite decodes once, at the end,
// when the target wants linear on write.

struct View {
    transform: vec4<f32>,
    viewport: vec4<f32>,
    flags: vec4<f32>,
}

// ---- The separable Gaussian pass -------------------------------------------

struct BlurParams {
    // direction x, y (one of them 1, the other 0), sigma in dest texels,
    // tap radius (ceil(3 sigma), capped on the CPU side)
    dir: vec4<f32>,
}

@group(0) @binding(0) var blur_src: texture_2d<f32>;
@group(0) @binding(1) var blur_sampler: sampler;
@group(0) @binding(2) var<uniform> blur_params: BlurParams;

struct BlurOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// One fullscreen triangle: three vertices, no buffer.
@vertex
fn vs_blur(@builtin(vertex_index) i: u32) -> BlurOut {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: BlurOut;
    out.position = vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
    // The target's origin is top-left and clip space's bottom-left, so v flips.
    out.uv = vec2<f32>(corner.x, 1.0 - corner.y);
    return out;
}

@fragment
fn fs_blur(in: BlurOut) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(blur_src));
    // The floor keeps a degenerate sigma a near-copy instead of a divide by
    // zero; the radius is already 0 there so only the centre tap runs.
    let sigma = max(blur_params.dir.z, 0.05);
    let radius = i32(blur_params.dir.w);
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    // Normalised at the end rather than with the closed form, so the
    // truncation at the radius costs no energy: the kernel always sums to 1
    // and a flat region stays exactly its own colour.
    for (var i = -radius; i <= radius; i++) {
        let w = exp(-f32(i * i) / (2.0 * sigma * sigma));
        let at = in.uv + blur_params.dir.xy * texel * f32(i);
        // SampleLevel: no derivatives wanted, and no uniformity constraint
        // on the loop.
        sum += textureSampleLevel(blur_src, blur_sampler, at, 0.0) * w;
        weight += w;
    }
    return sum / max(weight, 1e-6);
}

// ---- The composite: the blurred patch back into the main pass --------------

struct Patch {
    // The node's rect, canvas units, for the backdrop mask.
    rect: vec4<f32>,
    // Its corner radii, canvas units.
    radii: vec4<f32>,
    // The offscreen region: x, y, w, h, canvas units.
    region: vec4<f32>,
    // The clip the node is cut to, x0 y0 x1 y1 canvas; zero extent is none.
    clip: vec4<f32>,
    // x: rotation (radians); y: 1.0 for backdrop (mask to the node's rounded
    // box), 0.0 for layer (the whole region, premasked by the render itself).
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> patch_view: View;
@group(0) @binding(1) var patch_src: texture_2d<f32>;
@group(0) @binding(2) var patch_sampler: sampler;
@group(0) @binding(3) var<uniform> patch: Patch;

struct PatchOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Position within the node's box, pixels, for the backdrop mask.
    @location(1) local: vec2<f32>,
    @location(2) half_size: vec2<f32>,
    @location(3) radii: vec4<f32>,
    @location(4) clip: vec4<f32>,
}

@vertex
fn vs_patch(@builtin(vertex_index) i: u32) -> PatchOut {
    let corner = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));
    let scale = patch_view.transform.xy;
    let translate = patch_view.transform.zw;
    var canvas: vec2<f32>;
    var out: PatchOut;
    if patch.params.y > 0.5 {
        // Backdrop: the node's own quad, turned the way the node is, so the
        // mask below is exactly the box the node will paint over.
        let centre = patch.rect.xy + patch.rect.zw * 0.5;
        let offset = (corner - vec2<f32>(0.5)) * patch.rect.zw;
        let c = cos(patch.params.x);
        let s = sin(patch.params.x);
        canvas = centre + vec2<f32>(offset.x * c - offset.y * s, offset.x * s + offset.y * c);
        out.local = offset * scale.x;
        out.half_size = patch.rect.zw * 0.5 * scale.x;
    } else {
        // Layer: the whole padded region; the blurred render's own alpha is
        // the mask, so no box test runs in the fragment.
        canvas = patch.region.xy + corner * patch.region.zw;
        out.local = vec2<f32>(0.0);
        out.half_size = vec2<f32>(1.0);
    }
    let at_px = canvas * scale + translate;
    let ndc = at_px / patch_view.viewport.xy * 2.0 - 1.0;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uv = (canvas - patch.region.xy) / patch.region.zw;
    let cap = min(out.half_size.x, out.half_size.y);
    out.radii = min(patch.radii * scale.x, vec4<f32>(cap));
    out.clip = vec4<f32>(patch.clip.xy * scale + translate, patch.clip.zw * scale + translate);
    return out;
}

// The same distance field as the canvas shader; duplicated because this is a
// separate module, named apart so a combined build could never collide.
fn patch_rounded_box(local: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    var radius = radii.x;
    if local.x < 0.0 {
        radius = select(radii.x, radii.w, local.y > 0.0);
    } else {
        radius = select(radii.y, radii.z, local.y > 0.0);
    }
    let q = abs(local) - half_size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn patch_clip_coverage(clip: vec4<f32>, at: vec2<f32>) -> f32 {
    if clip.z <= clip.x || clip.w <= clip.y {
        return 1.0;
    }
    let d = max(max(clip.x - at.x, at.x - clip.z), max(clip.y - at.y, at.y - clip.w));
    return 1.0 - smoothstep(-0.5, 0.5, d);
}

fn patch_srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// Premultiplied out: the composite pipelines blend One / OneMinusSrcAlpha.
@fragment
fn fs_patch(in: PatchOut) -> @location(0) vec4<f32> {
    let clipped = patch_clip_coverage(in.clip, in.position.xy);
    if clipped <= 0.0 {
        discard;
    }
    var cover = clipped;
    if patch.params.y > 0.5 {
        let d = patch_rounded_box(in.local, in.half_size, in.radii);
        cover = cover * (1.0 - smoothstep(-0.5, 0.5, d));
        if cover <= 0.0 {
            discard;
        }
    }
    // Premultiplied, encoded sRGB out of the blur. An sRGB target encodes on
    // write, so the shader hands it linear: unpremultiply, decode once,
    // repremultiply. A plain target takes the encoded value as is.
    var c = textureSampleLevel(patch_src, patch_sampler, in.uv, 0.0);
    if patch_view.flags.x > 0.5 {
        let a = max(c.a, 1e-5);
        let straight = clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
        c = vec4<f32>(patch_srgb_to_linear(straight) * c.a, c.a);
    }
    return c * cover;
}
