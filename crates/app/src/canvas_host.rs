//! The adapter between Rune and our renderer.
//!
//! This file exists because of D-006. `crates/canvas` may not name a `rune` type,
//! and both `Compositor` and `El::effect` are `rune` types — so the translation
//! has to live somewhere, and "somewhere" is an app, which is meant to be a thin
//! shell. Everything here is forwarding; no drawing decisions are made.
//!
//! The seam itself is `rune::effect(SLOT)` in the view plus a `Compositor` that
//! paints at that slot inside Rune's own pass (`Renderer::draw_with`). Verified
//! working at the pinned rev by `examples/gpu-compute`, which this mirrors.

use canvas::{Node, Placement, Renderer, Scene, View};
use rune::compose::{Compositor, DeviceKey, Frame};

/// The effect slot's mark. One canvas, so one slot.
pub(crate) const SLOT: u32 = 1;
/// The key the slot is laid out under, which is how we find its rect.
pub(crate) const KEY: &str = "canvas";
/// The canvas screen's root, which fills the window. Its presented rect is in
/// points, so against `Frame::size` in device pixels it yields the scale.
pub(crate) const ROOT_KEY: &str = "canvas-screen";
/// The live editor's root. Same job as [`ROOT_KEY`] for the other screen that
/// owns a canvas; two keys rather than one shared one because they are two
/// different screens and a shared key would make their layout identities
/// collide.
pub(crate) const LIVE_ROOT_KEY: &str = "live-screen";

/// A scene big enough to be a real test of the seam rather than a clear colour.
///
/// `0005-canvas-gpu-seam` asks for "a few thousand instances", and the sizing
/// here is chosen so three things happen at once on the first frame rather than
/// one of them being hypothetical:
///
/// - **19,200 nodes** in the scene, so culling has real work to do;
/// - **~4,200 visible** at the default view, which is the "few thousand" drawn;
/// - and that visible count **crosses the renderer's initial 4,096 capacity**, so
///   the buffer-growth path runs here instead of waiting for a real file.
const COLUMNS: usize = 160;
const ROWS: usize = 120;
const CELL: f32 = 14.0;

#[must_use]
pub(crate) fn demo_scene() -> Scene {
    let mut scene = Scene::new();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            // A hue ramp across the grid, so a wrong instance index is visible
            // as a break in the gradient rather than as nothing at all.
            let u = column as f32 / COLUMNS as f32;
            let v = row as f32 / ROWS as f32;
            scene.push(Node {
                rect: [
                    column as f32 * CELL + 1.5,
                    row as f32 * CELL + 1.5,
                    CELL - 3.0,
                    CELL - 3.0,
                ],
                radii: [3.0; 4],
                angle: 0.0,
                fill: [0.12 + 0.5 * u, 0.22 + 0.4 * v, 0.85 - 0.4 * u, 1.0],
                gradient: None,
                border_widths: [1.0; 4],
                border: [1.0, 1.0, 1.0, 0.25],
                clip: None,
                glyph: None,
                blend: canvas::Blend::Normal,
                shadow: canvas::Shadow::None,
                ..Node::default()
            });
        }
    }
    scene
}

/// Holds the renderer across frames, rebuilding it when Rune hands us a new
/// device.
pub(crate) struct CanvasCompositor {
    scene: Scene,
    /// The view the last frame drew, so an actual change can be told from a
    /// repeat. The *authoritative* view lives in app state — see `State::view`
    /// in `main.rs` for why it cannot live here.
    last_view: Option<View>,
    /// Last shader animation clock forwarded to the renderer.
    last_time: Option<f32>,
    /// `None` until the first frame, and again after a device change. Rune can
    /// swap the device between frames, and comparing devices by identity is
    /// explicitly wrong — `f.device_key()` is the supported way.
    renderer: Option<(DeviceKey, Renderer)>,
    uploaded: bool,
    /// The generation `scene` was built at. `None` until the first frame.
    generation: Option<u64>,
    /// The [`HasView::image_revision`] the atlas was last fed at. `None`
    /// until the first frame, and again after a device change, because a new
    /// device means a new renderer whose atlas starts empty.
    image_revision: Option<u64>,
}

impl CanvasCompositor {
    /// No scene argument: the scene comes from app state, rebuilt whenever
    /// [`HasView::scene_generation`] moves — including on the first frame,
    /// because `generation` starts as `None`. A constructor that took one
    /// would be handing over a value that is overwritten before it is drawn.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            scene: Scene::new(),
            last_view: None,
            last_time: None,
            renderer: None,
            uploaded: false,
            generation: None,
            image_revision: None,
        }
    }

    /// What the last frame touched.
    ///
    /// `canvas::Renderer::stats` is real, public telemetry that
    /// `0005-latency-benchmark` will read. **This accessor** is only reached by
    /// the tests below today, so it is `cfg(test)` rather than carrying a
    /// dead-code allow that would still be there after the benchmark lands.
    /// Un-gate it then. It reads existing state and changes no behaviour.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn stats(&self) -> Option<canvas::Stats> {
        self.renderer.as_ref().map(|(_, r)| r.stats())
    }
}

/// One decoded image asset, ready for the renderer's atlas.
///
/// The upload seam between the flatten and the asset pipeline: the flatten
/// puts only the asset's *name* on a node (hashed to a `canvas::ImageKey`),
/// and whoever holds the bytes hands them over here, decoded to straight
/// RGBA8. The two meet because `Renderer::upload_image` hashes the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageAsset {
    /// The file name under the document's `assets/` directory, exactly as
    /// `bg-[url(assets/<name>)]` spells it.
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8, row-major, `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

/// How the compositor reads the viewport out of whatever state the app keeps.
///
/// A trait rather than a concrete type because `crates/canvas` must not know
/// about `apps/desktop`'s `State`, and the `Compositor` impl is generic over it.
pub(crate) trait HasView {
    fn canvas_view(&self) -> View;

    /// Animation clock in seconds for live GPU shader fills.
    fn shader_time(&self) -> f32 {
        0.0
    }

    /// The decoded image assets the document references.
    ///
    /// **The asset pipeline's half of the image seam** (0045): it decodes
    /// what the cache or R2 delivers and returns it here; the compositor
    /// uploads each into the renderer's atlas and re-uploads the scene so
    /// the standing paint records resolve their keys. Until that slice
    /// lands, the default is none and every image fill draws its plain
    /// fill, which is the renderer's documented loading state.
    fn image_assets(&self) -> Vec<ImageAsset> {
        Vec::new()
    }

    /// A number that moves exactly when [`HasView::image_assets`] would
    /// return something new: the same revision-guard shape the glyph atlas
    /// rides, so an unchanged asset set costs a compare per frame, not a
    /// decode or an upload.
    fn image_revision(&self) -> u64 {
        0
    }

    /// A number that changes exactly when the drawn scene would.
    ///
    /// The compositor rebuilds only when this moves, which is what keeps
    /// `0005-canvas-renderer.md`'s *"a pan must reach stage five and nothing
    /// else"* true — a pan does not change it, so no instance is re-emitted.
    fn scene_generation(&self) -> u64;

    /// Build the scene for the current generation.
    ///
    /// Called only when [`HasView::scene_generation`] has moved, so it may be
    /// as expensive as laying the document out — which is exactly what it is.
    fn build_scene(&self, dark: bool) -> Scene;

    /// The glyph atlas the last [`HasView::build_scene`] filled.
    ///
    /// **Shared, not owned by the compositor.** The scene builder is what
    /// discovers which glyphs a document needs, and the compositor is what can
    /// reach a queue to upload them; the atlas is the one thing both touch, so
    /// it lives with the state and is lent to each.
    fn glyph_atlas(&self) -> core::cell::Ref<'_, typeset::atlas::Atlas>;
}

impl<S: HasView + 'static> Compositor<S> for CanvasCompositor {
    fn render(&mut self, f: &mut Frame<'_, S>) {
        let key = f.device_key();
        if self.renderer.as_ref().is_none_or(|(k, _)| *k != key) {
            // **Required before any WGSL reaches Rune's native Metal backend**, and
            // it is a `rune` function — so `crates/canvas` cannot do it for itself
            // without breaking D-006. `App::compositor()` calls this too, which is
            // why the windowed path worked before the test did: a compositor built
            // directly, as a headless test must, bypasses that call entirely.
            // Idempotent, so calling it per device change is safe.
            rune::gpu::register_wgsl_compiler();
            self.renderer = Some((key, Renderer::new(f.device)));
            // A new device means a new buffer, so the instances go again,
            // and a new image atlas, so the decoded assets go again too.
            self.uploaded = false;
            self.image_revision = None;
            self.last_time = None;
        }
        // The document changed, so the instances must be re-emitted. A pan
        // never reaches here, which is the whole point of the counter.
        let generation = f.rt.state.scene_generation();
        if self.generation != Some(generation) {
            // The palette is the editor's, so the compositor has to resolve
            // the appearance the same way the view does.
            self.scene = f.rt.state.build_scene(f.rt.env().system_dark);
            self.generation = Some(generation);
            self.uploaded = false;
        }

        let Some((_, renderer)) = self.renderer.as_mut() else {
            return f.draw_ui();
        };

        // The decoded image assets, into the renderer's atlas, guarded by
        // the revision the way the glyph atlas is by its own. A key that
        // actually landed invalidates the standing upload: its paint rows
        // were written before the key resolved, and only a re-upload makes
        // them point at the atlas.
        let image_revision = f.rt.state.image_revision();
        if self.image_revision != Some(image_revision) {
            for asset in f.rt.state.image_assets() {
                if renderer.upload_image(
                    f.device,
                    f.queue,
                    &asset.name,
                    asset.width,
                    asset.height,
                    &asset.pixels,
                ) {
                    self.uploaded = false;
                }
            }
            self.image_revision = Some(image_revision);
        }

        // Where Rune laid the slot out. Most scenes are gallery screens with no
        // canvas in them at all, so this is the common path, not the error path.
        //
        // **It must still draw the UI.** A compositor owns the whole frame: a
        // bare `return` here draws *nothing* — not our instances and not Rune's
        // chrome — and the window comes up magenta while `--snap` waits forever
        // for a frame that never arrives. Every exit from `render` draws
        // something.
        let Some(rect) = f.rt.presented(KEY).map(|p| p.0) else {
            return f.draw_ui();
        };

        // The view comes from app state, written by a handler that marked itself
        // `Tx::live_only()`. The compositor never owns it.
        let view = f.rt.state.canvas_view();

        // **Everything in `Placement` is device pixels.** A presented rect is in
        // points, and `Frame::size` is in pixels, so mixing them silently draws
        // the canvas into a fraction of its slot — which is exactly what
        // happened, and stayed invisible until `--snap` began working.
        let scale = [ROOT_KEY, LIVE_ROOT_KEY]
            .into_iter()
            .find_map(|key| f.rt.presented(key))
            .map(|p| p.0[2])
            .filter(|w| *w > 0.0)
            .map_or(1.0, |w| f.size.0 as f32 / w);

        let at = Placement {
            origin: [rect[0] * scale, rect[1] * scale],
            size: [rect[2] * scale, rect[3] * scale],
            viewport: [f.size.0 as f32, f.size.1 as f32],
            scale,
            // Whether the target encodes sRGB on write. Taken from the frame's
            // format because the uniform is written before the pass opens, and
            // the per-site flag only arrives once it is already too late to
            // write a buffer.
            srgb_blend: f.format.is_srgb(),
        };

        // Stages one to four, once. An edit re-runs this; a pan must not.
        if !self.uploaded {
            // The scene may have asked the atlas for glyphs it had never seen,
            // so the texture goes up before anything samples it. Guarded by
            // the atlas's own revision, so an unchanged one costs a compare.
            renderer.upload_glyphs(f.queue, &f.rt.state.glyph_atlas());
            // Instances and their blend runs together: runs index into
            // exactly this upload, and the renderer switches pipelines at
            // each run boundary without ever reordering the paint.
            let list = self.scene.visible_draw_list(&view, at);
            renderer.upload(f.device, f.queue, &list);
            self.uploaded = true;
        }

        // The blur jobs' offscreen passes, encoded before Rune's main pass
        // opens on this same encoder. A scene without blurs returns at the
        // first branch, and a pan re-encodes nothing: the textures are keyed
        // on the upload and the zoom, and the composite follows the view
        // uniform on its own.
        renderer.prepare(f.device, f.queue, f.encoder, &view, at);

        // Forward live shader clock before writing the view uniform.
        let time = f.rt.state.shader_time();
        if self.last_time != Some(time) {
            renderer.set_time(time);
            self.last_time = Some(time);
        }

        // Stage five, every frame. This is the whole of a pan.
        renderer.set_view(f.queue, &view, at);
        self.last_view = Some(view);

        // **Required, and silent when missing.** Without `prepare_ui` the pass
        // draws nothing at all — not our instances and not Rune's own chrome —
        // and no effect hook fires. The frame simply comes back empty.
        f.prepare_ui();

        let clear = f.rt.clear_color();
        let device = f.device;
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark == SLOT {
                renderer.draw(device, pass, site.format);
            }
        });
    }
}

/// The canvas surface. Editor chrome is a normal Rune app; the canvas itself is
/// **one Rune element owning a custom GPU draw** (D-005), which is the effect
/// slot below. Nothing inside it is a Rune element.
pub(crate) fn canvas_view(p: &ui::tokens::Palette) -> rune::El {
    use rune::{col, row};
    use ui::c;
    use ui::tokens::space;
    col()
        .key("canvas-screen")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .px(space::S6)
                .py(space::S6)
                .child(rune::effect(SLOT).key(KEY).w_full().h_full()),
        )
}

/// Scene setup for the GPU canvas spike.
pub(crate) fn show_canvas(s: &mut crate::State) {
    s.canvas = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer as UiRenderer};
    use rune::{Env, Runtime};

    use crate::State;
    use crate::shell_view::view;

    /// Draws one frame through the compositor and returns the window's pixels.
    ///
    /// Modelled on `examples/gpu-compute`'s own test, which is the only
    /// documented way to drive a compositor headlessly.
    fn frame(
        compositor: &mut CanvasCompositor,
        rt: &mut Runtime<State>,
        gpu: &Gpu,
        ui: &mut UiRenderer,
        off: &Offscreen,
        dt: f64,
    ) -> Vec<u8> {
        rt.frame(dt);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut f = rune::compose::Frame {
            device: &gpu.device,
            queue: &gpu.queue,
            encoder: &mut encoder,
            target: &off.view,
            format: OFFSCREEN_FORMAT,
            size: (off.width, off.height),
            dt,
            update_ms: 0.0,
            rt,
            ui,
        };
        compositor.render(&mut f);
        off.copy(&mut encoder);
        ui.submit(&gpu.queue, encoder);
        off.read(&gpu.device)
    }

    /// **D-005 and D-006, proven by a running program rather than by reading
    /// source.** Our own instance buffer, our own pipeline, drawn inside Rune's
    /// pass at an effect slot — and a pan that writes one uniform and no
    /// instances.
    ///
    /// Returns early without a GPU, because CI runners do not all have one. That
    /// is a skip, not a pass: the pull request says so rather than implying the
    /// assertions ran.
    #[test]
    fn the_canvas_paints_the_slot_and_pans_without_re_uploading() {
        let Ok(gpu) = Gpu::try_with_features(Gpu::instance(), None, Default::default()) else {
            eprintln!("skipped: no GPU adapter on this machine");
            return;
        };
        let (w, h) = (1200u32, 760u32);
        let mut rt = Runtime::new(
            State {
                canvas: true,
                // Past the sign-in gate: this test wants the canvas, and
                // D-01 now stands in front of it at launch.
                signin: false,
                theme: crate::theme::Theme::Dark,
                ..State::default()
            },
            view,
            (w as f32, h as f32),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        let mut ui = UiRenderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);

        let mut compositor = CanvasCompositor::new();
        let shown = frame(&mut compositor, &mut rt, &gpu, &mut ui, &off, 0.0);

        let rect = rt.presented(KEY).expect("the slot is laid out").0;
        eprintln!(
            "slot {rect:?} · {:?}",
            compositor.stats().expect("the renderer exists")
        );

        // Count pixels inside the slot that differ from the window background,
        // rather than sampling one. A single sample is not a weaker test, it is a
        // *wrong* one: at 14px cells with 3px gaps a quarter-point can land in a
        // gap, which reads as "nothing rendered" when 4,000 rectangles did.
        let background = [13u8, 13, 13, 255];
        let near = |a: &[u8], b: [u8; 4]| a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= 2);
        let painted = |px: &[u8]| {
            let mut n = 0usize;
            let (x0, y0) = (rect[0] as u32, rect[1] as u32);
            let (x1, y1) = (x0 + rect[2] as u32, y0 + rect[3] as u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    if !near(&px[i..i + 4], background) {
                        n += 1;
                    }
                }
            }
            n
        };

        let slot_area = (rect[2] * rect[3]) as usize;
        let drew = painted(&shown);
        assert!(
            drew > slot_area / 10,
            "our instances cover the slot: {drew} of {slot_area} pixels differ from the background"
        );

        let stats = compositor.stats().expect("the renderer exists");
        assert_eq!(stats.uploads, 1, "one upload for the first frame");
        assert_eq!(stats.view_writes, 1, "and one view write");
        // Three claims, because each is a different thing going wrong if it
        // fails: the draw is non-trivial, culling is actually culling, and the
        // buffer grew past its initial capacity rather than silently truncating.
        assert!(
            stats.drawn > 4096,
            "a few thousand instances, past the initial 4,096 capacity: {}",
            stats.drawn
        );
        assert!(
            (stats.drawn as usize) < demo_scene().len(),
            "culling dropped the offscreen nodes: drew {} of {}",
            stats.drawn,
            demo_scene().len()
        );

        // **The claim the whole performance story rests on.** A pan is a view
        // change: it must reach the uniform and nothing else.
        //
        // Driven through the same path a key press takes — `navigate` moves app
        // state and reports `LiveOnly` — rather than by poking the compositor,
        // so what is tested is the path that actually runs.
        for _ in 0..2 {
            assert_eq!(
                crate::navigate(&mut rt.state, &rune::Key::Right),
                crate::Handled::LiveOnly,
                "panning the canvas must not ask for a commit"
            );
        }
        let panned = frame(&mut compositor, &mut rt, &gpu, &mut ui, &off, 0.016);
        let after = compositor.stats().expect("the renderer exists");
        assert_eq!(
            after.uploads, 1,
            "a pan must not touch the instance buffer; it stayed at one upload"
        );
        assert_eq!(
            after.view_writes, 2,
            "a pan is exactly one more uniform write"
        );
        // The pan must actually move pixels. Comparing whole frames rather than
        // one sample, for the same reason as above.
        let moved = shown
            .chunks(4)
            .zip(panned.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            moved > slot_area / 10,
            "the picture moved: {moved} pixels changed"
        );
    }

    /// **Regression.** A compositor owns the whole frame, so a scene with no
    /// canvas in it must still draw Rune's chrome.
    ///
    /// The first version of `render` returned early when the slot was not laid
    /// out. That is the common case — 64 of the 65 scenes are gallery screens —
    /// and it drew *nothing*: the window came up solid magenta and `--snap`
    /// waited forever for a frame that never arrived. It compiled, it exited 0,
    /// and every existing test still passed, because none of them rendered a
    /// gallery screen through a compositor.
    #[test]
    fn a_scene_without_a_canvas_still_draws_the_ui() {
        let Ok(gpu) = Gpu::try_with_features(Gpu::instance(), None, Default::default()) else {
            eprintln!("skipped: no GPU adapter on this machine");
            return;
        };
        let (w, h) = (600u32, 400u32);
        let mut rt = Runtime::new(
            // canvas: false — a gallery screen, which is what 64 of 65 scenes are.
            State {
                canvas: false,
                theme: crate::theme::Theme::Dark,
                ..State::default()
            },
            view,
            (w as f32, h as f32),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        let mut ui = UiRenderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);

        let mut compositor = CanvasCompositor::new();
        let pixels = frame(&mut compositor, &mut rt, &gpu, &mut ui, &off, 0.0);

        assert!(
            rt.presented(KEY).is_none(),
            "this scene has no canvas slot, which is the point"
        );
        let painted = pixels.chunks(4).filter(|p| p[3] != 0).count();
        assert!(
            painted > (w * h) as usize / 2,
            "the gallery screen rendered: {painted} of {} pixels have coverage",
            w * h
        );
        assert_eq!(
            compositor.stats().map(|s| s.drawn),
            Some(0),
            "and the canvas drew nothing, because there is no canvas here"
        );
    }
    /// A fill reaches the screen as the colour it was given.
    ///
    /// The shader had its two sRGB branches the wrong way round, so every mid
    /// tone was de-gammaed: the seed's `#2563EB` button came back `#0420D5`,
    /// while Rune's own chrome in the same capture was pixel-exact. It is
    /// invisible on white and on near-black, which is why a demo scene full of
    /// greys and a canvas of grey artboards never showed it.
    ///
    /// Asserted against the **exact** value rather than a tolerance, because
    /// the exact render path is pixel-diffed against real Chrome
    /// (`0005-canvas-renderer.md`) and "close enough" is not a thing it can be.
    ///
    /// End to end on purpose — document, layout, instances, shader. The bug
    /// lived in the last of those and would have survived a unit test on any
    /// of the others.
    #[test]
    fn a_fill_arrives_as_the_colour_it_was_given() {
        let Ok(gpu) = Gpu::try_with_features(Gpu::instance(), None, Default::default()) else {
            eprintln!("skipped: no GPU adapter on this machine");
            return;
        };
        let (w, h) = (1200u32, 760u32);
        let mut rt = Runtime::new(
            State {
                live: true,
                theme: crate::theme::Theme::Dark,
                // Past the sign-in gate, same as the canvas tests above.
                signin: false,
                ..State::default()
            },
            view,
            (w as f32, h as f32),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        let mut ui = UiRenderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);

        let mut compositor = CanvasCompositor::new();
        let shown = frame(&mut compositor, &mut rt, &gpu, &mut ui, &off, 0.0);

        // The seed's `bg-brand`. Counted rather than sampled at a coordinate,
        // so the test asserts the colour and not the layout — those have their
        // own tests, and one failure should name one cause.
        const BRAND: [u8; 3] = [0x25, 0x63, 0xEB];
        let exact = shown
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] == BRAND[0] && px[1] == BRAND[1] && px[2] == BRAND[2])
            .count();
        assert!(
            exact > 1_000,
            "the brand fill must reach the screen unchanged; \
             found {exact} exact pixels of #2563EB"
        );
    }
}
