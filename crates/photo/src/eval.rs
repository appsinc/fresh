//! Exact CPU reference pixel grader and matching WGSL fragment grading function.

use std::f32::consts::{SQRT_2, TAU};

use crate::grade::PhotoGrade;
use crate::mask::{eval_mask_weight, smoothstep_exact};

/// Evaluates `grade` on a single encoded sRGB pixel (`0.0..=1.0`, straight alpha)
/// at normalized image coordinate `uv` (`0.0..=1.0`).
///
/// Uses the exact packed 12-`vec4` uniform layout and math as [`photo_grade_wgsl`].
pub fn grade_pixel_cpu(rgba: [f32; 4], uv: [f32; 2], grade: &PhotoGrade) -> [f32; 4] {
    let packed = grade.pack_uniforms();
    grade_pixel_packed(rgba, uv, &packed)
}

/// Evaluates a pre-packed 12-`vec4` photo uniform block on a single sRGB pixel.
///
/// Matches the WGSL `apply_photo_grade(rgba, uv, g)` function step-for-step.
pub fn grade_pixel_packed(rgba: [f32; 4], uv: [f32; 2], g: &[[f32; 4]; 12]) -> [f32; 4] {
    // Before / After split compare: left of split returns ungraded source pixel.
    let split = g[5][2];
    if split >= 0.0 && uv[0] < split {
        return rgba;
    }

    let mut exposure = g[0][0];
    let mut contrast = g[0][1];
    let highlights = g[0][2];
    let shadows = g[0][3];

    let whites = g[1][0];
    let blacks = g[1][1];
    let mut temperature = g[1][2];
    let tint = g[1][3];

    let vibrance = g[2][0];
    let mut saturation = g[2][1];
    let hue_rad = g[2][2];
    let fade = g[2][3];

    let vignette = g[3][0];
    let grain = g[3][1];
    let clarity = g[3][2];
    let sharpen = g[3][3];

    // Local adjustment mask (first active mask packed into rows 8..10).
    if g[5][3] > 0.5 && g[8][3] > 0.5 {
        let w = eval_mask_weight(
            uv,
            g[8][0],
            g[8][1] > 0.5,
            g[8][2],
            [g[9][0], g[9][1]],
            [g[9][2], g[9][3]],
        );
        exposure += g[10][0] * w;
        contrast += g[10][1] * w;
        saturation += g[10][2] * w;
        temperature += g[10][3] * w;
    }

    // 1. Convert sRGB to linear light for physically accurate exposure & white balance.
    let mut rgb = [
        srgb_to_linear_ch(rgba[0]),
        srgb_to_linear_ch(rgba[1]),
        srgb_to_linear_ch(rgba[2]),
    ];

    // 2. Exposure in linear light (EV stops: +1.0 doubles linear energy).
    let exp_mul = exposure.exp2();
    rgb[0] *= exp_mul;
    rgb[1] *= exp_mul;
    rgb[2] *= exp_mul;

    // 3. White balance (temperature & tint) in linear light.
    let wb_r = (temperature * 0.35 + tint * 0.15).exp2();
    let wb_g = (-tint * 0.25).exp2();
    let wb_b = (-temperature * 0.35 + tint * 0.15).exp2();
    rgb[0] *= wb_r;
    rgb[1] *= wb_g;
    rgb[2] *= wb_b;

    // 4. Convert back to perceptual sRGB for tonal controls, curves, and color grading.
    rgb = [
        linear_to_srgb_ch(rgb[0]),
        linear_to_srgb_ch(rgb[1]),
        linear_to_srgb_ch(rgb[2]),
    ];

    // 5. Highlights, shadows, whites, blacks.
    let luma0 = luma(rgb);
    let inv_luma = 1.0 - luma0;
    let shadow_w = inv_luma * inv_luma;
    let highlight_w = luma0 * luma0;
    let black_w = shadow_w * inv_luma;
    let white_w = highlight_w * luma0;
    let tone_delta = shadows * 0.35 * shadow_w
        + highlights * 0.35 * highlight_w
        + blacks * 0.25 * black_w
        + whites * 0.25 * white_w;
    rgb[0] += tone_delta;
    rgb[1] += tone_delta;
    rgb[2] += tone_delta;

    // 6. Contrast around perceptual mid-gray (0.5).
    let c_factor = (1.0 + contrast * 0.65).max(0.05);
    rgb[0] = (rgb[0] - 0.5) * c_factor + 0.5;
    rgb[1] = (rgb[1] - 0.5) * c_factor + 0.5;
    rgb[2] = (rgb[2] - 0.5) * c_factor + 0.5;

    // 7. Clarity (midtone punch) and Sharpen (micro-contrast crispness).
    let luma1 = luma(clamp_rgb(rgb));
    let mid_w = 4.0 * luma1 * (1.0 - luma1);
    let clarity_scale = clarity * 0.25 * mid_w;
    rgb[0] += (rgb[0] - 0.5) * clarity_scale;
    rgb[1] += (rgb[1] - 0.5) * clarity_scale;
    rgb[2] += (rgb[2] - 0.5) * clarity_scale;

    if sharpen > 1e-5 {
        let luma_sh = luma(clamp_rgb(rgb));
        let sh_chroma = sharpen * 0.12;
        let sh_mid = sharpen * 0.08 * mid_w;
        rgb[0] += (rgb[0] - luma_sh) * sh_chroma + (rgb[0] - 0.5) * sh_mid;
        rgb[1] += (rgb[1] - luma_sh) * sh_chroma + (rgb[1] - 0.5) * sh_mid;
        rgb[2] += (rgb[2] - luma_sh) * sh_chroma + (rgb[2] - 0.5) * sh_mid;
    }

    rgb = clamp_rgb(rgb);

    // 8. 5-point piecewise cubic Hermite tone curve.
    let y0 = g[4][0];
    let y1 = g[4][1];
    let y2 = g[4][2];
    let y3 = g[4][3];
    let y4 = g[5][0];
    rgb = [
        eval_curve_ch(rgb[0], y0, y1, y2, y3, y4),
        eval_curve_ch(rgb[1], y0, y1, y2, y3, y4),
        eval_curve_ch(rgb[2], y0, y1, y2, y3, y4),
    ];

    // 9. Hue rotation in HSV space.
    if hue_rad.abs() > 1e-5 {
        let mut hsv = rgb_to_hsv(rgb);
        hsv[0] = gl_fract(hsv[0] + hue_rad / TAU);
        rgb = hsv_to_rgb(hsv);
    }

    // 10. Vibrance (protects already-saturated colors).
    if vibrance.abs() > 1e-5 {
        let max_c = rgb[0].max(rgb[1].max(rgb[2]));
        let min_c = rgb[0].min(rgb[1].min(rgb[2]));
        let vib_weight = 1.0 - (max_c - min_c);
        let luma_v = luma(rgb);
        let vib_mix = 1.0 + vibrance * 0.75 * vib_weight;
        rgb = mix_rgb([luma_v, luma_v, luma_v], rgb, vib_mix);
    }

    // 11. Global saturation (-1.0 produces exact neutral grayscale).
    let sat_mix = (1.0 + saturation).max(0.0);
    let luma_s = luma(rgb);
    rgb = mix_rgb([luma_s, luma_s, luma_s], rgb, sat_mix);
    rgb = clamp_rgb(rgb);

    // 12. Split toning (shadow and highlight tinting with balance crossover).
    let sh_sat = g[6][3];
    let hi_sat = g[7][3];
    if sh_sat > 1e-5 || hi_sat > 1e-5 {
        let luma_st = luma(rgb);
        let pivot = (0.5 - g[5][1] * 0.35).clamp(0.1, 0.9);
        let hi_w = smoothstep_exact(pivot - 0.35, pivot + 0.35, luma_st);
        let sh_w = 1.0 - hi_w;
        if sh_sat > 1e-5 {
            let sh_scale = luma_st.max(0.15);
            let sh_target = [g[6][0] * sh_scale, g[6][1] * sh_scale, g[6][2] * sh_scale];
            rgb = mix_rgb(rgb, sh_target, sh_sat * 0.35 * sh_w);
        }
        if hi_sat > 1e-5 {
            let hi_target = mix_rgb(rgb, [g[7][0], g[7][1], g[7][2]], 0.65);
            rgb = mix_rgb(rgb, hi_target, hi_sat * 0.30 * hi_w);
        }
    }

    // 13. Matte fade (lifts black floor).
    if fade > 1e-5 {
        let floor_val = fade * 0.22;
        rgb[0] = rgb[0] * (1.0 - floor_val) + floor_val;
        rgb[1] = rgb[1] * (1.0 - floor_val) + floor_val;
        rgb[2] = rgb[2] * (1.0 - floor_val) + floor_val;
    }

    // 14. Vignette (negative darkens corners, positive brightens corners).
    if vignette.abs() > 1e-5 {
        let dx = uv[0] - 0.5;
        let dy = uv[1] - 0.5;
        let dist = (dx * dx + dy * dy).sqrt() * SQRT_2;
        let vig_mask = smoothstep_exact(0.35, 1.05, dist);
        if vignette < 0.0 {
            let mul = (1.0 + vignette * 0.85 * vig_mask).max(0.0);
            rgb[0] *= mul;
            rgb[1] *= mul;
            rgb[2] *= mul;
        } else {
            rgb = mix_rgb(rgb, [1.0, 1.0, 1.0], vignette * 0.75 * vig_mask);
        }
    }

    // 15. Monochrome hash-based film grain (preserves neutral grayscale).
    if grain > 1e-5 {
        let n = hash12([uv[0] * 1024.0, uv[1] * 1024.0]) - 0.5;
        let delta = n * grain * 0.16;
        rgb[0] += delta;
        rgb[1] += delta;
        rgb[2] += delta;
    }

    rgb = clamp_rgb(rgb);
    [rgb[0], rgb[1], rgb[2], rgba[3]]
}

/// Grades an entire tightly packed RGBA8 image buffer on the CPU.
pub fn grade_image_rgba(rgba: &[u8], width: u32, height: u32, grade: &PhotoGrade) -> Vec<u8> {
    let total_pixels = (width as usize).saturating_mul(height as usize);
    let available = rgba.len() / 4;
    let count = total_pixels.min(available);
    if count == 0 || width == 0 || height == 0 {
        return Vec::new();
    }
    if grade.is_identity() && grade.before_after.is_none() {
        return rgba[..count * 4].to_vec();
    }

    let packed = grade.pack_uniforms();
    let mut out = vec![0u8; count * 4];
    let w_f = width as f32;
    let h_f = height as f32;

    for idx in 0..count {
        let x = idx % (width as usize);
        let y = idx / (width as usize);
        let u = (x as f32 + 0.5) / w_f;
        let v = (y as f32 + 0.5) / h_f;
        let off = idx * 4;
        let px = [
            f32::from(rgba[off]) / 255.0,
            f32::from(rgba[off + 1]) / 255.0,
            f32::from(rgba[off + 2]) / 255.0,
            f32::from(rgba[off + 3]) / 255.0,
        ];
        let graded = grade_pixel_packed(px, [u, v], &packed);
        out[off] = (graded[0].clamp(0.0, 1.0) * 255.0).round() as u8;
        out[off + 1] = (graded[1].clamp(0.0, 1.0) * 255.0).round() as u8;
        out[off + 2] = (graded[2].clamp(0.0, 1.0) * 255.0).round() as u8;
        out[off + 3] = (graded[3].clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    out
}

/// Returns the standalone WGSL module defining
/// `fn apply_photo_grade(rgba: vec4<f32>, uv: vec2<f32>, g: array<vec4<f32>, 12>) -> vec4<f32>`.
///
/// All internal helpers are prefixed with `pg_` so this source can be
/// concatenated directly into `crates/canvas`'s combined WGSL shader without
/// symbol collisions.
pub fn photo_grade_wgsl() -> &'static str {
    PHOTO_GRADE_WGSL
}

#[inline]
pub(crate) fn srgb_to_linear_ch(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_ch(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn luma(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

#[inline]
fn clamp_rgb(rgb: [f32; 3]) -> [f32; 3] {
    [
        rgb[0].clamp(0.0, 1.0),
        rgb[1].clamp(0.0, 1.0),
        rgb[2].clamp(0.0, 1.0),
    ]
}

#[inline]
fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn gl_fract(x: f32) -> f32 {
    x - x.floor()
}

fn eval_curve_ch(x_in: f32, y0: f32, y1: f32, y2: f32, y3: f32, y4: f32) -> f32 {
    let x = x_in.clamp(0.0, 1.0);
    let d0 = y1 - y0;
    let d1 = y2 - y1;
    let d2 = y3 - y2;
    let d3 = y4 - y3;
    let m0 = d0;
    let m1 = 0.5 * (d0 + d1);
    let m2 = 0.5 * (d1 + d2);
    let m3 = 0.5 * (d2 + d3);
    let m4 = d3;

    let (p0, p1, t0, t1, raw_u) = if x >= 0.75 {
        (y3, y4, m3, m4, (x - 0.75) * 4.0)
    } else if x >= 0.5 {
        (y2, y3, m2, m3, (x - 0.5) * 4.0)
    } else if x >= 0.25 {
        (y1, y2, m1, m2, (x - 0.25) * 4.0)
    } else {
        (y0, y1, m0, m1, x * 4.0)
    };

    let u = raw_u.clamp(0.0, 1.0);
    let u2 = u * u;
    let u3 = u2 * u;
    let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
    let h10 = u3 - 2.0 * u2 + u;
    let h01 = -2.0 * u3 + 3.0 * u2;
    let h11 = u3 - u2;
    (h00 * p0 + h10 * t0 + h01 * p1 + h11 * t1).clamp(0.0, 1.0)
}

fn rgb_to_hsv(c: [f32; 3]) -> [f32; 3] {
    let max_c = c[0].max(c[1].max(c[2]));
    let min_c = c[0].min(c[1].min(c[2]));
    let delta = max_c - min_c;
    let mut h = 0.0;
    if delta > 1e-6 {
        if max_c == c[0] {
            h = (c[1] - c[2]) / delta;
            if c[1] < c[2] {
                h += 6.0;
            }
        } else if max_c == c[1] {
            h = (c[2] - c[0]) / delta + 2.0;
        } else {
            h = (c[0] - c[1]) / delta + 4.0;
        }
        h /= 6.0;
    }
    let s = if max_c > 1e-6 { delta / max_c } else { 0.0 };
    [gl_fract(h), s, max_c]
}

fn hsv_to_rgb(hsv: [f32; 3]) -> [f32; 3] {
    let h = gl_fract(hsv[0]) * 6.0;
    let s = hsv[1].clamp(0.0, 1.0);
    let v = hsv[2].clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (gl_fract(h * 0.5) * 2.0 - 1.0).abs());
    let m = v - c;
    let base = if h < 1.0 {
        [c, x, 0.0]
    } else if h < 2.0 {
        [x, c, 0.0]
    } else if h < 3.0 {
        [0.0, c, x]
    } else if h < 4.0 {
        [0.0, x, c]
    } else if h < 5.0 {
        [x, 0.0, c]
    } else {
        [c, 0.0, x]
    };
    [base[0] + m, base[1] + m, base[2] + m]
}

fn hash12(p: [f32; 2]) -> f32 {
    let mut p3 = [
        gl_fract(p[0] * 0.1031),
        gl_fract(p[1] * 0.1031),
        gl_fract(p[0] * 0.1031),
    ];
    let d = p3[0] * (p3[1] + 33.33) + p3[1] * (p3[2] + 33.33) + p3[2] * (p3[0] + 33.33);
    p3[0] += d;
    p3[1] += d;
    p3[2] += d;
    gl_fract((p3[0] + p3[1]) * p3[2])
}

const PHOTO_GRADE_WGSL: &str = r#"
// Non-destructive photo grading fragment module matching `crates/photo`.
// Expects encoded sRGB `rgba` (straight alpha), normalized image `uv`,
// and 12 packed `vec4<f32>` uniform rows from `PhotoGrade::pack_uniforms()`.

fn pg_smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let denom = max(e1 - e0, 1e-5);
    let t = clamp((x - e0) / denom, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn pg_luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn pg_srgb_to_linear_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if x <= 0.04045 {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn pg_linear_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if x <= 0.0031308 {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn pg_srgb_to_linear(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        pg_srgb_to_linear_ch(rgb.r),
        pg_srgb_to_linear_ch(rgb.g),
        pg_srgb_to_linear_ch(rgb.b),
    );
}

fn pg_linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        pg_linear_to_srgb_ch(rgb.r),
        pg_linear_to_srgb_ch(rgb.g),
        pg_linear_to_srgb_ch(rgb.b),
    );
}

fn pg_eval_curve_ch(x_in: f32, y0: f32, y1: f32, y2: f32, y3: f32, y4: f32) -> f32 {
    let x = clamp(x_in, 0.0, 1.0);
    let d0 = y1 - y0;
    let d1 = y2 - y1;
    let d2 = y3 - y2;
    let d3 = y4 - y3;
    let m0 = d0;
    let m1 = 0.5 * (d0 + d1);
    let m2 = 0.5 * (d1 + d2);
    let m3 = 0.5 * (d2 + d3);
    let m4 = d3;

    var p0: f32 = y0;
    var p1: f32 = y1;
    var t0: f32 = m0;
    var t1: f32 = m1;
    var u: f32 = x * 4.0;
    if x >= 0.75 {
        p0 = y3;
        p1 = y4;
        t0 = m3;
        t1 = m4;
        u = (x - 0.75) * 4.0;
    } else if x >= 0.5 {
        p0 = y2;
        p1 = y3;
        t0 = m2;
        t1 = m3;
        u = (x - 0.5) * 4.0;
    } else if x >= 0.25 {
        p0 = y1;
        p1 = y2;
        t0 = m1;
        t1 = m2;
        u = (x - 0.25) * 4.0;
    }

    u = clamp(u, 0.0, 1.0);
    let u2 = u * u;
    let u3 = u2 * u;
    let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
    let h10 = u3 - 2.0 * u2 + u;
    let h01 = -2.0 * u3 + 3.0 * u2;
    let h11 = u3 - u2;
    return clamp(h00 * p0 + h10 * t0 + h01 * p1 + h11 * t1, 0.0, 1.0);
}

fn pg_rgb_to_hsv(c: vec3<f32>) -> vec3<f32> {
    let max_c = max(c.r, max(c.g, c.b));
    let min_c = min(c.r, min(c.g, c.b));
    let delta = max_c - min_c;
    var h: f32 = 0.0;
    if delta > 1e-6 {
        if max_c == c.r {
            h = (c.g - c.b) / delta;
            if c.g < c.b {
                h = h + 6.0;
            }
        } else if max_c == c.g {
            h = (c.b - c.r) / delta + 2.0;
        } else {
            h = (c.r - c.g) / delta + 4.0;
        }
        h = h / 6.0;
    }
    var s: f32 = 0.0;
    if max_c > 1e-6 {
        s = delta / max_c;
    }
    return vec3<f32>(fract(h), s, max_c);
}

fn pg_hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let h = fract(hsv.x) * 6.0;
    let s = clamp(hsv.y, 0.0, 1.0);
    let v = clamp(hsv.z, 0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - abs(fract(h * 0.5) * 2.0 - 1.0));
    let m = v - c;
    var base = vec3<f32>(0.0);
    if h < 1.0 {
        base = vec3<f32>(c, x, 0.0);
    } else if h < 2.0 {
        base = vec3<f32>(x, c, 0.0);
    } else if h < 3.0 {
        base = vec3<f32>(0.0, c, x);
    } else if h < 4.0 {
        base = vec3<f32>(0.0, x, c);
    } else if h < 5.0 {
        base = vec3<f32>(x, 0.0, c);
    } else {
        base = vec3<f32>(c, 0.0, x);
    }
    return base + vec3<f32>(m);
}

fn pg_hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + vec3<f32>(dot(p3, vec3<f32>(p3.y, p3.z, p3.x) + vec3<f32>(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn pg_mask_weight(
    uv: vec2<f32>,
    kind_f: f32,
    inv_f: f32,
    feather: f32,
    p0: vec2<f32>,
    p1: vec2<f32>,
) -> f32 {
    let f = clamp(feather, 0.0, 1.0);
    var w: f32 = 0.0;
    if kind_f < 0.5 {
        let radii = max(p1, vec2<f32>(1e-4));
        let dist = length((uv - p0) / radii);
        if f <= 1e-5 {
            if dist <= 1.0 {
                w = 1.0;
            } else {
                w = 0.0;
            }
        } else {
            w = 1.0 - pg_smoothstep(1.0 - f, 1.0, dist);
        }
    } else {
        let dir = p1 - p0;
        let len_sq = dot(dir, dir);
        if len_sq >= 1e-8 {
            let proj = dot(uv - p0, dir) / len_sq;
            if f <= 1e-5 {
                if proj <= 0.5 {
                    w = 1.0;
                } else {
                    w = 0.0;
                }
            } else {
                let half_span = 0.5 * f;
                w = 1.0 - pg_smoothstep(0.5 - half_span, 0.5 + half_span, proj);
            }
        }
    }
    if inv_f > 0.5 {
        w = 1.0 - w;
    }
    return clamp(w, 0.0, 1.0);
}

fn apply_photo_grade(rgba: vec4<f32>, uv: vec2<f32>, g: array<vec4<f32>, 12>) -> vec4<f32> {
    let split = g[5].z;
    if split >= 0.0 && uv.x < split {
        return rgba;
    }

    var exposure: f32 = g[0].x;
    var contrast: f32 = g[0].y;
    let highlights: f32 = g[0].z;
    let shadows: f32 = g[0].w;

    let whites: f32 = g[1].x;
    let blacks: f32 = g[1].y;
    var temperature: f32 = g[1].z;
    let tint: f32 = g[1].w;

    let vibrance: f32 = g[2].x;
    var saturation: f32 = g[2].y;
    let hue_rad: f32 = g[2].z;
    let fade: f32 = g[2].w;

    let vignette: f32 = g[3].x;
    let grain: f32 = g[3].y;
    let clarity: f32 = g[3].z;
    let sharpen: f32 = g[3].w;

    if g[5].w > 0.5 && g[8].w > 0.5 {
        let w = pg_mask_weight(uv, g[8].x, g[8].y, g[8].z, g[9].xy, g[9].zw);
        exposure = exposure + g[10].x * w;
        contrast = contrast + g[10].y * w;
        saturation = saturation + g[10].z * w;
        temperature = temperature + g[10].w * w;
    }

    var rgb = pg_srgb_to_linear(rgba.rgb);
    rgb = rgb * exp2(exposure);

    let wb_gain = vec3<f32>(
        exp2(temperature * 0.35 + tint * 0.15),
        exp2(-tint * 0.25),
        exp2(-temperature * 0.35 + tint * 0.15),
    );
    rgb = rgb * wb_gain;
    rgb = pg_linear_to_srgb(rgb);

    let luma0 = pg_luma(rgb);
    let inv_luma = 1.0 - luma0;
    let shadow_w = inv_luma * inv_luma;
    let highlight_w = luma0 * luma0;
    let black_w = shadow_w * inv_luma;
    let white_w = highlight_w * luma0;
    let tone_delta = shadows * 0.35 * shadow_w
        + highlights * 0.35 * highlight_w
        + blacks * 0.25 * black_w
        + whites * 0.25 * white_w;
    rgb = rgb + vec3<f32>(tone_delta);

    let c_factor = max(1.0 + contrast * 0.65, 0.05);
    rgb = (rgb - vec3<f32>(0.5)) * c_factor + vec3<f32>(0.5);

    let luma1 = pg_luma(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    let mid_w = 4.0 * luma1 * (1.0 - luma1);
    rgb = rgb + (rgb - vec3<f32>(0.5)) * (clarity * 0.25 * mid_w);

    if sharpen > 1e-5 {
        let luma_sh = pg_luma(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
        rgb = rgb
            + (rgb - vec3<f32>(luma_sh)) * (sharpen * 0.12)
            + (rgb - vec3<f32>(0.5)) * (sharpen * 0.08 * mid_w);
    }

    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));

    let y0 = g[4].x;
    let y1 = g[4].y;
    let y2 = g[4].z;
    let y3 = g[4].w;
    let y4 = g[5].x;
    rgb = vec3<f32>(
        pg_eval_curve_ch(rgb.r, y0, y1, y2, y3, y4),
        pg_eval_curve_ch(rgb.g, y0, y1, y2, y3, y4),
        pg_eval_curve_ch(rgb.b, y0, y1, y2, y3, y4),
    );

    if abs(hue_rad) > 1e-5 {
        var hsv = pg_rgb_to_hsv(rgb);
        hsv.x = fract(hsv.x + hue_rad / 6.28318530718);
        rgb = pg_hsv_to_rgb(hsv);
    }

    if abs(vibrance) > 1e-5 {
        let max_c = max(rgb.r, max(rgb.g, rgb.b));
        let min_c = min(rgb.r, min(rgb.g, rgb.b));
        let vib_weight = 1.0 - (max_c - min_c);
        let luma_v = pg_luma(rgb);
        rgb = mix(vec3<f32>(luma_v), rgb, 1.0 + vibrance * 0.75 * vib_weight);
    }

    let sat_mix = max(1.0 + saturation, 0.0);
    let luma_s = pg_luma(rgb);
    rgb = clamp(mix(vec3<f32>(luma_s), rgb, sat_mix), vec3<f32>(0.0), vec3<f32>(1.0));

    let sh_sat = g[6].w;
    let hi_sat = g[7].w;
    if sh_sat > 1e-5 || hi_sat > 1e-5 {
        let luma_st = pg_luma(rgb);
        let pivot = clamp(0.5 - g[5].y * 0.35, 0.1, 0.9);
        let hi_w = pg_smoothstep(pivot - 0.35, pivot + 0.35, luma_st);
        let sh_w = 1.0 - hi_w;
        if sh_sat > 1e-5 {
            let sh_scale = max(luma_st, 0.15);
            rgb = mix(rgb, g[6].xyz * sh_scale, sh_sat * 0.35 * sh_w);
        }
        if hi_sat > 1e-5 {
            let hi_target = mix(rgb, g[7].xyz, 0.65);
            rgb = mix(rgb, hi_target, hi_sat * 0.30 * hi_w);
        }
    }

    if fade > 1e-5 {
        let floor_val = fade * 0.22;
        rgb = rgb * (1.0 - floor_val) + vec3<f32>(floor_val);
    }

    if abs(vignette) > 1e-5 {
        let dist = length(uv - vec2<f32>(0.5, 0.5)) * 1.41421356;
        let vig_mask = pg_smoothstep(0.35, 1.05, dist);
        if vignette < 0.0 {
            rgb = rgb * max(1.0 + vignette * 0.85 * vig_mask, 0.0);
        } else {
            rgb = mix(rgb, vec3<f32>(1.0), vignette * 0.75 * vig_mask);
        }
    }

    if grain > 1e-5 {
        let n = pg_hash12(uv * 1024.0) - 0.5;
        rgb = rgb + vec3<f32>(n * grain * 0.16);
    }

    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(rgb, rgba.a);
}
"#;
