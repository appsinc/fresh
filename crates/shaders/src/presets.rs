//! The 12 built-in animated procedural shader presets.

use crate::params::ShaderParam;

/// Static definition of a built-in GPU shader preset.
#[derive(Debug, Clone)]
pub struct ShaderPreset {
    /// Stable preset identifier (e.g. `"mesh_gradient"`).
    pub id: &'static str,
    /// Numeric GPU dispatch identifier (`1..=12`).
    pub gpu_id: u32,
    /// Display name shown in the shader browser.
    pub name: &'static str,
    /// Grouping category (`"Gradients"`, `"Atmospheric"`, `"Materials"`, `"Patterns"`, `"Procedural"`).
    pub category: &'static str,
    /// Short single-sentence description for tooltips and MCP listings.
    pub description: &'static str,
    /// Whether animation is enabled by default when instantiating this preset.
    pub animated: bool,
    /// Three representative RGBA colors for quick swatch rendering.
    pub preview_colors: [[f32; 4]; 3],
    /// Factory returning the default ordered parameter list.
    pub params: fn() -> Vec<ShaderParam>,
    /// Self-contained starter WGSL snippet with `@param` pragmas for custom editing.
    pub starter_wgsl: &'static str,
}

/// Returns all 12 built-in shader presets in gallery order.
pub fn all_presets() -> &'static [ShaderPreset] {
    &PRESETS
}

/// Finds a built-in preset by its string identifier.
pub fn find_preset(id: &str) -> Option<&'static ShaderPreset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Finds a built-in preset by its numeric GPU identifier (`1..=12`).
pub fn find_preset_by_gpu_id(gpu_id: u32) -> Option<&'static ShaderPreset> {
    PRESETS.iter().find(|p| p.gpu_id == gpu_id)
}

fn mesh_gradient_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Color 1", [0.38, 0.24, 0.96, 1.0]),
        ShaderParam::color("color2", "Color 2", [0.98, 0.34, 0.56, 1.0]),
        ShaderParam::color("color3", "Color 3", [0.12, 0.78, 0.92, 1.0]),
        ShaderParam::color("color4", "Color 4", [0.98, 0.76, 0.28, 1.0]),
        ShaderParam::float("speed", "Speed", 0.6, 0.0, 3.0, 0.05),
        ShaderParam::float("distortion", "Distortion", 0.55, 0.0, 2.0, 0.05),
        ShaderParam::float("swirl", "Swirl", 0.45, 0.0, 2.0, 0.05),
        ShaderParam::float("grain", "Grain", 0.04, 0.0, 0.25, 0.01),
    ]
}

fn aurora_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("bg", "Background", [0.03, 0.05, 0.11, 1.0]),
        ShaderParam::color("color1", "Primary Ribbon", [0.12, 0.95, 0.65, 1.0]),
        ShaderParam::color("color2", "Secondary Ribbon", [0.48, 0.30, 0.98, 1.0]),
        ShaderParam::float("speed", "Speed", 0.5, 0.0, 3.0, 0.05),
        ShaderParam::float("scale", "Scale", 2.4, 0.5, 8.0, 0.1),
        ShaderParam::float("intensity", "Intensity", 1.15, 0.1, 2.5, 0.05),
        ShaderParam::float("tilt", "Tilt", 0.25, -1.5, 1.5, 0.05),
    ]
}

fn liquid_metal_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("tint", "Metal Tint", [0.78, 0.84, 0.92, 1.0]),
        ShaderParam::color("highlight", "Highlight", [0.98, 0.99, 1.00, 1.0]),
        ShaderParam::color("shadow", "Shadow", [0.08, 0.10, 0.16, 1.0]),
        ShaderParam::float("speed", "Speed", 0.55, 0.0, 3.0, 0.05),
        ShaderParam::float("scale", "Scale", 3.2, 0.5, 10.0, 0.1),
        ShaderParam::float("contrast", "Contrast", 1.35, 0.4, 3.0, 0.05),
        ShaderParam::float("dispersion", "Dispersion", 0.35, 0.0, 1.0, 0.05),
    ]
}

fn grain_gradient_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Color 1", [0.98, 0.42, 0.28, 1.0]),
        ShaderParam::color("color2", "Color 2", [0.96, 0.78, 0.42, 1.0]),
        ShaderParam::color("color3", "Color 3", [0.16, 0.22, 0.48, 1.0]),
        ShaderParam::float("angle", "Angle", 35.0, 0.0, 360.0, 1.0),
        ShaderParam::float("grain", "Grain", 0.12, 0.0, 0.4, 0.01),
        ShaderParam::float("softness", "Softness", 0.65, 0.05, 1.5, 0.05),
        ShaderParam::float("speed", "Speed", 0.35, 0.0, 3.0, 0.05),
    ]
}

fn halftone_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("fg", "Ink", [0.11, 0.12, 0.18, 1.0]),
        ShaderParam::color("bg", "Paper", [0.96, 0.94, 0.89, 1.0]),
        ShaderParam::float("scale", "Scale", 24.0, 4.0, 80.0, 1.0),
        ShaderParam::float("angle", "Angle", 30.0, 0.0, 180.0, 1.0),
        ShaderParam::float("contrast", "Contrast", 1.1, 0.2, 3.0, 0.05),
        ShaderParam::float("softness", "Softness", 0.08, 0.01, 0.5, 0.01),
    ]
}

fn dot_matrix_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("fg", "Dot Color", [0.24, 0.86, 0.98, 1.0]),
        ShaderParam::color("bg", "Background", [0.06, 0.08, 0.12, 1.0]),
        ShaderParam::float("spacing", "Spacing", 22.0, 6.0, 64.0, 1.0),
        ShaderParam::float("radius", "Radius", 0.32, 0.05, 0.48, 0.01),
        ShaderParam::float("speed", "Speed", 1.0, 0.0, 4.0, 0.05),
        ShaderParam::float("wave", "Wave", 0.65, 0.0, 1.5, 0.05),
    ]
}

fn voronoi_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Cell Base", [0.12, 0.20, 0.44, 1.0]),
        ShaderParam::color("color2", "Cell Accent", [0.26, 0.68, 0.86, 1.0]),
        ShaderParam::color("edge_color", "Edge Glow", [0.92, 0.98, 1.00, 1.0]),
        ShaderParam::float("scale", "Scale", 5.5, 1.0, 20.0, 0.25),
        ShaderParam::float("speed", "Speed", 0.6, 0.0, 3.0, 0.05),
        ShaderParam::float("edge_width", "Edge Width", 0.07, 0.01, 0.35, 0.01),
        ShaderParam::float("jitter", "Jitter", 0.85, 0.0, 1.0, 0.05),
    ]
}

fn ripple_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Trough", [0.07, 0.14, 0.28, 1.0]),
        ShaderParam::color("color2", "Crest", [0.28, 0.82, 0.96, 1.0]),
        ShaderParam::vec2("center", "Center", [0.5, 0.5], 0.0, 1.0, 0.01),
        ShaderParam::float("freq", "Frequency", 28.0, 4.0, 80.0, 1.0),
        ShaderParam::float("speed", "Speed", 2.2, 0.0, 8.0, 0.1),
        ShaderParam::float("amp", "Amplitude", 0.85, 0.1, 2.0, 0.05),
        ShaderParam::float("decay", "Decay", 1.8, 0.0, 6.0, 0.1),
    ]
}

fn noise_field_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Low", [0.09, 0.11, 0.16, 1.0]),
        ShaderParam::color("color2", "High", [0.92, 0.56, 0.24, 1.0]),
        ShaderParam::float("scale", "Scale", 3.5, 0.5, 16.0, 0.25),
        ShaderParam::float("speed", "Speed", 0.45, 0.0, 3.0, 0.05),
        ShaderParam::float("octaves", "Octaves", 4.0, 1.0, 6.0, 1.0),
        ShaderParam::float("contours", "Contours", 8.0, 0.0, 24.0, 1.0),
    ]
}

fn god_rays_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("bg", "Backdrop", [0.06, 0.07, 0.13, 1.0]),
        ShaderParam::color("ray_color", "Ray Color", [1.00, 0.86, 0.56, 1.0]),
        ShaderParam::float("angle", "Angle", -25.0, -90.0, 90.0, 1.0),
        ShaderParam::float("density", "Density", 10.0, 2.0, 32.0, 0.5),
        ShaderParam::float("speed", "Speed", 0.5, 0.0, 3.0, 0.05),
        ShaderParam::float("intensity", "Intensity", 1.1, 0.1, 2.5, 0.05),
        ShaderParam::float("falloff", "Falloff", 1.4, 0.2, 4.0, 0.1),
    ]
}

fn chromatic_glass_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Tint A", [0.16, 0.36, 0.94, 1.0]),
        ShaderParam::color("color2", "Tint B", [0.96, 0.32, 0.68, 1.0]),
        ShaderParam::float("flutes", "Flutes", 14.0, 2.0, 48.0, 1.0),
        ShaderParam::float("dispersion", "Dispersion", 0.55, 0.0, 1.5, 0.05),
        ShaderParam::float("angle", "Angle", 12.0, -90.0, 90.0, 1.0),
        ShaderParam::float("speed", "Speed", 0.5, 0.0, 3.0, 0.05),
        ShaderParam::float("frost", "Frost", 0.15, 0.0, 1.0, 0.02),
    ]
}

fn warp_stripes_params() -> Vec<ShaderParam> {
    vec![
        ShaderParam::color("color1", "Stripe 1", [0.08, 0.09, 0.14, 1.0]),
        ShaderParam::color("color2", "Stripe 2", [0.96, 0.95, 0.91, 1.0]),
        ShaderParam::color("color3", "Stripe 3", [0.95, 0.36, 0.22, 1.0]),
        ShaderParam::float("count", "Count", 9.0, 2.0, 32.0, 1.0),
        ShaderParam::float("warp", "Warp", 0.75, 0.0, 2.5, 0.05),
        ShaderParam::float("speed", "Speed", 0.7, 0.0, 3.0, 0.05),
        ShaderParam::float("angle", "Angle", 20.0, 0.0, 180.0, 1.0),
    ]
}

static PRESETS: [ShaderPreset; 12] = [
    ShaderPreset {
        id: "mesh_gradient",
        gpu_id: 1,
        name: "Mesh Gradient",
        category: "Gradients",
        description: "Flowing four-point color mesh with organic swirl distortion and film grain.",
        animated: true,
        preview_colors: [
            [0.38, 0.24, 0.96, 1.0],
            [0.98, 0.34, 0.56, 1.0],
            [0.12, 0.78, 0.92, 1.0],
        ],
        params: mesh_gradient_params,
        starter_wgsl: r#"// @param color1 color #613df5 Color 1
// @param color2 color #fa578f Color 2
// @param speed float 0.6 0.0 3.0 Speed
// @param swirl float 0.45 0.0 2.0 Swirl
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let t = time * p[2].x;
    let c = uv - vec2<f32>(0.5, 0.5);
    let ang = length(c) * p[3].x * 3.0 + t;
    let w = 0.5 + 0.5 * sin(uv.x * 4.0 + cos(uv.y * 4.0 + ang));
    return mix(p[0], p[1], w);
}"#,
    },
    ShaderPreset {
        id: "aurora",
        gpu_id: 2,
        name: "Aurora",
        category: "Atmospheric",
        description: "Layered northern lights curtains shimmering across a midnight sky.",
        animated: true,
        preview_colors: [
            [0.03, 0.05, 0.11, 1.0],
            [0.12, 0.95, 0.65, 1.0],
            [0.48, 0.30, 0.98, 1.0],
        ],
        params: aurora_params,
        starter_wgsl: r#"// @param bg color #080d1c Background
// @param color1 color #1ff2a6 Primary Ribbon
// @param color2 color #7a4dfa Secondary Ribbon
// @param speed float 0.5 0.0 3.0 Speed
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let t = time * p[3].x;
    let ribbon = exp(-abs(uv.y - 0.5 - 0.2 * sin(uv.x * 5.0 + t)) * 6.0);
    let col = mix(p[0].rgb, mix(p[1].rgb, p[2].rgb, uv.x), ribbon);
    return vec4<f32>(col, 1.0);
}"#,
    },
    ShaderPreset {
        id: "liquid_metal",
        gpu_id: 3,
        name: "Liquid Metal",
        category: "Materials",
        description: "Molten chrome fluid with specular environment bands and chromatic sheen.",
        animated: true,
        preview_colors: [
            [0.08, 0.10, 0.16, 1.0],
            [0.78, 0.84, 0.92, 1.0],
            [0.98, 0.99, 1.00, 1.0],
        ],
        params: liquid_metal_params,
        starter_wgsl: r#"// @param tint color #c7d6eb Metal Tint
// @param shadow color #141a29 Shadow
// @param speed float 0.55 0.0 3.0 Speed
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let t = time * p[2].x;
    let band = 0.5 + 0.5 * sin(uv.x * 8.0 + sin(uv.y * 6.0 + t) * 2.5);
    return mix(p[1], p[0], pow(band, 1.6));
}"#,
    },
    ShaderPreset {
        id: "grain_gradient",
        gpu_id: 4,
        name: "Grain Gradient",
        category: "Gradients",
        description: "Directional three-stop editorial gradient with tactile organic film grain.",
        animated: true,
        preview_colors: [
            [0.98, 0.42, 0.28, 1.0],
            [0.96, 0.78, 0.42, 1.0],
            [0.16, 0.22, 0.48, 1.0],
        ],
        params: grain_gradient_params,
        starter_wgsl: r#"// @param color1 color #fa6b47 Color 1
// @param color2 color #f5c76b Color 2
// @param grain float 0.12 0.0 0.4 Grain
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let n = fract(sin(dot(uv * 256.0 + time, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    let base = mix(p[0].rgb, p[1].rgb, uv.x);
    return vec4<f32>(clamp(base + vec3<f32>(n * p[2].x), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}"#,
    },
    ShaderPreset {
        id: "halftone",
        gpu_id: 5,
        name: "Halftone",
        category: "Patterns",
        description: "Print-inspired angled halftone dot screen with adjustable ink softness.",
        animated: false,
        preview_colors: [
            [0.96, 0.94, 0.89, 1.0],
            [0.52, 0.52, 0.54, 1.0],
            [0.11, 0.12, 0.18, 1.0],
        ],
        params: halftone_params,
        starter_wgsl: r#"// @param fg color #1c1f2e Ink
// @param bg color #f5f0e3 Paper
// @param scale float 24.0 4.0 80.0 Scale
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let cell = fract(uv * p[2].x) - vec2<f32>(0.5, 0.5);
    let r = mix(0.12, 0.44, uv.y);
    let d = smoothstep(r, r - 0.06, length(cell));
    return mix(p[1], p[0], d);
}"#,
    },
    ShaderPreset {
        id: "dot_matrix",
        gpu_id: 6,
        name: "Dot Matrix",
        category: "Patterns",
        description: "Precision LED dot grid pulsing with traveling interference waves.",
        animated: true,
        preview_colors: [
            [0.06, 0.08, 0.12, 1.0],
            [0.14, 0.46, 0.62, 1.0],
            [0.24, 0.86, 0.98, 1.0],
        ],
        params: dot_matrix_params,
        starter_wgsl: r#"// @param fg color #3ddbfa Dot Color
// @param bg color #0f141f Background
// @param spacing float 22.0 6.0 64.0 Spacing
// @param speed float 1.0 0.0 4.0 Speed
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let g = uv * p[2].x;
    let id = floor(g) / p[2].x;
    let pulse = 0.24 + 0.14 * sin(length(id - vec2<f32>(0.5, 0.5)) * 18.0 - time * p[3].x * 3.0);
    let dot_mask = smoothstep(pulse, pulse - 0.05, length(fract(g) - vec2<f32>(0.5, 0.5)));
    return mix(p[1], p[0], dot_mask);
}"#,
    },
    ShaderPreset {
        id: "voronoi",
        gpu_id: 7,
        name: "Voronoi",
        category: "Procedural",
        description: "Animated cellular mosaic with glowing crystalline edge boundaries.",
        animated: true,
        preview_colors: [
            [0.12, 0.20, 0.44, 1.0],
            [0.26, 0.68, 0.86, 1.0],
            [0.92, 0.98, 1.00, 1.0],
        ],
        params: voronoi_params,
        starter_wgsl: r#"// @param color1 color #1f3370 Cell Base
// @param color2 color #42addb Cell Accent
// @param scale float 5.5 1.0 20.0 Scale
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let g = fract(uv * p[2].x) - vec2<f32>(0.5, 0.5);
    let d = length(g + 0.12 * vec2<f32>(sin(time), cos(time)));
    return mix(p[1], p[0], smoothstep(0.0, 0.65, d));
}"#,
    },
    ShaderPreset {
        id: "ripple",
        gpu_id: 8,
        name: "Ripple",
        category: "Procedural",
        description: "Concentric acoustic interference rings radiating from an adjustable focus.",
        animated: true,
        preview_colors: [
            [0.07, 0.14, 0.28, 1.0],
            [0.16, 0.48, 0.64, 1.0],
            [0.28, 0.82, 0.96, 1.0],
        ],
        params: ripple_params,
        starter_wgsl: r#"// @param color1 color #122447 Trough
// @param color2 color #47d1f5 Crest
// @param center vec2 0.5,0.5 0.0 1.0 Center
// @param freq float 28.0 4.0 80.0 Frequency
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let d = length(uv - p[2].xy);
    let w = 0.5 + 0.5 * sin(d * p[3].x - time * 3.0) * exp(-d * 1.8);
    return mix(p[0], p[1], w);
}"#,
    },
    ShaderPreset {
        id: "noise_field",
        gpu_id: 9,
        name: "Noise Field",
        category: "Procedural",
        description: "Domain-warped multi-octave fractional noise with topographic contour lines.",
        animated: true,
        preview_colors: [
            [0.09, 0.11, 0.16, 1.0],
            [0.48, 0.34, 0.22, 1.0],
            [0.92, 0.56, 0.24, 1.0],
        ],
        params: noise_field_params,
        starter_wgsl: r#"// @param color1 color #171c29 Low
// @param color2 color #eb8f3d High
// @param scale float 3.5 0.5 16.0 Scale
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let q = uv * p[2].x;
    let w = 0.5 + 0.5 * sin(q.x + sin(q.y + time));
    return mix(p[0], p[1], w);
}"#,
    },
    ShaderPreset {
        id: "god_rays",
        gpu_id: 10,
        name: "God Rays",
        category: "Atmospheric",
        description: "Volumetric crepuscular light shafts fanning through atmospheric haze.",
        animated: true,
        preview_colors: [
            [0.06, 0.07, 0.13, 1.0],
            [0.54, 0.45, 0.33, 1.0],
            [1.00, 0.86, 0.56, 1.0],
        ],
        params: god_rays_params,
        starter_wgsl: r#"// @param bg color #0f1221 Backdrop
// @param ray_color color #ffdb8f Ray Color
// @param density float 10.0 2.0 32.0 Density
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let delta = uv - vec2<f32>(0.5, -0.2);
    let ang = atan2(delta.y, delta.x);
    let beam = (0.5 + 0.5 * sin(ang * p[2].x + time)) * exp(-length(delta) * 1.4);
    return vec4<f32>(clamp(p[0].rgb + p[1].rgb * beam, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}"#,
    },
    ShaderPreset {
        id: "chromatic_glass",
        gpu_id: 11,
        name: "Chromatic Glass",
        category: "Materials",
        description: "Architectural fluted glass refracting light into prismatic RGB dispersion bands.",
        animated: true,
        preview_colors: [
            [0.16, 0.36, 0.94, 1.0],
            [0.58, 0.34, 0.82, 1.0],
            [0.96, 0.32, 0.68, 1.0],
        ],
        params: chromatic_glass_params,
        starter_wgsl: r#"// @param color1 color #295cf0 Tint A
// @param color2 color #f552ad Tint B
// @param flutes float 14.0 2.0 48.0 Flutes
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let rib = fract(uv.x * p[2].x) - 0.5;
    let refr = uv.y + sin(rib * 6.28318 + time) * 0.08;
    return mix(p[0], p[1], clamp(refr, 0.0, 1.0));
}"#,
    },
    ShaderPreset {
        id: "warp_stripes",
        gpu_id: 12,
        name: "Warp Stripes",
        category: "Patterns",
        description: "Op-art tricolor ribbons bent by flowing sinusoidal phase waves.",
        animated: true,
        preview_colors: [
            [0.08, 0.09, 0.14, 1.0],
            [0.96, 0.95, 0.91, 1.0],
            [0.95, 0.36, 0.22, 1.0],
        ],
        params: warp_stripes_params,
        starter_wgsl: r#"// @param color1 color #141724 Stripe 1
// @param color2 color #f5f2e8 Stripe 2
// @param count float 9.0 2.0 32.0 Count
fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    let phase = uv.x * p[2].x + sin(uv.y * 5.0 + time) * 0.75;
    let band = smoothstep(0.42, 0.58, fract(phase));
    return mix(p[0], p[1], band);
}"#,
    },
];
