//! Deterministic portable CPU reference evaluator for all 12 built-in shader presets.

use std::f32::consts::{PI, TAU};

use crate::params::{MAX_PARAMS, ShaderSpec};

/// Evaluates a shader at normalized coordinates `(u, v)` and `time` in seconds.
///
/// Returns straight-alpha RGBA values clamped to `0.0..=1.0`.
pub fn eval_pixel_cpu(spec: &ShaderSpec, u: f32, v: f32, time: f32) -> [f32; 4] {
    let p = spec.pack_uniforms();
    let t = if spec.animated {
        time * spec.speed
    } else {
        0.0
    };
    let uv = [u, v];

    match spec.preset_gpu_id() {
        1 => eval_mesh_gradient(uv, t, &p),
        2 => eval_aurora(uv, t, &p),
        3 => eval_liquid_metal(uv, t, &p),
        4 => eval_grain_gradient(uv, t, &p),
        5 => eval_halftone(uv, t, &p),
        6 => eval_dot_matrix(uv, t, &p),
        7 => eval_voronoi_preset(uv, t, &p),
        8 => eval_ripple(uv, t, &p),
        9 => eval_noise_field(uv, t, &p),
        10 => eval_god_rays(uv, t, &p),
        11 => eval_chromatic_glass(uv, t, &p),
        12 => eval_warp_stripes(uv, t, &p),
        _ => eval_custom_fallback(uv, t, &p),
    }
}

/// Renders a software RGBA8 preview buffer (`width * height * 4` bytes) for thumbnails or tests.
pub fn render_preview_rgba(spec: &ShaderSpec, width: u32, height: u32, time: f32) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let w = width as usize;
    let h = height as usize;
    let mut out = Vec::with_capacity(w * h * 4);
    let inv_w = 1.0 / width as f32;
    let inv_h = 1.0 / height as f32;

    for y in 0..height {
        let v = (y as f32 + 0.5) * inv_h;
        for x in 0..width {
            let u = (x as f32 + 0.5) * inv_w;
            let rgba = eval_pixel_cpu(spec, u, v, time);
            out.push(f32_to_u8(rgba[0]));
            out.push(f32_to_u8(rgba[1]));
            out.push(f32_to_u8(rgba[2]));
            out.push(f32_to_u8(rgba[3]));
        }
    }
    out
}

fn f32_to_u8(x: f32) -> u8 {
    if !x.is_finite() {
        return 0;
    }
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn fract(x: f32) -> f32 {
    x - x.floor()
}

#[inline]
fn sh_mod(x: f32, y: f32) -> f32 {
    x - y * (x / y).floor()
}

#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

#[inline]
fn mix3v(a: [f32; 3], b: [f32; 3], t: [f32; 3]) -> [f32; 3] {
    [
        mix(a[0], b[0], t[0]),
        mix(a[1], b[1], t[1]),
        mix(a[2], b[2], t[2]),
    ]
}

#[inline]
fn clamp3(c: [f32; 3]) -> [f32; 3] {
    [
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
    ]
}

#[inline]
fn rgb(v: [f32; 4]) -> [f32; 3] {
    [v[0], v[1], v[2]]
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = (edge1 - edge0).max(1e-6);
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn rot(p: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}

#[inline]
fn len2(p: [f32; 2]) -> f32 {
    (p[0] * p[0] + p[1] * p[1]).sqrt()
}

#[inline]
fn hash21(p: [f32; 2]) -> f32 {
    let h = p[0] * 127.1 + p[1] * 311.7;
    fract(h.sin() * 43758.547)
}

#[inline]
fn hash2(p: [f32; 2]) -> [f32; 2] {
    let q0 = p[0] * 127.1 + p[1] * 311.7;
    let q1 = p[0] * 269.5 + p[1] * 183.3;
    [fract(q0.sin() * 43758.547), fract(q1.sin() * 43758.547)]
}

fn noise(p: [f32; 2]) -> f32 {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = [
        f[0] * f[0] * (3.0 - 2.0 * f[0]),
        f[1] * f[1] * (3.0 - 2.0 * f[1]),
    ];
    let a = hash21(i);
    let b = hash21([i[0] + 1.0, i[1]]);
    let c = hash21([i[0], i[1] + 1.0]);
    let d = hash21([i[0] + 1.0, i[1] + 1.0]);
    mix(mix(a, b, u[0]), mix(c, d, u[0]), u[1])
}

fn fbm(p_in: [f32; 2], octaves: i32) -> f32 {
    let mut val = 0.0;
    let mut amp = 0.5;
    let mut pos = p_in;
    for i in 0..6 {
        if i >= octaves {
            break;
        }
        val += amp * noise(pos);
        pos = rot([pos[0] * 2.03 + 13.7, pos[1] * 2.03 + 7.3], 0.52);
        amp *= 0.5;
    }
    val
}

fn voronoi(x: [f32; 2], time: f32, jitter: f32) -> [f32; 3] {
    let n = [x[0].floor(), x[1].floor()];
    let f = [x[0] - n[0], x[1] - n[1]];
    let mut md1 = 8.0_f32;
    let mut md2 = 8.0_f32;
    let mut cell_id = 0.0_f32;

    for j in -1..=1 {
        for i in -1..=1 {
            let g = [i as f32, j as f32];
            let o = hash2([n[0] + g[0], n[1] + g[1]]);
            let anim = [
                0.5 + 0.5 * (time + TAU * o[0]).sin(),
                0.5 + 0.5 * (time + TAU * o[1]).sin(),
            ];
            let pt = [
                g[0] + mix(0.5, anim[0], jitter) - f[0],
                g[1] + mix(0.5, anim[1], jitter) - f[1],
            ];
            let dist = len2(pt);
            if dist < md1 {
                md2 = md1;
                md1 = dist;
                cell_id = o[0];
            } else if dist < md2 {
                md2 = dist;
            }
        }
    }
    [md1, md2 - md1, cell_id]
}

fn eval_mesh_gradient(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let c3 = rgb(p[2]);
    let c4 = rgb(p[3]);
    let t = time * p[4][0];
    let dist = p[5][0];
    let swirl = p[6][0];
    let grain = p[7][0];

    let centered = [uv[0] - 0.5, uv[1] - 0.5];
    let rad = len2(centered);
    let r = rot(centered, rad * swirl * 2.4 + (t * 0.4).sin() * 0.35);
    let mut q = [r[0] + 0.5, r[1] + 0.5];
    let wx = fbm([q[0] * 2.2 + t * 0.35, q[1] * 2.2 - t * 0.25], 3) - 0.5;
    let wy = fbm(
        [q[0] * 2.2 - t * 0.28 + 5.2, q[1] * 2.2 + t * 0.32 + 1.3],
        3,
    ) - 0.5;
    q[0] += wx * dist * 0.65;
    q[1] += wy * dist * 0.65;

    let pts = [
        [0.22 + 0.18 * (t * 0.7).sin(), 0.24 + 0.16 * (t * 0.6).cos()],
        [0.78 + 0.16 * (t * 0.8).cos(), 0.26 + 0.18 * (t * 0.5).sin()],
        [
            0.25 + 0.17 * (t * 0.55).cos(),
            0.76 + 0.16 * (t * 0.75).sin(),
        ],
        [
            0.76 + 0.18 * (t * 0.65).sin(),
            0.74 + 0.17 * (t * 0.85).cos(),
        ],
    ];
    let colors = [c1, c2, c3, c4];
    let mut wsum = 0.0;
    let mut acc = [0.0; 3];
    for (pt, col) in pts.iter().zip(colors.iter()) {
        let dx = q[0] - pt[0];
        let dy = q[1] - pt[1];
        let w = 1.0 / (0.08 + (dx * dx + dy * dy) * 2.6);
        wsum += w;
        acc[0] += col[0] * w;
        acc[1] += col[1] * w;
        acc[2] += col[2] * w;
    }
    let g = (hash21([uv[0] * 512.0 + t * 17.0, uv[1] * 512.0 + t * 11.0]) - 0.5) * grain;
    let out = clamp3([acc[0] / wsum + g, acc[1] / wsum + g, acc[2] / wsum + g]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_aurora(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let bg = rgb(p[0]);
    let c1 = rgb(p[1]);
    let c2 = rgb(p[2]);
    let t = time * p[3][0];
    let scale = p[4][0].max(0.25);
    let intensity = p[5][0];
    let tilt = p[6][0];

    let rq = rot([uv[0] - 0.5, uv[1] - 0.5], tilt);
    let q = [rq[0] + 0.5, rq[1] + 0.5];
    let mut acc = [0.0; 3];

    for i in 0..4 {
        let fi = i as f32;
        let phase = q[0] * scale * (1.0 + fi * 0.28) + t * (0.45 + fi * 0.14) + fi * 1.7;
        let wave = 0.28
            + 0.14 * fi
            + 0.14 * phase.sin()
            + 0.09 * (fbm([phase * 0.45, fi * 2.1 + t * 0.18], 3) - 0.5);
        let dist_y = (q[1] - wave).abs();
        let curtain = (-dist_y * (9.5 - fi * 1.2)).exp();
        let rays = 0.55
            + 0.45
                * (q[0] * scale * 9.0 + fi * 3.1 - t * 1.4 + noise([q[0] * 6.0, t * 0.5]) * 4.0)
                    .sin();
        let band = curtain * rays * smoothstep(0.02, 0.35, 1.0 - q[1]);
        let tint = mix3(c1, c2, (fi / 3.0 + (q[1] - wave) * 1.8).clamp(0.0, 1.0));
        let weight = band * (0.45 + 0.15 * fi);
        acc[0] += tint[0] * weight;
        acc[1] += tint[1] * weight;
        acc[2] += tint[2] * weight;
    }

    let sky_mul = 0.85 + 0.3 * (1.0 - uv[1]);
    let out = clamp3([
        bg[0] * sky_mul + acc[0] * intensity,
        bg[1] * sky_mul + acc[1] * intensity,
        bg[2] * sky_mul + acc[2] * intensity,
    ]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_liquid_metal(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let tint = rgb(p[0]);
    let hi = rgb(p[1]);
    let lo = rgb(p[2]);
    let t = time * p[3][0];
    let scale = p[4][0].max(0.25);
    let contrast = p[5][0].max(0.2);
    let disp = p[6][0];

    let q = [uv[0] * scale, uv[1] * scale];
    let w1 = [
        fbm([q[0] + t * 0.32, q[1] - t * 0.24], 4),
        fbm([q[0] + 5.2 - t * 0.21, q[1] + 1.3 + t * 0.29], 4),
    ];
    let w2 = [q[0] + 2.1 * (w1[0] - 0.5), q[1] + 2.1 * (w1[1] - 0.5)];
    let h0 = fbm([w2[0] + t * 0.15, w2[1] + t * 0.12], 4);
    let hx = fbm([w2[0] + 0.03 + t * 0.15, w2[1] + t * 0.12], 4);
    let hy = fbm([w2[0] + t * 0.15, w2[1] + 0.03 + t * 0.12], 4);

    let grad = [(hx - h0) * 18.0, (hy - h0) * 18.0];
    let ang = grad[1].atan2(grad[0]) + h0 * TAU * 1.4;
    let env = [
        (0.5 + 0.5 * (ang * 2.0 + disp * 1.4).sin())
            .clamp(0.0, 1.0)
            .powf(contrast),
        (0.5 + 0.5 * (ang * 2.0).sin())
            .clamp(0.0, 1.0)
            .powf(contrast),
        (0.5 + 0.5 * (ang * 2.0 - disp * 1.4).sin())
            .clamp(0.0, 1.0)
            .powf(contrast),
    ];
    let spec = (0.5 + 0.5 * (ang * 3.0 + len2(grad)).cos())
        .clamp(0.0, 1.0)
        .powf(6.0);
    let base = mix3v(lo, tint, env);
    let out = clamp3(mix3(base, hi, spec * 0.72));
    [out[0], out[1], out[2], 1.0]
}

fn eval_grain_gradient(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let c3 = rgb(p[2]);
    let ang = p[3][0] * PI / 180.0;
    let grain = p[4][0];
    let softness = p[5][0].max(0.05);
    let t = time * p[6][0];

    let r = rot([uv[0] - 0.5, uv[1] - 0.5], ang);
    let wave = 0.08 * (r[1] * 4.5 + t * 1.1).sin()
        + 0.06 * (noise([uv[0] * 3.2 + t * 0.4, uv[1] * 3.2 - t * 0.3]) - 0.5);
    let axis = (0.5 + (r[0] + wave) / (softness * 1.4).max(0.15)).clamp(0.0, 1.0);

    let s1 = smoothstep(0.0, 0.55, axis);
    let s2 = smoothstep(0.45, 1.0, axis);
    let col = mix3(mix3(c1, c2, s1), c3, s2);

    let g1 = hash21([
        (uv[0] * 420.0).floor() + (t * 24.0).floor(),
        (uv[1] * 420.0).floor() + 3.1,
    ]) - 0.5;
    let g2 = hash21([
        (uv[0] * 210.0).floor() + 7.3,
        (uv[1] * 210.0).floor() + (t * 12.0).floor(),
    ]) - 0.5;
    let g = (g1 * 0.7 + g2 * 0.3) * grain;
    let out = clamp3([col[0] + g, col[1] + g, col[2] + g]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_halftone(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let fg = rgb(p[0]);
    let bg = rgb(p[1]);
    let scale = p[2][0].max(2.0);
    let ang = p[3][0] * PI / 180.0;
    let contrast = p[4][0].max(0.1);
    let soft = p[5][0].max(0.005);

    let r = rot([uv[0] - 0.5, uv[1] - 0.5], ang);
    let q = [r[0] * scale + time * 0.35, r[1] * scale];
    let cell = [fract(q[0]) - 0.5, fract(q[1]) - 0.5];
    let fp = [(q[0].floor() + 0.5) / scale, (q[1].floor() + 0.5) / scale];
    let tone_raw = 0.55 - 0.42 * len2(fp) + 0.16 * (fp[0] * 5.0 + fp[1] * 3.0 + time * 0.6).sin();
    let tone = ((tone_raw - 0.5) * contrast + 0.5).clamp(0.05, 0.95);

    let radius = 0.48 * tone.sqrt();
    let dist = len2(cell);
    let mask = 1.0 - smoothstep((radius - soft).max(0.0), radius + soft, dist);
    let out = clamp3(mix3(bg, fg, mask));
    [out[0], out[1], out[2], 1.0]
}

fn eval_dot_matrix(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let fg = rgb(p[0]);
    let bg = rgb(p[1]);
    let spacing = p[2][0].max(2.0);
    let base_r = p[3][0].clamp(0.03, 0.49);
    let t = time * p[4][0];
    let wave_amp = p[5][0];

    let grid = [uv[0] * spacing, uv[1] * spacing];
    let cell_uv = [
        (grid[0].floor() + 0.5) / spacing,
        (grid[1].floor() + 0.5) / spacing,
    ];
    let local = [fract(grid[0]) - 0.5, fract(grid[1]) - 0.5];

    let d_center = len2([cell_uv[0] - 0.5, cell_uv[1] - 0.5]);
    let w1 = (d_center * 16.0 - t * 3.2).sin();
    let w2 = ((cell_uv[0] - cell_uv[1]) * 10.0 + t * 2.1).cos();
    let pulse = 0.5 + 0.5 * (0.65 * w1 + 0.35 * w2);

    let r = (base_r * (1.0 + (pulse - 0.5) * wave_amp * 0.95)).clamp(0.03, 0.48);
    let dist = len2(local);
    let core = 1.0 - smoothstep((r - 0.05).max(0.0), r + 0.04, dist);
    let glow = (-dist * 5.0).exp() * 0.25 * pulse;
    let out = clamp3(mix3(bg, fg, (core + glow).clamp(0.0, 1.0)));
    [out[0], out[1], out[2], 1.0]
}

fn eval_voronoi_preset(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let edge_c = rgb(p[2]);
    let scale = p[3][0].max(0.5);
    let t = time * p[4][0];
    let edge_w = p[5][0].max(0.005);
    let jitter = p[6][0].clamp(0.0, 1.0);

    let v = voronoi([uv[0] * scale, uv[1] * scale], t, jitter);
    let cell_fill = mix3(c1, c2, (v[2] * 0.75 + (1.0 - v[0]) * 0.35).clamp(0.0, 1.0));
    let edge_mask = 1.0 - smoothstep(edge_w * 0.4, edge_w * 1.4 + 0.005, v[1]);
    let out = clamp3(mix3(cell_fill, edge_c, edge_mask));
    [out[0], out[1], out[2], 1.0]
}

fn eval_ripple(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let center = [p[2][0], p[2][1]];
    let freq = p[3][0].max(1.0);
    let t = time * p[4][0];
    let amp = p[5][0];
    let decay = p[6][0].max(0.0);

    let d1 = len2([uv[0] - center[0], uv[1] - center[1]]);
    let d2 = len2([uv[0] - (1.0 - center[0]), uv[1] - (1.0 - center[1])]);
    let primary = (d1 * freq - t * 3.0).sin() * (-d1 * decay).exp();
    let secondary = 0.35 * (d2 * freq * 0.75 - t * 2.2).sin() * (-d2 * (decay + 0.6)).exp();
    let crest = (0.5 + 0.5 * (primary + secondary) * amp).clamp(0.0, 1.0);
    let spec = crest.powf(4.0) * 0.25;
    let base = mix3(c1, c2, crest);
    let out = clamp3([base[0] + spec, base[1] + spec, base[2] + spec]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_noise_field(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let scale = p[2][0].max(0.25);
    let t = time * p[3][0];
    let octaves = (p[4][0].round() as i32).clamp(1, 6);
    let contours = p[5][0].max(0.0);

    let q = [uv[0] * scale, uv[1] * scale];
    let warp = [
        fbm([q[0] + t * 0.25, q[1]], octaves),
        fbm([q[0] + 3.7, q[1] - t * 0.22], octaves),
    ];
    let n = fbm(
        [
            q[0] + warp[0] * 1.35 + t * 0.12,
            q[1] + warp[1] * 1.35 - t * 0.1,
        ],
        octaves,
    );
    let mut col = mix3(c1, c2, n.clamp(0.0, 1.0));

    if contours >= 0.5 {
        let band = (fract(n * contours) - 0.5).abs();
        let line = 1.0 - smoothstep(0.02, 0.09, band);
        let hi = mix3(c2, [1.0, 1.0, 1.0], 0.35);
        col = mix3(col, hi, line * 0.65);
    }
    let out = clamp3(col);
    [out[0], out[1], out[2], 1.0]
}

fn eval_god_rays(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let bg = rgb(p[0]);
    let ray_c = rgb(p[1]);
    let ang = p[2][0] * PI / 180.0;
    let density = p[3][0].max(1.0);
    let t = time * p[4][0];
    let intensity = p[5][0];
    let falloff = p[6][0].max(0.1);

    let origin = [0.5 + ang.sin() * 0.7, -0.25];
    let delta = [uv[0] - origin[0], uv[1] - origin[1]];
    let dist = len2(delta);
    let theta = delta[1].atan2(delta[0]);

    let r1 = 0.5 + 0.5 * (theta * density + t * 0.9).sin();
    let r2 = 0.5 + 0.5 * (theta * (density * 1.73) - t * 1.25 + 1.4).sin();
    let shimmer = noise([theta * density * 0.45, dist * 2.2 - t * 0.6]);
    let shafts = (r1 * 0.55 + r2 * 0.45).clamp(0.0, 1.0).powi(2) * (0.55 + 0.45 * shimmer);
    let atten = (-dist * falloff).exp();
    let factor = shafts * atten * intensity * 1.45;

    let out = clamp3([
        bg[0] + ray_c[0] * factor,
        bg[1] + ray_c[1] * factor,
        bg[2] + ray_c[2] * factor,
    ]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_chromatic_glass(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let flutes = p[2][0].max(1.0);
    let disp = p[3][0];
    let ang = p[4][0] * PI / 180.0;
    let t = time * p[5][0];
    let frost = p[6][0];

    let rq = rot([uv[0] - 0.5, uv[1] - 0.5], ang);
    let r = [rq[0] + 0.5, rq[1] + 0.5];
    let rib_x = fract(r[0] * flutes) - 0.5;
    let lens = (rib_x * PI).sin();
    let micro = (noise([uv[0] * 90.0, uv[1] * 90.0]) - 0.5) * frost * 0.25;
    let sweep = 0.1 * (t + r[0] * 3.0).sin();

    let shift_r = (r[1] + lens * (0.14 + disp * 0.09) + sweep + micro).clamp(0.0, 1.0);
    let shift_g = (r[1] + lens * 0.14 + sweep + micro).clamp(0.0, 1.0);
    let shift_b = (r[1] + lens * (0.14 - disp * 0.09) + sweep + micro).clamp(0.0, 1.0);

    let ridge = (1.0 - (rib_x.abs() * 2.0).min(1.0)).powi(3) * 0.24;
    let out = clamp3([
        mix(c1[0], c2[0], shift_r) + ridge,
        mix(c1[1], c2[1], shift_g) + ridge,
        mix(c1[2], c2[2], shift_b) + ridge,
    ]);
    [out[0], out[1], out[2], 1.0]
}

fn eval_warp_stripes(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = rgb(p[0]);
    let c2 = rgb(p[1]);
    let c3 = rgb(p[2]);
    let count = p[3][0].max(1.0);
    let warp = p[4][0];
    let t = time * p[5][0];
    let ang = p[6][0] * PI / 180.0;

    let r = rot([uv[0] - 0.5, uv[1] - 0.5], ang);
    let bend = warp
        * (0.32 * (r[1] * 6.2 + t * 1.4).sin() + 0.18 * (r[1] * 11.5 - t * 1.9 + r[0] * 2.5).cos());
    let phase = sh_mod((r[0] + 0.5) * count + bend, 3.0);

    let col = if phase < 1.0 {
        mix3(c1, c2, smoothstep(0.84, 0.99, phase))
    } else if phase < 2.0 {
        mix3(c2, c3, smoothstep(1.84, 1.99, phase))
    } else {
        mix3(c3, c1, smoothstep(2.84, 2.99, phase))
    };
    let out = clamp3(col);
    [out[0], out[1], out[2], 1.0]
}

fn eval_custom_fallback(uv: [f32; 2], time: f32, p: &[[f32; 4]; MAX_PARAMS]) -> [f32; 4] {
    let c1 = if p[0][3] > 0.0 {
        rgb(p[0])
    } else {
        [0.2, 0.4, 0.9]
    };
    let c2 = if p[1][3] > 0.0 {
        rgb(p[1])
    } else {
        [0.95, 0.35, 0.6]
    };
    let w = (0.5 + 0.5 * (uv[0] * 4.0 + uv[1] * 3.0 + time).sin()).clamp(0.0, 1.0);
    let out = clamp3(mix3(c1, c2, w));
    [out[0], out[1], out[2], 1.0]
}
