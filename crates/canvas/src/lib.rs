//! The GPU renderer for canvas content: node store, culling, instance buffer.
//!
//! # The one rule
//!
//! This crate must not depend on `rune` (D-006) — only Rune-independent crates.
//! Here that is `rune-gpu` for the device and `rune-paint` for the instance ABI,
//! both verified `rune`-free at the pinned rev, and `cargo xtask check` enforces
//! it on every run.
//!
//! The consequence worth stating: the `Compositor` trait and the `El::effect`
//! element are `rune` types, so **the adapter lives in `apps/desktop`** and this
//! crate is handed a live `rune_gpu::RenderPass` to draw into. Canvas content is
//! not Rune elements (D-005); the canvas is one Rune element owning this draw.
//!
//! # The pipeline stage this implements
//!
//! `0005-canvas-renderer.md` has five stages and the performance story is which
//! ones an interaction touches. This crate owns the last two:
//!
//! - [`Scene`] holds nodes and emits [`rune_paint::Instance`] — the edit path.
//! - [`View`] is pan and zoom, and resolves to one uniform — the frame path.
//!
//! **A pan writes the uniform and nothing else.** [`render::Stats`] counts both
//! so that claim is measured rather than asserted.

#![forbid(unsafe_code)]

extern crate alloc;

/// Measuring what an interaction costs us, against the budgets in
/// `0005-canvas-renderer.md`.
pub mod bench;
pub mod blur;
mod blur_pass;
pub mod dash;
mod extras;
pub mod file;
pub mod gradient;
pub mod image;
pub mod images;
pub mod offscreen;
/// The presentation half: input to the drawable actually reaching the screen.
pub mod photon;
mod render;
pub mod scene;
pub mod shadow;
mod vector_mesh;
pub mod view;

pub use blur::BlurJob;
pub use dash::StrokeStyle;
pub use gradient::{Gradient, Kind as GradientKind, LayerBlend};
pub use images::{Fit, ImageFill, ImageKey, ImageUpload};
pub use photo;
pub use photon::{Frame as TraceFrame, Missing, Report as PhotonReport};
pub use render::{Renderer, Stats};
pub use scene::{
    Blend, DrawList, ExtraRec, KIND_SHADER, MeshDraw, MeshVertex, Node, Run, Scene, ShaderFill,
};
pub use shaders;
pub use shadow::{InnerShadow, Shadow};
pub use vector;
pub use view::{Placement, View, ViewUniform};
