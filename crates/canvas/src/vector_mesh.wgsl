// GPU vector triangle mesh pass for tessellated Bezier fills, Boolean shapes
// with holes, and expanded strokes. Supports solid RGBA fills, canvas-space
// scissor clips, and live animated built-in WGSL shaders across vertex UV.

struct ViewUniform {
    // canvas->pixel scale xy, then translate xy (slot origin folded in)
    transform: vec4<f32>,
    // target size xy, then slot size xy
    viewport: vec4<f32>,
    // [0] = 1.0 when target encodes sRGB on write; [1] = animation time in seconds
    flags: vec4<f32>,
}

struct ExtraRec {
    words: array<vec4<f32>, 16>,
}

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(0) @binding(1) var<storage, read> extras: array<ExtraRec>;

struct MeshIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    // [extra_index_1based, preset_id, has_clip, 0.0]
    @location(3) meta: vec4<f32>,
    // [x0, y0, x1, y1] in canvas space when meta.z > 0.5
    @location(4) clip: vec4<f32>,
}

struct MeshOut {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) meta: vec4<f32>,
    @location(4) @interpolate(flat) clip: vec4<f32>,
}

@vertex
fn vs_mesh(in: MeshIn) -> MeshOut {
    let scale = view.transform.xy;
    let translate = view.transform.zw;
    let at_px = in.pos * scale + translate;
    let ndc = at_px / view.viewport.xy * 2.0 - 1.0;

    var out: MeshOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.world_pos = in.pos;
    out.uv = in.uv;
    out.color = in.color;
    out.meta = in.meta;
    out.clip = in.clip;
    return out;
}

// Exact piecewise sRGB EOTF matching canvas.wgsl (0038-srgb-exact).
fn vm_srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let clamped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = clamped / 12.92;
    let hi = pow((clamped + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, clamped <= vec3<f32>(0.04045));
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    if in.meta.z > 0.5 {
        if in.world_pos.x < in.clip.x
            || in.world_pos.y < in.clip.y
            || in.world_pos.x > in.clip.z
            || in.world_pos.y > in.clip.w
        {
            discard;
        }
    }

    var colour = in.color;
    if in.meta.x > 0.5 && in.meta.y > 0.5 {
        let extra_idx = u32(round(in.meta.x)) - 1u;
        let preset_id = u32(round(in.meta.y));
        colour = eval_builtin_shader(preset_id, in.uv, view.flags.y, extras[extra_idx].words);
    }

    if colour.a <= 0.0 {
        discard;
    }

    let rgb = select(colour.rgb, vm_srgb_to_linear(colour.rgb), view.flags.x > 0.5);
    return vec4<f32>(rgb * colour.a, colour.a);
}
