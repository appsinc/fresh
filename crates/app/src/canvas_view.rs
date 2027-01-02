//! What the canvas draws, and what a gesture in progress draws over it.
//!
//! Split from `main.rs` at the 800-line cap. The seam is a real one: this file
//! is the whole of the bridge between the shell's state and the compositor,
//! and what stays behind is the state itself. Canvas content is **not Rune
//! elements** (D-005), so everything here ends in a `Scene` rather than in an
//! element tree.

use crate::{State, canvas_host, document_scene, edit};

impl State {
    /// The marquee's rectangle in canvas space, while one is being swept.
    fn marquee(&self) -> Option<(f32, f32, f32, f32)> {
        let edit::Drag::Marquee { from } = self.drag? else {
            return None;
        };
        let (px, py) = self.pointer?;
        let to = self.to_canvas(px, py);
        Some((
            from.0.min(to.0),
            from.1.min(to.1),
            (to.0 - from.0).abs(),
            (to.1 - from.1).abs(),
        ))
    }

    /// Where a move in progress would drop, as a line in canvas space.
    ///
    /// **The same [`document_scene::drop_target`] the drop itself runs**, so
    /// the line cannot promise one place and the edit do another.
    fn insertion(&self) -> Option<(f32, f32, f32, f32)> {
        let edit::Drag::Move { node, at } = self.drag? else {
            return None;
        };
        document_scene::insertion_line(
            &self.doc.editor,
            self.active_page()?,
            self.active(),
            at.0,
            at.1,
            node,
        )
    }

    /// [`State::insertion`], for a test that drives a whole gesture.
    #[cfg(test)]
    pub(crate) fn insertion_for_test(&self) -> Option<(f32, f32, f32, f32)> {
        self.insertion()
    }
}

impl canvas_host::HasView for State {
    fn canvas_view(&self) -> canvas::View {
        self.view
    }

    fn shader_time(&self) -> f32 {
        if self.creative.shader_playing {
            self.clock as f32
        } else {
            0.0
        }
    }

    /// Zero is the GPU spike's demo scene, which never changes. Live mode
    /// counts from one and moves with every edit, so switching between the two
    /// screens is itself a change and the compositor rebuilds.
    fn glyph_atlas(&self) -> core::cell::Ref<'_, typeset::atlas::Atlas> {
        self.atlas.borrow()
    }

    fn image_assets(&self) -> Vec<canvas_host::ImageAsset> {
        // Decoded assets and svg rasters: one list, because the compositor
        // uploads one atlas and one revision guards both.
        self.assets.images()
    }

    fn image_revision(&self) -> u64 {
        self.assets.revision()
    }

    fn scene_generation(&self) -> u64 {
        if self.live {
            // **Everything the scene draws has to move this.** It counted
            // edits alone, so selecting a node changed nothing on the canvas:
            // the ring and the handles appeared only when an edit happened to
            // rebuild for another reason, which made selection look like a
            // control that did nothing.
            //
            // The mode is here for the same reason -- a mode switch would
            // otherwise present the previous mode's instances -- and so is the
            // marquee, which is drawn into the scene and changes every frame
            // of a sweep.
            let mut generation = 1 + self.edits * 2 + u64::from(self.mode_dark);
            for node in self.doc.editor.selection().nodes() {
                generation = generation
                    .rotate_left(7)
                    .wrapping_add(*node)
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            // A rotation in progress is drawn from its preview angle, which
            // changes every frame of the turn.
            if let Some(crate::edit::Drag::Rotate { to, .. }) = self.drag {
                generation = generation
                    .rotate_left(11)
                    .wrapping_add(u64::from(to.to_bits()));
            }
            // The marquee and the insertion line are both drawn into the
            // scene and both change every frame of a gesture.
            for value in [self.guides.0, self.guides.1].into_iter().flatten() {
                generation = generation
                    .rotate_left(3)
                    .wrapping_add(u64::from(value.to_bits()));
            }
            // The precision chrome is screen-anchored (rulers) and
            // screen-sized (labels, hairlines), so the live scene depends on
            // the view: a pan or a zoom here rebuilds. The demo canvas keeps
            // its uniform-only pan, which is where that budget is measured.
            for value in [self.view.zoom, self.view.pan[0], self.view.pan[1]] {
                generation = generation
                    .rotate_left(9)
                    .wrapping_add(u64::from(value.to_bits()));
            }
            generation = generation
                .rotate_left(2)
                .wrapping_add(u64::from(self.grids_shown))
                .rotate_left(2)
                .wrapping_add(u64::from(self.pixel_grid))
                .rotate_left(2)
                .wrapping_add(u64::from(self.inspector_proto))
                .rotate_left(2)
                .wrapping_add(u64::from(self.alt_held))
                .rotate_left(3)
                .wrapping_add(self.creative.mode as u64)
                .rotate_left(5)
                .wrapping_add(u64::from(self.vm.motion_time_ms.to_bits()))
                .rotate_left(3)
                .wrapping_add(self.vm.vector_tool as u64);
            if let Some((si, ai)) = self.vm.active_anchor {
                generation = generation
                    .rotate_left(5)
                    .wrapping_add((si as u64).wrapping_mul(31).wrapping_add(ai as u64 + 1));
            }
            if let Some(hovered) = self.hovered_node {
                generation = generation
                    .rotate_left(7)
                    .wrapping_add(hovered)
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            // A guide drag draws its preview from the drag itself.
            if let Some(crate::edit::Drag::Guide {
                at, delete, index, ..
            }) = self.drag
            {
                generation = generation
                    .rotate_left(13)
                    .wrapping_add(u64::from(at.to_bits()))
                    .wrapping_add(u64::from(delete))
                    .wrapping_add(index.map_or(0, |i| i as u64 + 1));
            }
            if let Some(node) = self.text_editing {
                generation = generation.rotate_left(7).wrapping_add(node);
            }
            // The Add auto layout preview draws in this scene, so entering,
            // leaving or replanning it must rebuild (0047).
            if let Some(pending) = &self.convert {
                generation = generation.rotate_left(3).wrapping_add(pending.frame);
                for ghost in &pending.ghosts {
                    for value in ghost {
                        generation = generation
                            .rotate_left(5)
                            .wrapping_add(u64::from(value.to_bits()));
                    }
                }
            }
            for rect in [self.marquee(), self.insertion()].into_iter().flatten() {
                for value in [rect.0, rect.1, rect.2, rect.3] {
                    generation = generation
                        .rotate_left(5)
                        .wrapping_add(u64::from(value.to_bits()));
                }
            }
            generation
        } else {
            // The demo grid is zero and never changes; the scale file is its
            // own constant generation so the two canvas scenes cannot present
            // each other's instances.
            u64::from(self.scale_file)
        }
    }

    fn build_scene(&self, dark: bool) -> canvas::Scene {
        if self.live {
            // The page the rail is showing (D-100), which is what the canvas
            // draws: a scene rooted at the document would lay every page's
            // artboards on top of one another.
            let Some(page) = self.active_page() else {
                return canvas::Scene::new();
            };
            // The palette is the *editor's*, which is why it is read here and
            // not inside `document`: the artwork's colours come from the
            // document and only its edge comes from the chrome.
            let palette = ui::tokens::Palette::new(dark);
            let line = palette.line_strong;
            let mut scene = document_scene::scene(
                &self.doc.editor,
                page,
                self.active(),
                [
                    f32::from(line.r) / 255.0,
                    f32::from(line.g) / 255.0,
                    f32::from(line.b) / 255.0,
                    1.0,
                ],
                &mut self.atlas.borrow_mut(),
                document_scene::Overlay {
                    marquee: self.marquee(),
                    insertion: self.insertion(),
                    guides: self.guides,
                    spin: match self.drag {
                        Some(crate::edit::Drag::Rotate { node, to, .. }) => Some((node, to)),
                        _ => None,
                    },
                    editing: self.text_editing,
                    motion_time_ms: (self.creative.mode
                        == crate::creative_state::EditorMode::Motion
                        || self.vm.motion_time_ms > 0.0)
                        .then_some(self.vm.motion_time_ms),
                },
            );
            // The precision chrome, over everything: rulers, guides, layout
            // grids, the pixel grid and the frame labels all ride this same
            // scene (D-005), never Rune elements.
            crate::chrome_scene::draw(&mut scene, self, page, &palette);
            scene
        } else if self.scale_file {
            // The scale proof's photon scene (0046): the same deterministic
            // 10k file the benches and the goldens measure, under a real
            // window, so `just bench-photon` can put latency numbers on it.
            canvas::file::file_of(10_000)
        } else {
            canvas_host::demo_scene()
        }
    }
}
