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
    /// Ask where to save (native) or render and download (wasm32).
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
        let filename = format!("{name}{suffix}.png");

        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions {
                file_name: Some(filename),
                ..rune::FileDialogOptions::default()
            }
            .confirm_label("Export");
            tx.save_file(options, move |st: &mut State, result, _tx| {
                let path = match result {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        st.export_status = Some(format!("Export failed: {error}"));
                        st.edits += 1;
                        return;
                    }
                };
                let outcome = st.write_png(node, scale, &path);
                match &outcome {
                    Ok(_) => st.toast(
                        crate::toast::Tone::Accept,
                        format!(
                            "Exported {}",
                            path.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ),
                        folder_line(&path),
                    ),
                    Err(why) => st.toast(crate::toast::Tone::Reject, "Export failed", why.clone()),
                }
                st.export_status = Some(match outcome {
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

        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            let mut atlas = typeset::atlas::Atlas::new();
            let (scene, w, h) =
                match self.export_scene_with_atlas(node, f32::from(scale), &mut atlas) {
                    Ok(built) => built,
                    Err(why) => {
                        self.toast(crate::toast::Tone::Reject, "Export failed", why.clone());
                        self.export_status = Some(format!("Export failed: {why}"));
                        self.edits += 1;
                        return;
                    }
                };
            let images = self.assets.images();
            let px_w = (w * f32::from(scale)).ceil() as u32;
            let px_h = (h * f32::from(scale)).ceil() as u32;
            self.export_web_rx = Some(crate::host::http::spawn_async(
                self.waker.clone(),
                async move {
                    let png = render_png_async(scene, px_w, px_h, atlas, images).await?;
                    crate::host::fs_io::trigger_download(&filename, "image/png", &png)?;
                    Ok((filename, png.len()))
                },
            ));
            self.edits += 1;
        }
    }

    /// Render `node` at `scale` and write the PNG. Returns the byte count.
    #[cfg(not(target_arch = "wasm32"))]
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
        // The decoded assets and the svg rasters, exactly what the window's
        // atlas holds, so an image fill exports its pixels rather than the
        // loading-state fill. An asset the store has not decoded (or a
        // raster the scan has not made) still exports the plain fill, which
        // is the renderer's documented loading state on both sinks.
        let images = self.assets.images();
        let uploads: Vec<canvas::ImageUpload<'_>> = images
            .iter()
            .map(|asset| canvas::ImageUpload {
                key: &asset.name,
                width: asset.width,
                height: asset.height,
                pixels: &asset.pixels,
            })
            .collect();
        let image = canvas::offscreen::render_full(
            &gpu,
            &scene,
            (w * f32::from(scale)).ceil() as u32,
            (h * f32::from(scale)).ceil() as u32,
            // Transparent: the node's own fill is the background if it has
            // one, and inventing white would bake a colour nobody chose.
            [0.0, 0.0, 0.0, 0.0],
            Some(&self.atlas.borrow()),
            &uploads,
        )?;
        image
            .write_png(path)
            .map_err(|e| format!("writing {}: {e}", path.display()))?;
        Ok(image.to_png().len())
    }

    /// The node's subtree as a scene at its own origin, scaled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn export_scene(
        &self,
        node: NodeId,
        scale: f32,
    ) -> Result<(Scene, f32, f32), String> {
        let mut atlas = self.atlas.borrow_mut();
        self.export_scene_with_atlas(node, scale, &mut atlas)
    }

    pub(crate) fn export_scene_with_atlas(
        &self,
        node: NodeId,
        scale: f32,
        atlas: &mut typeset::atlas::Atlas,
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
        for rect in boxes.iter().filter(|rect| subtree.contains(&rect.node)) {
            let fill = client::paint::fill_with(
                &self.doc.editor,
                rect.node,
                rect.active,
                &library,
                &theme,
            );
            // The gradient exports as it draws, through the same shader the
            // canvas uses, so there is no solid-colour fallback to document:
            // the export is the exact path and paints the real thing. The
            // export does not compose group opacity (see the fill below), so
            // the composite's own fade is 1.
            let gradient = crate::gradient::gradient_of(
                &self.doc.editor,
                rect.node,
                rect.active,
                &library,
                &theme,
                rect.w,
                rect.h,
                1.0,
            );
            // The node's blend exports as it draws: a multiplied layer
            // flattened to normal would be a picture of a different design.
            let blend = crate::document_scene::blend_of(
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
                // Corners export as they draw; an export with square corners
                // on a rounded card would be a picture of a different design.
                radii: client::radius::radii_with(
                    &self.doc.editor,
                    rect.node,
                    rect.active,
                    &library,
                    &theme,
                ),
                // Rotation stays out of an export: it is the canvas's
                // presentation of the page, not the node's own pixels.
                angle: 0.0,
                fill,
                gradient,
                border_widths: [0.0; 4],
                border: [0.0; 4],
                clip: None,
                glyph: None,
                blend,
                // The image fill and flips export as they draw. The export
                // renderer is handed no image bytes yet (the asset pipeline
                // slice owns that), so an image node exports its plain fill,
                // the renderer's documented loading state; the moment the
                // pipeline feeds the export's renderer, this flatten is
                // already correct. The export does not compose group
                // opacity, so the composite's own fade is 1, like the
                // gradient's above.
                image: crate::document_scene::image_of(
                    &self.doc.editor,
                    rect.node,
                    rect.active,
                    &library,
                    &theme,
                    1.0,
                )
                .or_else(|| {
                    // An svg node exports through the same raster key the
                    // canvas draws, so the two cannot show different pixels.
                    crate::svg_raster::fill_of(
                        &self.doc.editor,
                        rect.node,
                        rect.active,
                        &library,
                        &theme,
                        1.0,
                    )
                }),
                flip: {
                    let (x, y) = client::image::flips_with(
                        &self.doc.editor,
                        rect.node,
                        rect.active,
                        &library,
                        &theme,
                    );
                    [x, y]
                },
                // Shadows and blurs stay out of an export for now, like the
                // borders and clips this flatten already skips: a stated
                // gap, not an oversight. The canvas flatten draws them.
                shadow: canvas::Shadow::None,
                ..Node::default()
            });
            if let Some(run) =
                client::layout::text_of(&self.doc.editor, rect.node, rect.active, &library, &theme)
            {
                // The run at export scale: the atlas rasterises at the
                // scaled size, and leading, tracking and indent ride along,
                // so a 2x export is 2x typography rather than stretched 1x.
                let scaled = run.scaled(scale);
                crate::document_scene::glyphs(
                    &mut scene,
                    atlas,
                    &scaled,
                    [(rect.x - origin_x) * scale, (rect.y - origin_y) * scale],
                    [rect.w * scale, rect.h * scale],
                    client::paint::text_colour(
                        &self.doc.editor,
                        rect.node,
                        rect.active,
                        &library,
                        &theme,
                    ),
                    // The export path does not clip yet: it draws the subtree
                    // alone, where an ancestor's overflow is out of frame.
                    None,
                    // And it renders the node flat; rotation is the canvas's
                    // presentation of the page, not the node's own pixels.
                    &crate::rotate::Spin::flat([0.0, 0.0]),
                    blend,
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

/// A device for one export on native builds.
#[cfg(not(target_arch = "wasm32"))]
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

/// Async offscreen PNG render for browser wasm32.
#[cfg(target_arch = "wasm32")]
async fn render_png_async(
    scene: Scene,
    width: u32,
    height: u32,
    atlas: typeset::atlas::Atlas,
    images: Vec<crate::canvas_host::ImageAsset>,
) -> Result<Vec<u8>, String> {
    rune::gpu::register_wgsl_compiler();
    let instance =
        rune::gpu::Instance::new(rune::gpu::InstanceDescriptor::new_without_display_handle());
    let adapter = instance
        .request_adapter(&rune::gpu::RequestAdapterOptions {
            power_preference: rune::gpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| format!("no GPU adapter: {e:?}"))?;
    let (device, queue) = adapter
        .request_device(&rune::gpu::DeviceDescriptor {
            label: Some("export"),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no GPU device: {e}"))?;
    let info = rune::gpu::describe_gpu(&device);
    let gpu = canvas::offscreen::Gpu {
        device,
        queue,
        info,
    };
    let uploads: Vec<canvas::ImageUpload<'_>> = images
        .iter()
        .map(|asset| canvas::ImageUpload {
            key: &asset.name,
            width: asset.width,
            height: asset.height,
            pixels: &asset.pixels,
        })
        .collect();
    let image = canvas::offscreen::render_full(
        &gpu,
        &scene,
        width.max(1),
        height.max(1),
        [0.0, 0.0, 0.0, 0.0],
        Some(&atlas),
        &uploads,
    )?;
    Ok(image.to_png())
}

/// One row of D-56's left pane: a frame, its name, and its laid-out size.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExportTarget {
    pub(crate) node: NodeId,
    pub(crate) name: String,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl State {
    /// The frames D-56's dialog lists: the page's top level, named and
    /// measured from the layout the canvas drew.
    #[must_use]
    pub(crate) fn export_targets(&self) -> Vec<ExportTarget> {
        let Some(page) = self.active_page() else {
            return Vec::new();
        };
        let active = self.active();
        let boxes = crate::document_scene::rects(&self.doc.editor, page, active);
        self.doc
            .editor
            .children(page)
            .into_iter()
            .map(|frame| {
                let (width, height) = boxes
                    .iter()
                    .find(|rect| rect.node == frame)
                    .map_or((0.0, 0.0), |rect| (rect.w, rect.h));
                ExportTarget {
                    node: frame,
                    name: self
                        .doc
                        .editor
                        .document()
                        .get(frame, client::tree::NAME)
                        .unwrap_or("Frame")
                        .to_owned(),
                    width,
                    height,
                }
            })
            .collect()
    }

    /// The targets still ticked: what Export will actually write.
    #[must_use]
    pub(crate) fn export_included(&self) -> Vec<ExportTarget> {
        self.export_targets()
            .into_iter()
            .filter(|target| !self.export_excluded.contains(&target.node))
            .collect()
    }

    /// Tick or untick one frame in the dialog.
    pub(crate) fn toggle_export_target(&mut self, node: NodeId) {
        if !self.export_excluded.remove(&node) {
            self.export_excluded.insert(node);
        }
        self.edits += 1;
    }

    /// Pick where exports land, ahead of exporting (D-56's Destination).
    pub(crate) fn choose_export_dest(&mut self, tx: &mut Tx) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let options = rune::FileDialogOptions {
                title: "Export to".to_owned(),
                ..rune::FileDialogOptions::default()
            }
            .confirm_label("Choose");
            tx.open_folder(options, move |st: &mut State, result, _tx| {
                if let Ok(Some(path)) = result {
                    st.export_dest = Some(path);
                    st.edits += 1;
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
        }
    }

    pub(crate) fn open_export(&mut self) {
        if !self.export_targets().is_empty() {
            self.export_open = true;
            self.export_excluded.clear();
            self.edits += 1;
        }
    }

    pub(crate) fn close_export(&mut self) {
        self.export_open = false;
        self.edits += 1;
    }

    /// Ask for a folder, then write every frame into it at the chosen scale.
    ///
    /// One dialog for the set: a save panel per frame would ask the person
    /// the same question N times, and the artboard's own button says
    /// "Export 3 frames", not "start three exports".
    pub(crate) fn export_frames(&mut self, tx: &mut Tx) {
        let targets = self.export_included();
        if targets.is_empty() {
            self.close_export();
            return;
        }
        let scale = self.export_scale;
        let with_suffix = self.export_suffix;
        self.close_export();

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(folder) = self.export_dest.clone() {
                self.write_frames(&targets, scale, with_suffix, &folder);
                return;
            }
            let options = rune::FileDialogOptions {
                title: "Export frames".to_owned(),
                ..rune::FileDialogOptions::default()
            }
            .confirm_label("Export");
            tx.open_folder(options, move |st: &mut State, result, _tx| {
                let folder = match result {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        st.export_status = Some(format!("Export failed: {error}"));
                        st.edits += 1;
                        return;
                    }
                };
                st.write_frames(&targets, scale, with_suffix, &folder);
            });
            self.edits += 1;
        }

        #[cfg(target_arch = "wasm32")]
        {
            let _ = tx;
            let suffix = if with_suffix && scale > 1 {
                format!("@{scale}x")
            } else {
                String::new()
            };
            let mut jobs = Vec::with_capacity(targets.len());
            for target in &targets {
                let mut atlas = typeset::atlas::Atlas::new();
                if let Ok((scene, w, h)) =
                    self.export_scene_with_atlas(target.node, f32::from(scale), &mut atlas)
                {
                    let filename = format!("{}{suffix}.png", target.name);
                    let px_w = (w * f32::from(scale)).ceil() as u32;
                    let px_h = (h * f32::from(scale)).ceil() as u32;
                    jobs.push((filename, scene, px_w, px_h, atlas));
                }
            }
            let images = self.assets.images();
            self.export_web_rx = Some(crate::host::http::spawn_async(
                self.waker.clone(),
                async move {
                    let mut total_bytes = 0usize;
                    let count = jobs.len();
                    for (filename, scene, px_w, px_h, atlas) in jobs {
                        let png =
                            render_png_async(scene, px_w, px_h, atlas, images.clone()).await?;
                        total_bytes += png.len();
                        crate::host::fs_io::trigger_download(&filename, "image/png", &png)?;
                    }
                    let label = format!("{count} frame{}", if count == 1 { "" } else { "s" });
                    Ok((label, total_bytes))
                },
            ));
            self.edits += 1;
        }
    }

    /// Write one set of frames into one folder, and say how it went.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_frames(
        &mut self,
        targets: &[ExportTarget],
        scale: u8,
        with_suffix: bool,
        folder: &std::path::Path,
    ) {
        let suffix = if with_suffix && scale > 1 {
            format!("@{scale}x")
        } else {
            String::new()
        };
        let mut written = 0usize;
        let mut failed: Option<String> = None;
        for target in targets {
            let path = folder.join(format!("{}{suffix}.png", target.name));
            match self.write_png(target.node, scale, &path) {
                Ok(_) => written += 1,
                Err(why) => failed = Some(why),
            }
        }
        match &failed {
            Some(why) => self.toast(crate::toast::Tone::Reject, "Export failed", why.clone()),
            None => self.toast_with(
                crate::toast::Tone::Accept,
                format!(
                    "Exported {written} frame{}",
                    if written == 1 { "" } else { "s" }
                ),
                format!(
                    "Saved to {}",
                    folder
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
                // The artboard's action link: the export's next step.
                Some((
                    "Open folder".to_owned(),
                    crate::toast::Action::OpenFolder(folder.to_path_buf()),
                )),
            ),
        }
        self.export_status = Some(match failed {
            // A partial export must not read as a full one: the failure
            // wins the status line even when some frames landed.
            Some(why) => format!("Export failed: {why}"),
            None => format!(
                "Exported {written} frame{} \u{00B7} {}",
                if written == 1 { "" } else { "s" },
                folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        });
        self.edits += 1;
    }
}

/// "Saved to Downloads", from the file's own parent.
#[cfg(not(target_arch = "wasm32"))]
fn folder_line(path: &std::path::Path) -> String {
    path.parent()
        .and_then(|parent| parent.file_name())
        .map(|name| format!("Saved to {}", name.to_string_lossy()))
        .unwrap_or_else(|| "Saved".to_owned())
}
