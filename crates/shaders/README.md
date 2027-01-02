# `crates/shaders`

Portable live GPU shader presets, 256-byte (`[[f32; 4]; 16]`) uniform packing,
custom WGSL `@param` parser/validator, deterministic CPU preview evaluator, and
`data-shader` serialization for Fresh's Shaders mode.

## Portability contract

Compiles cleanly on native macOS/Linux/Windows, browser `wasm32`, and Workers
`wasm32`: zero `rune`, `tokio`, `wgpu`, or host I/O dependencies.

## Modules

- `params.rs`: `ShaderParam`, `ParamKind`, `ShaderSpec`, `ShaderError`, 256-byte
  uniform packer, and compact lossless `data-shader` JSON codec.
- `presets.rs`: all 12 built-in animated presets (`gpu_id` 1..=12) with curated
  palettes, parameter schemas, and starter WGSL snippets.
- `wgsl.rs`: self-contained `presets_wgsl()` library (`eval_builtin_shader`)
  and `parse_custom_wgsl()` pragma/syntax validator.
- `cpu.rs`: deterministic CPU reference evaluator (`eval_pixel_cpu` and
  `render_preview_rgba`) mirroring all 12 built-in presets.
