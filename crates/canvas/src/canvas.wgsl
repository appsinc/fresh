// The canvas pipeline: one instanced rounded rectangle per node.
//
// Reads the words of rune-paint's 128-byte Instance that we currently own —
// rect, radii, fill, border and params[0] as the border width. uv, clip and fade
// arrive as attributes because the ABI is fixed, and are deliberately unread.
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
    @location(2) radius: f32,
    @location(3) border_width: f32,
    @location(4) fill: vec4<f32>,
    @location(5) border: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32, in: In) -> Out {
    // A triangle strip: (0,0) (1,0) (0,1) (1,1).
    let corner = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));

    let scale = view.transform.xy;
    let translate = view.transform.zw;

    let size_px = in.rect.zw * scale;
    let at_px = in.rect.xy * scale + translate + corner * size_px;

    // Pixels to clip space. y is flipped because the target's origin is top-left.
    let ndc = at_px / view.viewport.xy * 2.0 - 1.0;

    var out: Out;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.half_size = size_px * 0.5;
    out.local = (corner - 0.5) * size_px;
    // The radius is in canvas units, so it scales with zoom like everything else,
    // and can never exceed half the shorter side.
    out.radius = min(in.radii.x * scale.x, min(out.half_size.x, out.half_size.y));
    out.border_width = in.params.x * scale.x;
    out.fill = in.fill;
    out.border = in.border;
    return out;
}

// Signed distance to a rounded rectangle, negative inside.
fn rounded_box(local: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(local) - half_size + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let d = rounded_box(in.local, in.half_size, in.radius);

    // One pixel of analytic coverage at the outer edge. Without this a zoomed
    // canvas shows stair-stepped corners, which reads as a rendering bug rather
    // than a sampling choice.
    let coverage = 1.0 - smoothstep(-0.5, 0.5, d);
    if coverage <= 0.0 {
        discard;
    }

    var colour = in.fill;
    if in.border_width > 0.0 {
        // Inside the border ring when the distance from the edge is within it.
        let inner = d + in.border_width;
        let on_border = smoothstep(-0.5, 0.5, inner);
        colour = mix(in.fill, in.border, on_border);
    }

    // A linear target encodes on write; an sRGB-encoded one does not, so the
    // shader must not encode twice.
    let rgb = select(pow(colour.rgb, vec3<f32>(2.2)), colour.rgb, view.flags.x > 0.5);
    return vec4<f32>(rgb, colour.a * coverage);
}
