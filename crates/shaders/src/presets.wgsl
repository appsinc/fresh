// Fresh built-in GPU shader presets (1..=12).
// Self-contained WGSL: all helpers are prefixed with sh_ to avoid collisions.

const SH_PI: f32 = 3.14159265359;
const SH_TAU: f32 = 6.28318530718;

fn sh_mod(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

fn sh_mod2(x: vec2<f32>, y: vec2<f32>) -> vec2<f32> {
    return x - y * floor(x / y);
}

fn sh_rot(p: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn sh_hash2(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(
        dot(p, vec2<f32>(127.1, 311.7)),
        dot(p, vec2<f32>(269.5, 183.3))
    );
    return fract(sin(q) * 43758.5453);
}

fn sh_hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453123);
}

fn sh_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = sh_hash21(i);
    let b = sh_hash21(i + vec2<f32>(1.0, 0.0));
    let c = sh_hash21(i + vec2<f32>(0.0, 1.0));
    let d = sh_hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sh_fbm(p_in: vec2<f32>, octaves: i32) -> f32 {
    var val: f32 = 0.0;
    var amp: f32 = 0.5;
    var pos: vec2<f32> = p_in;
    for (var i: i32 = 0; i < 6; i = i + 1) {
        if i >= octaves {
            break;
        }
        val = val + amp * sh_noise(pos);
        pos = sh_rot(pos * 2.03 + vec2<f32>(13.7, 7.3), 0.52);
        amp = amp * 0.5;
    }
    return val;
}

fn sh_voronoi(x: vec2<f32>, time: f32, jitter: f32) -> vec3<f32> {
    let n = floor(x);
    let f = fract(x);
    var md1: f32 = 8.0;
    var md2: f32 = 8.0;
    var cell_id: f32 = 0.0;

    for (var j: i32 = -1; j <= 1; j = j + 1) {
        for (var i: i32 = -1; i <= 1; i = i + 1) {
            let g = vec2<f32>(f32(i), f32(j));
            let o = sh_hash2(n + g);
            let anim = 0.5 + 0.5 * sin(time + SH_TAU * o);
            let pt = g + mix(vec2<f32>(0.5), anim, jitter) - f;
            let dist = length(pt);
            if dist < md1 {
                md2 = md1;
                md1 = dist;
                cell_id = o.x;
            } else if dist < md2 {
                md2 = dist;
            }
        }
    }
    return vec3<f32>(md1, md2 - md1, cell_id);
}

// 1: Mesh Gradient
fn sh_mesh_gradient(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let c3 = p[2].rgb;
    let c4 = p[3].rgb;
    let t = time * p[4].x;
    let dist = p[5].x;
    let swirl = p[6].x;
    let grain = p[7].x;

    let centered = uv - vec2<f32>(0.5, 0.5);
    let rad = length(centered);
    var q = sh_rot(centered, rad * swirl * 2.4 + sin(t * 0.4) * 0.35) + vec2<f32>(0.5, 0.5);
    let warp_x = sh_fbm(q * 2.2 + vec2<f32>(t * 0.35, -t * 0.25), 3) - 0.5;
    let warp_y = sh_fbm(q * 2.2 + vec2<f32>(-t * 0.28, t * 0.32) + vec2<f32>(5.2, 1.3), 3) - 0.5;
    q = q + vec2<f32>(warp_x, warp_y) * dist * 0.65;

    let p1 = vec2<f32>(0.22 + 0.18 * sin(t * 0.7), 0.24 + 0.16 * cos(t * 0.6));
    let p2 = vec2<f32>(0.78 + 0.16 * cos(t * 0.8), 0.26 + 0.18 * sin(t * 0.5));
    let p3 = vec2<f32>(0.25 + 0.17 * cos(t * 0.55), 0.76 + 0.16 * sin(t * 0.75));
    let p4 = vec2<f32>(0.76 + 0.18 * sin(t * 0.65), 0.74 + 0.17 * cos(t * 0.85));

    let w1 = 1.0 / (0.08 + dot(q - p1, q - p1) * 2.6);
    let w2 = 1.0 / (0.08 + dot(q - p2, q - p2) * 2.6);
    let w3 = 1.0 / (0.08 + dot(q - p3, q - p3) * 2.6);
    let w4 = 1.0 / (0.08 + dot(q - p4, q - p4) * 2.6);
    let wsum = w1 + w2 + w3 + w4;

    var col = (c1 * w1 + c2 * w2 + c3 * w3 + c4 * w4) / wsum;
    let g = (sh_hash21(uv * 512.0 + vec2<f32>(t * 17.0, t * 11.0)) - 0.5) * grain;
    col = clamp(col + vec3<f32>(g), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 2: Aurora
fn sh_aurora(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let bg = p[0].rgb;
    let c1 = p[1].rgb;
    let c2 = p[2].rgb;
    let t = time * p[3].x;
    let scale = max(p[4].x, 0.25);
    let intensity = p[5].x;
    let tilt = p[6].x;

    let q = sh_rot(uv - vec2<f32>(0.5, 0.5), tilt) + vec2<f32>(0.5, 0.5);
    var acc = vec3<f32>(0.0);

    for (var i: i32 = 0; i < 4; i = i + 1) {
        let fi = f32(i);
        let phase = q.x * scale * (1.0 + fi * 0.28) + t * (0.45 + fi * 0.14) + fi * 1.7;
        let wave = 0.28 + 0.14 * fi + 0.14 * sin(phase) + 0.09 * (sh_fbm(vec2<f32>(phase * 0.45, fi * 2.1 + t * 0.18), 3) - 0.5);
        let dist_y = abs(q.y - wave);
        let curtain = exp(-dist_y * (9.5 - fi * 1.2));
        let rays = 0.55 + 0.45 * sin(q.x * scale * 9.0 + fi * 3.1 - t * 1.4 + sh_noise(vec2<f32>(q.x * 6.0, t * 0.5)) * 4.0);
        let band = curtain * rays * smoothstep(0.02, 0.35, 1.0 - q.y);
        let tint = mix(c1, c2, clamp(fi / 3.0 + (q.y - wave) * 1.8, 0.0, 1.0));
        acc = acc + tint * band * (0.45 + 0.15 * fi);
    }

    let sky = bg * (0.85 + 0.3 * (1.0 - uv.y));
    let col = clamp(sky + acc * intensity, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 3: Liquid Metal
fn sh_liquid_metal(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let tint = p[0].rgb;
    let hi = p[1].rgb;
    let lo = p[2].rgb;
    let t = time * p[3].x;
    let scale = max(p[4].x, 0.25);
    let contrast = max(p[5].x, 0.2);
    let disp = p[6].x;

    let q = uv * scale;
    let w1 = vec2<f32>(
        sh_fbm(q + vec2<f32>(t * 0.32, -t * 0.24), 4),
        sh_fbm(q + vec2<f32>(5.2 - t * 0.21, 1.3 + t * 0.29), 4)
    );
    let w2 = q + 2.1 * (w1 - vec2<f32>(0.5));
    let h0 = sh_fbm(w2 + vec2<f32>(t * 0.15, t * 0.12), 4);
    let hx = sh_fbm(w2 + vec2<f32>(0.03, 0.0) + vec2<f32>(t * 0.15, t * 0.12), 4);
    let hy = sh_fbm(w2 + vec2<f32>(0.0, 0.03) + vec2<f32>(t * 0.15, t * 0.12), 4);

    let grad = vec2<f32>(hx - h0, hy - h0) * 18.0;
    let ang = atan2(grad.y, grad.x) + h0 * SH_TAU * 1.4;
    let r_band = 0.5 + 0.5 * sin(ang * 2.0 + disp * 1.4);
    let g_band = 0.5 + 0.5 * sin(ang * 2.0);
    let b_band = 0.5 + 0.5 * sin(ang * 2.0 - disp * 1.4);

    let env = vec3<f32>(
        pow(clamp(r_band, 0.0, 1.0), contrast),
        pow(clamp(g_band, 0.0, 1.0), contrast),
        pow(clamp(b_band, 0.0, 1.0), contrast)
    );
    let spec = pow(clamp(0.5 + 0.5 * cos(ang * 3.0 + length(grad)), 0.0, 1.0), 6.0);
    let base = mix(lo, tint, env);
    let col = clamp(mix(base, hi, spec * 0.72), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 4: Grain Gradient
fn sh_grain_gradient(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let c3 = p[2].rgb;
    let ang = p[3].x * SH_PI / 180.0;
    let grain = p[4].x;
    let softness = max(p[5].x, 0.05);
    let t = time * p[6].x;

    let r = sh_rot(uv - vec2<f32>(0.5, 0.5), ang);
    let wave = 0.08 * sin(r.y * 4.5 + t * 1.1) + 0.06 * (sh_noise(uv * 3.2 + vec2<f32>(t * 0.4, -t * 0.3)) - 0.5);
    let axis = clamp(0.5 + (r.x + wave) / max(softness * 1.4, 0.15), 0.0, 1.0);

    let s1 = smoothstep(0.0, 0.55, axis);
    let s2 = smoothstep(0.45, 1.0, axis);
    var col = mix(c1, c2, s1);
    col = mix(col, c3, s2);

    let g1 = sh_hash21(floor(uv * 420.0) + vec2<f32>(floor(t * 24.0), 3.1)) - 0.5;
    let g2 = sh_hash21(floor(uv * 210.0) + vec2<f32>(7.3, floor(t * 12.0))) - 0.5;
    col = clamp(col + vec3<f32>((g1 * 0.7 + g2 * 0.3) * grain), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 5: Halftone
fn sh_halftone(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let fg = p[0].rgb;
    let bg = p[1].rgb;
    let scale = max(p[2].x, 2.0);
    let ang = p[3].x * SH_PI / 180.0;
    let contrast = max(p[4].x, 0.1);
    let soft = max(p[5].x, 0.005);

    let q = sh_rot(uv - vec2<f32>(0.5, 0.5), ang) * scale + vec2<f32>(time * 0.35, 0.0);
    let cell = fract(q) - vec2<f32>(0.5, 0.5);
    let field_pos = (floor(q) + vec2<f32>(0.5, 0.5)) / scale;
    let tone_raw = 0.55 - 0.42 * length(field_pos) + 0.16 * sin(field_pos.x * 5.0 + field_pos.y * 3.0 + time * 0.6);
    let tone = clamp((tone_raw - 0.5) * contrast + 0.5, 0.05, 0.95);

    let radius = 0.48 * sqrt(tone);
    let dist = length(cell);
    let mask = 1.0 - smoothstep(max(radius - soft, 0.0), radius + soft, dist);
    let col = mix(bg, fg, mask);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// 6: Dot Matrix
fn sh_dot_matrix(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let fg = p[0].rgb;
    let bg = p[1].rgb;
    let spacing = max(p[2].x, 2.0);
    let base_r = clamp(p[3].x, 0.03, 0.49);
    let t = time * p[4].x;
    let wave_amp = p[5].x;

    let grid = uv * spacing;
    let cell_uv = (floor(grid) + vec2<f32>(0.5, 0.5)) / spacing;
    let local = fract(grid) - vec2<f32>(0.5, 0.5);

    let d_center = length(cell_uv - vec2<f32>(0.5, 0.5));
    let w1 = sin(d_center * 16.0 - t * 3.2);
    let w2 = cos((cell_uv.x - cell_uv.y) * 10.0 + t * 2.1);
    let pulse = 0.5 + 0.5 * (0.65 * w1 + 0.35 * w2);

    let r = clamp(base_r * (1.0 + (pulse - 0.5) * wave_amp * 0.95), 0.03, 0.48);
    let dist = length(local);
    let core = 1.0 - smoothstep(max(r - 0.05, 0.0), r + 0.04, dist);
    let glow = exp(-dist * 5.0) * 0.25 * pulse;
    let col = mix(bg, fg, clamp(core + glow, 0.0, 1.0));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// 7: Voronoi
fn sh_voronoi_preset(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let edge_c = p[2].rgb;
    let scale = max(p[3].x, 0.5);
    let t = time * p[4].x;
    let edge_w = max(p[5].x, 0.005);
    let jitter = clamp(p[6].x, 0.0, 1.0);

    let v = sh_voronoi(uv * scale, t, jitter);
    let cell_fill = mix(c1, c2, clamp(v.z * 0.75 + (1.0 - v.x) * 0.35, 0.0, 1.0));
    let edge_mask = 1.0 - smoothstep(edge_w * 0.4, edge_w * 1.4 + 0.005, v.y);
    let col = mix(cell_fill, edge_c, edge_mask);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// 8: Ripple
fn sh_ripple(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let center = p[2].xy;
    let freq = max(p[3].x, 1.0);
    let t = time * p[4].x;
    let amp = p[5].x;
    let decay = max(p[6].x, 0.0);

    let d1 = length(uv - center);
    let d2 = length(uv - (vec2<f32>(1.0, 1.0) - center));
    let primary = sin(d1 * freq - t * 3.0) * exp(-d1 * decay);
    let secondary = 0.35 * sin(d2 * freq * 0.75 - t * 2.2) * exp(-d2 * (decay + 0.6));
    let crest = clamp(0.5 + 0.5 * (primary + secondary) * amp, 0.0, 1.0);
    let spec = pow(crest, 4.0) * 0.25;
    let col = clamp(mix(c1, c2, crest) + vec3<f32>(spec), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 9: Noise Field
fn sh_noise_field(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let scale = max(p[2].x, 0.25);
    let t = time * p[3].x;
    let octaves = clamp(i32(round(p[4].x)), 1, 6);
    let contours = max(p[5].x, 0.0);

    let q = uv * scale;
    let warp = vec2<f32>(
        sh_fbm(q + vec2<f32>(t * 0.25, 0.0), octaves),
        sh_fbm(q + vec2<f32>(3.7, -t * 0.22), octaves)
    );
    let n = sh_fbm(q + warp * 1.35 + vec2<f32>(t * 0.12, -t * 0.1), octaves);
    var col = mix(c1, c2, clamp(n, 0.0, 1.0));

    if contours >= 0.5 {
        let band = abs(fract(n * contours) - 0.5);
        let line = 1.0 - smoothstep(0.02, 0.09, band);
        col = mix(col, mix(c2, vec3<f32>(1.0), 0.35), line * 0.65);
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// 10: God Rays
fn sh_god_rays(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let bg = p[0].rgb;
    let ray_c = p[1].rgb;
    let ang = p[2].x * SH_PI / 180.0;
    let density = max(p[3].x, 1.0);
    let t = time * p[4].x;
    let intensity = p[5].x;
    let falloff = max(p[6].x, 0.1);

    let origin = vec2<f32>(0.5 + sin(ang) * 0.7, -0.25);
    let delta = uv - origin;
    let dist = length(delta);
    let theta = atan2(delta.y, delta.x);

    let r1 = 0.5 + 0.5 * sin(theta * density + t * 0.9);
    let r2 = 0.5 + 0.5 * sin(theta * (density * 1.73) - t * 1.25 + 1.4);
    let shimmer = sh_noise(vec2<f32>(theta * density * 0.45, dist * 2.2 - t * 0.6));
    let shafts = pow(clamp(r1 * 0.55 + r2 * 0.45, 0.0, 1.0), 2.0) * (0.55 + 0.45 * shimmer);
    let atten = exp(-dist * falloff);

    let glow = ray_c * shafts * atten * intensity * 1.45;
    let col = clamp(bg + glow, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 11: Chromatic Glass
fn sh_chromatic_glass(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let flutes = max(p[2].x, 1.0);
    let disp = p[3].x;
    let ang = p[4].x * SH_PI / 180.0;
    let t = time * p[5].x;
    let frost = p[6].x;

    let r = sh_rot(uv - vec2<f32>(0.5, 0.5), ang) + vec2<f32>(0.5, 0.5);
    let rib_x = fract(r.x * flutes) - 0.5;
    let lens = sin(rib_x * SH_PI);
    let micro = (sh_noise(uv * 90.0) - 0.5) * frost * 0.25;

    let shift_r = clamp(r.y + lens * (0.14 + disp * 0.09) + 0.1 * sin(t + r.x * 3.0) + micro, 0.0, 1.0);
    let shift_g = clamp(r.y + lens * 0.14 + 0.1 * sin(t + r.x * 3.0) + micro, 0.0, 1.0);
    let shift_b = clamp(r.y + lens * (0.14 - disp * 0.09) + 0.1 * sin(t + r.x * 3.0) + micro, 0.0, 1.0);

    let col_r = mix(c1.r, c2.r, shift_r);
    let col_g = mix(c1.g, c2.g, shift_g);
    let col_b = mix(c1.b, c2.b, shift_b);
    let ridge = pow(1.0 - min(abs(rib_x) * 2.0, 1.0), 3.0) * 0.24;

    let col = clamp(vec3<f32>(col_r, col_g, col_b) + vec3<f32>(ridge), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, 1.0);
}

// 12: Warp Stripes
fn sh_warp_stripes(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let c1 = p[0].rgb;
    let c2 = p[1].rgb;
    let c3 = p[2].rgb;
    let count = max(p[3].x, 1.0);
    let warp = p[4].x;
    let t = time * p[5].x;
    let ang = p[6].x * SH_PI / 180.0;

    let r = sh_rot(uv - vec2<f32>(0.5, 0.5), ang);
    let bend = warp * (0.32 * sin(r.y * 6.2 + t * 1.4) + 0.18 * cos(r.y * 11.5 - t * 1.9 + r.x * 2.5));
    let phase = sh_mod((r.x + 0.5) * count + bend, 3.0);

    var col = c1;
    if phase < 1.0 {
        col = mix(c1, c2, smoothstep(0.84, 0.99, phase));
    } else if phase < 2.0 {
        col = mix(c2, c3, smoothstep(1.84, 1.99, phase));
    } else {
        col = mix(c3, c1, smoothstep(2.84, 2.99, phase));
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// Main built-in shader entry point called by the canvas fill pass.
fn eval_builtin_shader(preset_id: u32, uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    switch preset_id {
        case 1u: { return sh_mesh_gradient(uv, time, p); }
        case 2u: { return sh_aurora(uv, time, p); }
        case 3u: { return sh_liquid_metal(uv, time, p); }
        case 4u: { return sh_grain_gradient(uv, time, p); }
        case 5u: { return sh_halftone(uv, time, p); }
        case 6u: { return sh_dot_matrix(uv, time, p); }
        case 7u: { return sh_voronoi_preset(uv, time, p); }
        case 8u: { return sh_ripple(uv, time, p); }
        case 9u: { return sh_noise_field(uv, time, p); }
        case 10u: { return sh_god_rays(uv, time, p); }
        case 11u: { return sh_chromatic_glass(uv, time, p); }
        case 12u: { return sh_warp_stripes(uv, time, p); }
        default: {
            return vec4<f32>(clamp(uv.x, 0.0, 1.0), clamp(uv.y, 0.0, 1.0), 0.5 + 0.5 * sin(time), 1.0);
        }
    }
}
