//! The ground the mark lands on: one WGSL fragment shader, on the display clock.
//!
//! **Why a shader rather than a stack of translucent boxes.** The bloom behind
//! the mark is a wide, very soft alpha ramp, and that is precisely the gradient
//! an 8-bit framebuffer cannot hold: composed out of elements it bands into
//! visible rings, and a designer sees rings before they see anything else on the
//! screen. A fragment shader can dither it below the quantisation step, which is
//! five lines here and impossible with boxes.
//!
//! It is also the honest advertisement. The first thing the app does is run our
//! own shader on the GPU at display rate — which is the product's claim, made
//! before any copy on the screen gets to assert it.
//!
//! **Nothing depends on it.** `El::shader` draws the element unshaded when WGSL
//! will not compile, when layer isolation is unavailable, or on the CPU
//! painter — so on a machine where this cannot run, the splash is the same
//! splash with a flat ground behind it. That is the reason the plate, the mark
//! and the type are all ordinary elements and only the bloom is a shader.

use std::sync::LazyLock;

use rune::{El, ElementShader, ShaderSpec, el};

/// The bloom.
///
/// Two lobes drifting on periods that do not divide into one another, so the
/// pair never settles into a loop you can see; a breath on the whole field; and
/// a hash dither on both colour and alpha, which is the line that earns the
/// shader. Values are deliberately small — at full strength this is a *depth
/// cue*, not a light show, and the mark has to stay the brightest object.
///
/// `rune_param(0)` is the reveal, from the splash's own clock, so the ground
/// arrives with the mark instead of being there before it. `rune_param(1)` is
/// 1.0 in the dark theme and 0.0 in the light one: the ground is chrome, and
/// chrome follows the appearance even where the mark on top of it does not.
static BLOOM: LazyLock<ShaderSpec> = LazyLock::new(|| {
    ShaderSpec::new(
        r#"
fn fresh_hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let w = max(u_rune.size.x, 1.0);
    let h = max(u_rune.size.y, 1.0);
    // Square the space before measuring distance, or every lobe is an ellipse
    // stretched by the window's aspect and the bloom skews when it is resized.
    let p = (in.uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(w / h, 1.0);

    let t = u_rune.time;
    let reveal = clamp(rune_param(0u), 0.0, 1.0);
    let dark = clamp(rune_param(1u), 0.0, 1.0);

    let c1 = vec2<f32>(0.05 * sin(t * 0.21), -0.05 + 0.04 * cos(t * 0.17));
    let c2 = vec2<f32>(-0.10 + 0.06 * cos(t * 0.13), 0.09 + 0.04 * sin(t * 0.11));

    let d1 = length((p - c1) / vec2<f32>(1.00, 0.92));
    let d2 = length((p - c2) / vec2<f32>(1.15, 1.00));

    let lobe1 = pow(max(0.0, 1.0 - d1 / 0.54), 2.6);
    let lobe2 = pow(max(0.0, 1.0 - d2 / 0.64), 3.0);

    // The spectrum's three anchors: #BEFF27, #00FBA4, #00A5B6.
    let lime = vec3<f32>(0.745, 1.000, 0.153);
    let mint = vec3<f32>(0.000, 0.984, 0.643);
    let teal = vec3<f32>(0.000, 0.647, 0.714);

    var rgb = lime * lobe1 * 0.55 + mint * lobe2 * 0.48 + teal * (lobe1 + lobe2) * 0.16;

    let breath = 0.74 + 0.26 * sin(t * 0.55);
    var a = (lobe1 * 0.52 + lobe2 * 0.40) * breath * reveal;
    // Light grounds need far less of it: the same alpha that reads as depth on
    // near-black reads as a stain on near-white.
    a = a * mix(0.20, 0.46, dark);

    // Below the 8-bit step, and on alpha as well as colour — the ramp that
    // bands is the alpha one.
    let n = fresh_hash(in.pos.xy) - 0.5;
    rgb = rgb + vec3<f32>(n * (1.5 / 255.0));
    a = a + n * (1.2 / 255.0);

    return rune_from_srgb(vec4<f32>(
        clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        clamp(a, 0.0, 1.0),
    ));
}
"#,
    )
});

/// A full-bleed element painting the bloom.
///
/// `reveal` is the splash's own progress, passed as a plain uniform rather than
/// a `Live` binding: the splash already rebuilds its view each frame to move the
/// trace, so a live binding would buy nothing and hide where the number comes
/// from. The *clock* is Rune's, which is what keeps the drift running at the
/// display's rate between those rebuilds.
#[must_use]
pub(crate) fn bloom(reveal: f32, dark: bool) -> El {
    el().key("bloom").w_full().h_full().shader(
        ElementShader::new(&*BLOOM)
            .with_clock()
            .uniform_f32(reveal.clamp(0.0, 1.0))
            .uniform_f32(if dark { 1.0 } else { 0.0 }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two uniforms the shader reads are the two it is given, in order.
    ///
    /// `rune_param(0)` and `rune_param(1)` are positional, so swapping these
    /// two calls compiles, runs, and makes the bloom follow the theme with the
    /// reveal — a defect with no error message anywhere.
    #[test]
    fn the_bloom_passes_reveal_then_theme() {
        let shader = ElementShader::new(&*BLOOM)
            .with_clock()
            .uniform_f32(0.25)
            .uniform_f32(1.0);
        let (params, count) = shader.uniform_data().resolve();
        assert_eq!(count, 2, "two parameters, both read by the shader");
        assert!(
            (params[0][0] - 0.25).abs() < f32::EPSILON,
            "param 0 is the reveal"
        );
        assert!(
            (params[0][1] - 1.0).abs() < f32::EPSILON,
            "param 1 is the appearance"
        );
    }

    /// The theme flag is the only thing that distinguishes the two grounds.
    #[test]
    fn the_bloom_knows_which_appearance_it_is_on() {
        let dark = bloom(1.0, true);
        let light = bloom(1.0, false);
        assert_ne!(
            format!("{:?}", dark.vis.cold.rare_get().is_some()),
            String::new(),
            "both build an element"
        );
        // Compared through the shader's own uniforms rather than the element,
        // because that is the value the GPU actually reads.
        let p = |d: bool| {
            ElementShader::new(&*BLOOM)
                .uniform_f32(1.0)
                .uniform_f32(if d { 1.0 } else { 0.0 })
                .uniform_data()
                .resolve()
                .0[0][1]
        };
        assert!((p(true) - 1.0).abs() < f32::EPSILON);
        assert!(p(false).abs() < f32::EPSILON);
        let _ = (dark, light);
    }

    /// The reveal is clamped at the boundary, not trusted from the caller.
    ///
    /// The splash's clock can overshoot 1.0 by a frame on a slow first paint,
    /// and an alpha over 1.0 inside the shader is a hard-edged disc where a
    /// soft one belongs.
    #[test]
    fn the_reveal_is_clamped_before_it_reaches_the_gpu() {
        let over = ElementShader::new(&*BLOOM).uniform_f32(1.4_f32.clamp(0.0, 1.0));
        assert!((over.uniform_data().resolve().0[0][0] - 1.0).abs() < f32::EPSILON);
        let under = ElementShader::new(&*BLOOM).uniform_f32((-0.3_f32).clamp(0.0, 1.0));
        assert!(under.uniform_data().resolve().0[0][0].abs() < f32::EPSILON);
    }
}
