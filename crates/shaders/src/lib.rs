//! Portable live GPU shader presets, 256-byte uniform packing, custom WGSL
//! parameter parsing, CPU reference rendering, and `data-shader` serialization.

pub mod cpu;
pub mod params;
pub mod presets;
pub mod wgsl;

pub use cpu::{eval_pixel_cpu, render_preview_rgba};
pub use params::{
    ATTR_NAME, MAX_PARAMS, PACKED_BYTES, PROP_KEY, ParamKind, ShaderError, ShaderParam, ShaderSpec,
};
pub use presets::{ShaderPreset, all_presets, find_preset, find_preset_by_gpu_id};
pub use wgsl::{ParsedCustomShader, parse_custom_wgsl, presets_wgsl};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::mem::size_of;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn packed_uniform_size_is_256_bytes() {
        assert_eq!(size_of::<[[f32; 4]; MAX_PARAMS]>(), PACKED_BYTES);
        assert_eq!(MAX_PARAMS, 16);
        assert_eq!(PACKED_BYTES, 256);
        assert_eq!(PROP_KEY, "prop:shader");
        assert_eq!(ATTR_NAME, "data-shader");
    }

    #[test]
    fn all_twelve_presets_have_unique_ids_and_valid_metadata() {
        let presets = all_presets();
        assert_eq!(presets.len(), 12);

        let mut ids = HashSet::new();
        let mut gpu_ids = HashSet::new();
        for (idx, preset) in presets.iter().enumerate() {
            assert!(ids.insert(preset.id), "duplicate preset id: {}", preset.id);
            assert_eq!(preset.gpu_id, (idx + 1) as u32);
            assert!(gpu_ids.insert(preset.gpu_id));
            assert!(!preset.name.is_empty());
            assert!(!preset.category.is_empty());
            assert!(!preset.description.is_empty());

            let spec = ShaderSpec::from_preset(preset.id).expect("preset must instantiate");
            assert_eq!(spec.preset_gpu_id(), preset.gpu_id);
            assert!(spec.params.len() <= MAX_PARAMS);
            assert!(!spec.params.is_empty());

            let packed = spec.pack_uniforms();
            assert_eq!(packed.len(), MAX_PARAMS);
            for slot in &packed[spec.params.len()..] {
                assert_eq!(*slot, [0.0; 4]);
            }

            let parsed_starter =
                parse_custom_wgsl(preset.starter_wgsl).expect("starter WGSL must parse cleanly");
            assert!(!parsed_starter.params.is_empty());
            assert_eq!(parsed_starter.entry_point, "shade");
        }

        assert!(find_preset("does_not_exist").is_none());
        assert_eq!(
            find_preset_by_gpu_id(1).map(|p| p.id),
            Some("mesh_gradient")
        );
        assert_eq!(
            find_preset_by_gpu_id(12).map(|p| p.id),
            Some("warp_stripes")
        );
        assert!(find_preset_by_gpu_id(0).is_none());
        assert!(find_preset_by_gpu_id(13).is_none());
    }

    #[test]
    fn all_presets_round_trip_encode_decode_and_stay_compact() {
        for preset in all_presets() {
            let spec = ShaderSpec::from_preset(preset.id).unwrap();
            let encoded = spec.encode();
            assert_eq!(encoded, format!(r#"{{"p":"{}"}}"#, preset.id));
            let decoded = ShaderSpec::decode(&encoded).expect("compact decode must succeed");
            assert_eq!(decoded, spec);

            let mut modified = spec.clone();
            let first_name = modified.params[0].name.clone();
            assert!(modified.set_param(&first_name, [0.25, 0.5, 0.75, 1.0]));
            modified.speed = 1.75;
            let enc2 = modified.encode();
            let dec2 = ShaderSpec::decode(&enc2).expect("modified decode must succeed");
            assert_eq!(dec2, modified);
        }
    }

    #[test]
    fn pack_uniforms_respects_every_param_kind() {
        let spec = ShaderSpec {
            preset: "custom".to_owned(),
            animated: true,
            speed: 1.0,
            params: vec![
                ShaderParam::color("c", "Color", [0.1, 0.2, 0.3, 0.4]),
                ShaderParam::float("f", "Float", 2.5, 0.0, 5.0, 0.1),
                ShaderParam::vec2("v", "Vec2", [0.25, 0.75], 0.0, 1.0, 0.01),
                ShaderParam::bool_param("b_on", "Bool On", true),
                ShaderParam::bool_param("b_off", "Bool Off", false),
                ShaderParam::enum_param("e", "Enum", 2, &["Low", "Med", "High"]),
            ],
            custom_wgsl: None,
        };
        assert_eq!(spec.preset_gpu_id(), 0);
        let packed = spec.pack_uniforms();
        assert_eq!(packed[0], [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(packed[1], [2.5, 0.0, 0.0, 0.0]);
        assert_eq!(packed[2], [0.25, 0.75, 0.0, 0.0]);
        assert_eq!(packed[3], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(packed[4], [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(packed[5], [2.0, 0.0, 0.0, 0.0]);
        for slot in &packed[6..] {
            assert_eq!(*slot, [0.0; 4]);
        }
    }

    #[test]
    fn set_param_clamps_ranges_and_handles_missing_names() {
        let mut spec = ShaderSpec::from_preset("ripple").unwrap();
        assert!(spec.set_param("freq", [999.0, 1.0, 2.0, 3.0]));
        assert_eq!(spec.get_param("freq").unwrap().value, [80.0, 0.0, 0.0, 0.0]);

        assert!(spec.set_param("freq", [-10.0, 0.0, 0.0, 0.0]));
        assert_eq!(spec.get_param("freq").unwrap().value, [4.0, 0.0, 0.0, 0.0]);

        assert!(spec.set_param("center", [-0.5, 2.5, 9.0, 9.0]));
        assert_eq!(
            spec.get_param("center").unwrap().value,
            [0.0, 1.0, 0.0, 0.0]
        );

        assert!(spec.set_param("color1", [-1.0, 0.5, 3.0, 1.5]));
        assert_eq!(
            spec.get_param("color1").unwrap().value,
            [0.0, 0.5, 1.0, 1.0]
        );

        assert!(!spec.set_param("nonexistent", [1.0, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn all_presets_render_distinct_non_constant_pixels_and_animate() {
        let mut signatures = Vec::new();
        for preset in all_presets() {
            let mut spec = ShaderSpec::from_preset(preset.id).unwrap();
            let img0 = render_preview_rgba(&spec, 16, 16, 0.0);
            assert_eq!(img0.len(), 16 * 16 * 4);

            // Must produce spatial variation (not a flat solid color).
            let (pixels, _) = img0.as_chunks::<4>();
            let first_px = pixels[0];
            let has_variation = pixels.iter().any(|px| *px != first_px);
            assert!(
                has_variation,
                "preset '{}' rendered a flat image",
                preset.id
            );

            // If animated by default, advancing time must change the rendered frame.
            if preset.animated {
                let img1 = render_preview_rgba(&spec, 16, 16, 2.5);
                assert_ne!(
                    img0, img1,
                    "animated preset '{}' did not change over time",
                    preset.id
                );
            } else {
                let img_static = render_preview_rgba(&spec, 16, 16, 2.5);
                assert_eq!(
                    img0, img_static,
                    "paused preset '{}' changed while static",
                    preset.id
                );
                spec.animated = true;
                let img_anim = render_preview_rgba(&spec, 16, 16, 2.5);
                assert_ne!(
                    img0, img_anim,
                    "preset '{}' did not animate when enabled",
                    preset.id
                );
            }

            signatures.push((preset.id, img0));
        }

        // Every pair of presets must produce visually distinct previews.
        for i in 0..signatures.len() {
            for j in (i + 1)..signatures.len() {
                assert_ne!(
                    signatures[i].1, signatures[j].1,
                    "presets '{}' and '{}' produced identical previews",
                    signatures[i].0, signatures[j].0
                );
            }
        }
    }

    #[test]
    fn presets_wgsl_contains_all_twelve_cases_and_valid_syntax() {
        let src = presets_wgsl();
        assert!(src.contains("fn eval_builtin_shader("));
        assert!(src.contains("fn sh_hash2("));
        assert!(src.contains("fn sh_noise("));
        assert!(src.contains("fn sh_fbm("));
        assert!(src.contains("fn sh_voronoi("));
        assert!(src.contains("fn sh_rot("));
        assert!(!src.contains(" mod("), "WGSL must not use GLSL mod()");

        for id in 1..=12_u32 {
            let needle = format!("case {id}u:");
            assert!(src.contains(&needle), "presets_wgsl missing '{needle}'");
        }

        // Verify balanced braces/parens across the entire built-in WGSL library.
        let mut braces = 0_i32;
        let mut parens = 0_i32;
        for ch in src.chars() {
            match ch {
                '{' => braces += 1,
                '}' => braces -= 1,
                '(' => parens += 1,
                ')' => parens -= 1,
                _ => {}
            }
            assert!(braces >= 0, "negative brace balance in presets_wgsl");
            assert!(parens >= 0, "negative paren balance in presets_wgsl");
        }
        assert_eq!(braces, 0, "unclosed brace in presets_wgsl");
        assert_eq!(parens, 0, "unclosed paren in presets_wgsl");
    }

    #[test]
    fn parse_custom_wgsl_extracts_all_param_kinds() {
        let src = r#"
// @param tint color #ff3366 Primary Tint
// @param glow color 0.1,0.2,0.3,0.8 Glow Color
// @param speed float 1.25 0.0 5.0 Flow Speed
// @param center vec2 0.25,0.75 0.0 1.0 Focal Point
// @param invert bool true Invert Output
@fragment
fn custom_frag(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {
    return mix(p[0], p[1], uv.x);
}
"#;
        let parsed = parse_custom_wgsl(src).expect("valid custom WGSL should parse");
        assert_eq!(parsed.entry_point, "custom_frag");
        assert_eq!(parsed.params.len(), 5);
        assert_eq!(parsed.params[0].kind, ParamKind::Color);
        assert_eq!(parsed.params[0].label, "Primary Tint");
        assert!((parsed.params[0].value[0] - 1.0).abs() < 1e-4);
        assert_eq!(parsed.params[1].kind, ParamKind::Color);
        assert!((parsed.params[1].value[3] - 0.8).abs() < 1e-4);
        assert_eq!(parsed.params[2].kind, ParamKind::Float);
        assert_eq!(parsed.params[2].value[0], 1.25);
        assert_eq!(parsed.params[2].min, 0.0);
        assert_eq!(parsed.params[2].max, 5.0);
        assert_eq!(parsed.params[3].kind, ParamKind::Vec2);
        assert_eq!(parsed.params[3].value, [0.25, 0.75, 0.0, 0.0]);
        assert_eq!(parsed.params[4].kind, ParamKind::Bool);
        assert_eq!(parsed.params[4].value[0], 1.0);

        let spec = ShaderSpec::from_custom_wgsl(src).unwrap();
        let encoded = spec.encode();
        let decoded = ShaderSpec::decode(&encoded).unwrap();
        assert_eq!(decoded, spec);
    }

    #[test]
    fn parse_custom_wgsl_rejects_malformed_inputs_with_line_numbers() {
        assert!(matches!(
            parse_custom_wgsl("   \n  "),
            Err(ShaderError::WgslSyntax { line: 1, .. })
        ));

        let unbalanced = "fn shade(uv: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(1.0);\n";
        assert!(matches!(
            parse_custom_wgsl(unbalanced),
            Err(ShaderError::WgslSyntax { line: 1, .. })
        ));

        let forbidden_loop = "fn shade(uv: vec2<f32>) -> vec4<f32> {\n    loop { break; }\n    return vec4<f32>(1.0);\n}";
        assert!(matches!(
            parse_custom_wgsl(forbidden_loop),
            Err(ShaderError::WgslSyntax { line: 2, .. })
        ));

        let forbidden_while = "fn shade(uv: vec2<f32>) -> vec4<f32> {\n    while (true) {}\n    return vec4<f32>(1.0);\n}";
        assert!(matches!(
            parse_custom_wgsl(forbidden_while),
            Err(ShaderError::WgslSyntax { line: 2, .. })
        ));

        let missing_entry = "fn helper(x: f32) -> f32 { return x; }";
        assert!(matches!(
            parse_custom_wgsl(missing_entry),
            Err(ShaderError::WgslSyntax { line: 1, .. })
        ));

        let bad_param = "// @param 123bad float 1.0\nfn shade(uv: vec2<f32>) -> vec4<f32> { return vec4<f32>(1.0); }";
        assert!(matches!(
            parse_custom_wgsl(bad_param),
            Err(ShaderError::InvalidParam { line: 1, .. })
        ));

        let mut too_many = String::new();
        for i in 0..17 {
            too_many.push_str(&format!("// @param p{i} float 0.5 0.0 1.0\n"));
        }
        too_many.push_str("fn shade(uv: vec2<f32>) -> vec4<f32> { return vec4<f32>(1.0); }");
        assert!(matches!(
            parse_custom_wgsl(&too_many),
            Err(ShaderError::TooManyParams { count: 17, max: 16 })
        ));
    }

    #[test]
    fn decode_rejects_malformed_payloads() {
        assert!(ShaderSpec::decode("").is_err());
        assert!(ShaderSpec::decode("not json").is_err());
        assert!(ShaderSpec::decode("{}").is_err());
        assert!(matches!(
            ShaderSpec::decode(r#"{"p":"nope"}"#),
            Err(ShaderError::UnknownPreset(_))
        ));
        assert!(ShaderSpec::decode(r#"{"p":"mesh_gradient","v":{"bogus":[1,0,0,0]}}"#).is_err());
    }

    fn finite_f32() -> impl Strategy<Value = f32> {
        (-1000_i32..=1000_i32).prop_map(|n| n as f32 * 0.25)
    }

    fn arb_param_kind() -> impl Strategy<Value = ParamKind> {
        prop_oneof![
            Just(ParamKind::Color),
            Just(ParamKind::Float),
            Just(ParamKind::Vec2),
            Just(ParamKind::Bool),
            Just(ParamKind::Enum),
        ]
    }

    fn arb_param() -> impl Strategy<Value = ShaderParam> {
        (
            "[a-z][a-z0-9_]{0,10}",
            "[A-Za-z0-9 ]{1,12}",
            arb_param_kind(),
            [finite_f32(), finite_f32(), finite_f32(), finite_f32()],
            finite_f32(),
            finite_f32(),
            finite_f32(),
        )
            .prop_map(|(name, label, kind, value, a, b, step)| {
                let (min, max) = if a <= b { (a, b) } else { (b, a) };
                let choices = if kind == ParamKind::Enum {
                    vec!["A".to_owned(), "B".to_owned()]
                } else {
                    Vec::new()
                };
                ShaderParam {
                    name,
                    label,
                    kind,
                    value,
                    min,
                    max,
                    step: step.abs().max(0.01),
                    choices,
                }
            })
    }

    proptest! {
        #[test]
        fn prop_builtin_spec_round_trips(
            preset_idx in 0usize..12usize,
            animated in any::<bool>(),
            speed in 0.0_f32..5.0_f32,
            v0 in 0.0_f32..1.0_f32,
            v1 in 0.0_f32..1.0_f32,
            v2 in 0.0_f32..1.0_f32,
        ) {
            let preset = &all_presets()[preset_idx];
            let mut spec = ShaderSpec::from_preset(preset.id).unwrap();
            spec.animated = animated;
            spec.speed = (speed * 100.0).round() / 100.0;
            let first = spec.params[0].name.clone();
            spec.set_param(&first, [v0, v1, v2, 1.0]);

            let encoded = spec.encode();
            let decoded = ShaderSpec::decode(&encoded).expect("encoded built-in must decode");
            prop_assert_eq!(decoded, spec);
        }

        #[test]
        fn prop_arbitrary_custom_spec_round_trips(
            animated in any::<bool>(),
            speed in finite_f32(),
            params in prop::collection::vec(arb_param(), 0..=MAX_PARAMS),
            custom_wgsl in prop::option::of("[a-zA-Z0-9_ (){};:/\n]{0,60}"),
        ) {
            let spec = ShaderSpec {
                preset: "custom".to_owned(),
                animated,
                speed,
                params,
                custom_wgsl,
            };
            let encoded = spec.encode();
            let decoded = ShaderSpec::decode(&encoded).expect("encoded custom spec must decode");
            prop_assert_eq!(decoded, spec);
        }

        #[test]
        fn prop_parse_custom_wgsl_never_panics(raw in ".*") {
            let _ = parse_custom_wgsl(&raw);
        }

        #[test]
        fn prop_decode_never_panics(raw in ".*") {
            let _ = ShaderSpec::decode(&raw);
        }

        #[test]
        fn prop_cpu_eval_always_finite_and_clamped(
            preset_idx in 0usize..12usize,
            u in -0.5_f32..1.5_f32,
            v in -0.5_f32..1.5_f32,
            time in 0.0_f32..100.0_f32,
        ) {
            let preset = &all_presets()[preset_idx];
            let spec = ShaderSpec::from_preset(preset.id).unwrap();
            let rgba = eval_pixel_cpu(&spec, u, v, time);
            for ch in rgba {
                prop_assert!(ch.is_finite());
                prop_assert!((0.0..=1.0).contains(&ch));
            }
        }
    }
}
