//! Acquiring a device for the offscreen renderer.
//!
//! The renderer itself is `canvas::offscreen` — the same one the export path
//! uses — and this file keeps the half that needs `rune`:
//! `register_wgsl_compiler` and `block_on` (D-006).

use rune_gpu as gpu;

pub use canvas::offscreen::{Gpu, render, render_full, render_with};

/// Acquire a device, or say why not.
///
/// **Required before any pipeline**: `register_wgsl_compiler` is a `rune`
/// function and `crates/canvas` cannot call it (D-006). `App::compositor()`
/// calls it in the windowed path, which is why the app renders and a headless
/// test built straight on `Renderer` would not.
///
/// # Errors
/// When there is no adapter, or no device on it.
pub fn gpu() -> Result<Gpu, String> {
    rune::gpu::register_wgsl_compiler();

    let instance = gpu::Instance::new(gpu::InstanceDescriptor::new_without_display_handle());
    let adapter = rune::task::block_on(instance.request_adapter(&gpu::RequestAdapterOptions {
        power_preference: gpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .map_err(|e| format!("no GPU adapter — these tests need a real one: {e:?}"))?;

    let (device, queue) = rune::task::block_on(adapter.request_device(&gpu::DeviceDescriptor {
        label: Some("goldens"),
        ..Default::default()
    }))
    .map_err(|e| format!("no GPU device: {e}"))?;

    let info = gpu::describe_gpu(&device);
    Ok(Gpu {
        device,
        queue,
        info,
    })
}
