//! Export a node to a PNG file: D-34's write-a-real-file half.
//!
//! The pixels come from the same `canvas::Renderer` the window draws with,
//! through `canvas::offscreen` — one renderer, two sinks, so the goldens
//! that hold the renderer are evidence about what an export produces.
//!
//! The scene here is deliberately not `document_scene::scene`: an export is
//! the node alone, at its own origin, with no artboard chrome, no selection
//! ring, no handles and no overlays. What is shared is everything below the
//! scene — the solve, the paint, the glyph path — which is where drift would
//! be a lie about the document.

use canvas::{Node, Scene};
use crdt::NodeId;
use rune::Tx;

use crate::State;

impl State {
    /// Ask where to save, then render the selection and write the file.
    pub(crate) fn export_selection(&mut self, tx: &mut Tx) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let name = self
            .doc
            .editor
            .document()
            .get(node, client::tree::NAME)
            .unwrap_or("Layer")
            .to_owned();
        let scale = self.export_scale;
        let suffix = if scale > 1 {
            format!("@{scale}x")
        } else {
            String::new()
        };
        let options = rune::FileDialogOptions {
            file_name: Some(format!("{name}{suffix}.png")),
            ..rune::FileDialogOptions::default()
        }
        .confirm_label("Export");
        tx.save_file(options, move |st: &mut State, result, _tx| {
            // A dismissed dialog is a decision, not an error; a failed one is
            // reported like a failed write.
            let path = match result {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(error) => {
                    st.export_status = Some(format!("Export failed: {error}"));
                    st.edits += 1;
                    return;
                }
            };
            st.export_status = Some(match st.write_png(node, scale, &path) {
                Ok(bytes) => format!(
                    "Exported {} \u{00B7} {} KB",
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    bytes.div_ceil(1024),
                ),
                Err(why) => format!("Export failed: {why}"),
            });
            st.edits += 1;
        });
    }

    /// Render `node` at `scale` and write the PNG. Returns the byte count.
    pub(crate) fn write_png(
        &self,
        node: NodeId,
        scale: u8,
        path: &std::path::Path,
    ) -> Result<usize, String> {
        let (scene, w, h) = self.export_scene(node, f32::from(scale))?;
        // A device of our own rather than the window's: the compositor owns
        // that one and no handler can reach it (the Rune trap table says so).
        // Acquisition costs tens of milliseconds, which an explicit export
        // can afford.
        rune::gpu::register_wgsl_compiler();
        let gpu = acquire()?;
        let image = canvas::offscreen::render_with(
            &gpu,
            &scene,
            (w * f32::from(scale)).ceil() as u32,
            (h * f32::from(scale)).ceil() as u32,
            // Transparent: the node's own fill is the background if it has
            // one, and inventing white would bake a colour nobody chose.
            [0.0, 0.0, 0.0, 0.0],
            Some(&self.atlas.borrow()),
        )?;
        image
            .write_png(path)
            .map_err(|e| format!("writing {}: {e}", path.display()))?;
        Ok(image.to_png().len())
    }

    /// The node's subtree as a scene at its own origin, scaled.
    ///
    /// # Errors
    /// When the node is not laid out on its page — an export of something
    /// that is not on the canvas would be a picture of nothing.
    pub(crate) fn export_scene(
        &self,
        node: NodeId,
        scale: f32,
    ) -> Result<(Scene, f32, f32), String> {
        let page = self
            .active_page()
            .ok_or_else(|| "the document has no page".to_owned())?;
        let active = self.active();
        let boxes = crate::document_scene::rects(&self.doc.editor, page, active);
        let own = boxes
            .iter()
            .find(|rect| rect.node == node)
            .ok_or_else(|| "the selection is not on the canvas".to_owned())?;
        let (origin_x, origin_y, w, h) = (own.x, own.y, own.w, own.h);

        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let subtree = collect(&self.doc.editor, node);
        let mut scene = Scene::new();
        let mut atlas = self.atlas.borrow_mut();
        for rect in boxes.iter().filter(|rect| subtree.contains(&rect.node)) {
            let fill = client::paint::fill_with(
                &self.doc.editor,
                rect.node,
                rect.active,
                &library,
                &theme,
            );
            scene.push(Node {
                rect: [
                    (rect.x - origin_x) * scale,
                    (rect.y - origin_y) * scale,
                    rect.w * scale,
                    rect.h * scale,
                ],
                radius: 0.0,
                fill,
                border_width: 0.0,
                border: [0.0; 4],
                glyph: None,
            });
            if let Some(run) =
                client::layout::text_of(&self.doc.editor, rect.node, rect.active, &library, &theme)
            {
                // The run at export scale: the atlas rasterises at the scaled
                // size, so a 2x export has 2x glyphs rather than stretched 1x.
                let scaled = client::layout::TextRun {
                    size: run.size * scale,
                    ..run
                };
                crate::document_scene::glyphs(
                    &mut scene,
                    &mut atlas,
                    &scaled,
                    (rect.x - origin_x) * scale,
                    (rect.y - origin_y) * scale,
                    rect.w * scale,
                    client::paint::text_colour(
                        &self.doc.editor,
                        rect.node,
                        rect.active,
                        &library,
                        &theme,
                    ),
                );
            }
        }
        Ok((scene, w, h))
    }
}

/// The node and everything under it.
fn collect(editor: &client::Editor, root: NodeId) -> std::collections::HashSet<NodeId> {
    let mut out = std::collections::HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        out.insert(node);
        stack.extend(editor.children(node));
    }
    out
}

/// A device for one export.
fn acquire() -> Result<canvas::offscreen::Gpu, String> {
    let instance =
        rune::gpu::Instance::new(rune::gpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        rune::task::block_on(instance.request_adapter(&rune::gpu::RequestAdapterOptions {
            power_preference: rune::gpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no GPU adapter: {e:?}"))?;
    let (device, queue) =
        rune::task::block_on(adapter.request_device(&rune::gpu::DeviceDescriptor {
            label: Some("export"),
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;
    let info = rune::gpu::describe_gpu(&device);
    Ok(canvas::offscreen::Gpu {
        device,
        queue,
        info,
    })
}
