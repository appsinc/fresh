//! `scene.rs`'s unit tests, split out at the 800-line cap.

use super::*;

const AT: Placement = Placement {
    origin: [0.0, 0.0],
    size: [100.0, 100.0],
    viewport: [100.0, 100.0],
    scale: 1.0,
    srgb_blend: false,
};

fn node(x: f32, y: f32) -> Node {
    Node {
        rect: [x, y, 10.0, 10.0],
        radii: [2.0; 4],
        angle: 0.0,
        fill: [1.0, 0.0, 0.0, 1.0],
        gradient: None,
        border_widths: [1.0; 4],
        border: [0.0, 0.0, 0.0, 1.0],
        clip: None,
        glyph: None,
        blend: Blend::Normal,
        shadow: Shadow::None,
        blur: None,
        backdrop_blur: None,
        stroke_style: crate::dash::StrokeStyle::Solid,
        image: None,
        flip: [false; 2],
        shader: None,
        photo_grade: None,
    }
}

/// The claim D-005 and the seam both rest on. If this ever fails, the
/// instance buffer is no longer Rune's and T1 is gone.
#[test]
fn the_instance_abi_is_still_128_bytes() {
    assert_eq!(core::mem::size_of::<Instance>(), 128);
}

#[test]
fn a_node_fills_only_the_words_the_shader_reads() {
    let i = node(1.0, 2.0).instance();
    assert_eq!(i.rect, [1.0, 2.0, 10.0, 10.0]);
    assert_eq!(i.radii, [2.0; 4]);
    // Per-corner radii reach the GPU word unreordered: the shader's
    // quadrant select depends on this order, so a swap here would round
    // the wrong corner and nothing but a render would say so.
    let uneven = Node {
        radii: [1.0, 2.0, 3.0, 4.0],
        ..node(0.0, 0.0)
    };
    assert_eq!(uneven.instance().radii, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(i.params[0], 1.0, "border width");
    assert_eq!(i.uv, [0.0; 4], "uv is not ours yet");
    assert_eq!(
        i.fade, [0; 4],
        "never write a fade word we do not understand"
    );
}

/// A plain node's paint record is zero outside the border row, which is
/// the encoding's whole contract: zero means "what the ABI alone would
/// have drawn", so an untouched scene stays byte-identical.
#[test]
fn a_plain_nodes_record_is_zero_outside_the_border_row() {
    let rec = node(0.0, 0.0).paint_rec();
    assert_eq!(rec.words[0], [1.0; 4], "the border widths");
    for (row, words) in rec.words.iter().enumerate().skip(1) {
        assert_eq!(*words, [0.0; 4], "row {row}");
    }
}

/// A gradient node's record carries the gradient rows beside the border
/// row, so neither owner tramples the other.
#[test]
fn a_gradient_rides_beside_the_border_widths() {
    let gradient = crate::gradient::Gradient {
        kind: crate::gradient::Kind::Linear { angle: 1.0 },
        stops: [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0; 4]],
        positions: [0.0, 1.0, 0.0],
        count: 2,
        blend: crate::gradient::LayerBlend::Normal,
        opacity: 1.0,
    };
    let rec = Node {
        gradient: Some(gradient),
        ..node(0.0, 0.0)
    }
    .paint_rec();
    assert_eq!(rec.words[0], [1.0; 4], "the border widths survive");
    assert_eq!(rec.words[1], [1.0, 1.0, 1.0, 0.0], "kind and angle");
    assert_eq!(rec.words[5][3], 2.0, "the stop count");
}

/// The rotation rides in `params[2]`, which is shadow sigma in Rune's ABI
/// and unused by both sides of ours. An unrotated node leaves it zero, so
/// a buffer with no rotation in it is byte-identical to what it was.
#[test]
fn the_rotation_rides_in_the_shadow_sigma_word() {
    assert_eq!(node(0.0, 0.0).instance().params[2], 0.0);
    let turned = Node {
        angle: 0.5,
        ..node(0.0, 0.0)
    };
    assert_eq!(turned.instance().params[2], 0.5);
}

/// The clip word: all zeroes is the ABI's "no clip", and a clipped node
/// writes its rectangle through unchanged.
#[test]
fn the_clip_word_is_zero_until_a_node_is_clipped() {
    assert_eq!(node(0.0, 0.0).instance().clip, [0.0; 4]);
    let clipped = Node {
        clip: Some([1.0, 2.0, 30.0, 40.0]),
        ..node(0.0, 0.0)
    };
    assert_eq!(clipped.instance().clip, [1.0, 2.0, 30.0, 40.0]);
}

#[test]
fn culling_keeps_what_the_view_can_see() {
    let mut scene = Scene::new();
    scene.push(node(0.0, 0.0));
    scene.push(node(50.0, 50.0));
    scene.push(node(500.0, 500.0));

    let view = View::default();
    assert_eq!(
        scene.instances().len(),
        3,
        "the exact path draws everything"
    );
    assert_eq!(
        scene.visible_instances(&view, AT).len(),
        2,
        "the far node is offscreen"
    );
}

/// Panning must change *which* nodes are visible without changing the scene.
#[test]
fn panning_changes_the_visible_set_and_not_the_scene() {
    let mut scene = Scene::new();
    scene.push(node(0.0, 0.0));
    scene.push(node(500.0, 500.0));
    let before = scene.clone();

    let panned = View {
        pan: [495.0, 495.0],
        zoom: 1.0,
    };
    let visible = scene.visible_instances(&panned, AT);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].rect[0], 500.0, "the far node, now near");
    assert_eq!(scene, before, "culling must not mutate the scene");
}

/// A node touching the view's edge from outside is out, so two adjacent
/// views never both claim it.
#[test]
fn the_overlap_test_is_half_open() {
    let mut scene = Scene::new();
    scene.push(Node {
        rect: [100.0, 0.0, 10.0, 10.0],
        ..node(0.0, 0.0)
    });
    assert_eq!(
        scene.visible_instances(&View::default(), AT).len(),
        0,
        "a node starting exactly at the right edge is out"
    );
}

/// Zero rotation must leave the bounds bit-identical to the rect, so an
/// unrotated document culls exactly as it did before angles existed.
#[test]
fn an_unrotated_nodes_bounds_are_its_rect() {
    let n = node(3.0, 7.0);
    assert_eq!(n.bounds(), [3.0, 7.0, 13.0, 17.0]);
}

/// A rotated node's cull bounds are the AABB of its rotated corners.
///
/// The regression this guards: a tall thin bar standing just off the
/// view's right edge swings into view when it turns flat, and a cull that
/// still used the unrotated rect would drop it while it is plainly
/// visible.
#[test]
fn a_rotated_node_near_the_viewport_edge_is_not_dropped() {
    let bar = Node {
        // Centred at (110, 50): 4 wide, 40 tall, wholly right of the
        // 100-wide view while unrotated.
        rect: [108.0, 30.0, 4.0, 40.0],
        ..node(0.0, 0.0)
    };
    let mut flat = Scene::new();
    flat.push(bar);
    assert!(
        flat.visible_instances(&View::default(), AT).is_empty(),
        "unrotated, the bar is past the right edge",
    );

    let mut turned = Scene::new();
    turned.push(Node {
        angle: core::f32::consts::FRAC_PI_2,
        ..bar
    });
    assert_eq!(
        turned.visible_instances(&View::default(), AT).len(),
        1,
        "a quarter turn swings its ends into the view",
    );
}

/// A layer blur spills past the box by three sigma, and the cull must keep
/// a node whose falloff is on screen while its box is not.
#[test]
fn a_blurred_node_just_off_screen_is_not_dropped() {
    let shifted = Node {
        rect: [104.0, 10.0, 10.0, 10.0],
        ..node(0.0, 0.0)
    };
    let mut sharp = Scene::new();
    sharp.push(shifted);
    assert!(
        sharp.visible_instances(&View::default(), AT).is_empty(),
        "sharp, the node is past the right edge",
    );
    let mut soft = Scene::new();
    soft.push(Node {
        blur: Some(4.0),
        ..shifted
    });
    assert_eq!(
        soft.visible_instances(&View::default(), AT).len(),
        1,
        "its 12px falloff reaches into the view",
    );
}

/// The draw list carries a job per blurred node, indexing the *culled*
/// list, backdrop before layer, with sharp nodes emitting none.
#[test]
fn blur_jobs_index_the_culled_instances() {
    let mut scene = Scene::new();
    scene.push(node(-500.0, 0.0)); // culled away
    scene.push(node(0.0, 0.0));
    scene.push(Node {
        blur: Some(2.0),
        backdrop_blur: Some(3.0),
        ..node(20.0, 0.0)
    });
    let list = scene.visible_draw_list(&View::default(), AT);
    assert_eq!(list.instances.len(), 2, "the far node is culled");
    assert_eq!(list.blurs.len(), 2);
    assert!(list.blurs[0].backdrop, "backdrop composites first");
    assert!(!list.blurs[1].backdrop);
    assert_eq!(list.blurs[0].at, 1, "jobs index the culled list");
    assert_eq!(list.blurs[1].at, 1);
    assert_eq!(list.blurs[0].sigma, 3.0);
    assert_eq!(list.blurs[1].sigma, 2.0);

    let sharp = scene_of_sharp();
    assert!(
        sharp.draw_list().blurs.is_empty(),
        "a scene without blurs carries no jobs and pays nothing",
    );
}

fn scene_of_sharp() -> Scene {
    let mut scene = Scene::new();
    scene.push(node(0.0, 0.0));
    scene.push(node(20.0, 0.0));
    scene
}

/// The job cap is a documented degradation: nodes past it paint sharp
/// rather than allocating without bound.
#[test]
fn blur_jobs_cap_at_the_documented_limit() {
    let mut scene = Scene::new();
    for i in 0..(crate::blur::MAX_JOBS + 4) {
        scene.push(Node {
            blur: Some(2.0),
            ..node(i as f32 * 2.0, 0.0)
        });
    }
    let list = scene.draw_list();
    assert_eq!(list.blurs.len(), crate::blur::MAX_JOBS);
}

/// The shadow words ride rows 6 to 10 of the paint record, and a node
/// with no shadow leaves them zero: byte-identical paint words are what
/// keeps every existing scene drawing exactly what it drew.
#[test]
fn shadow_words_ride_rows_six_to_ten() {
    let plain = node(0.0, 0.0).paint_rec();
    for (row, words) in plain.words.iter().enumerate().skip(6) {
        assert_eq!(*words, [0.0; 4], "row {row} must stay zero");
    }
    let quad = Node {
        shadow: Shadow::Quad {
            sigma: 2.0,
            pad: 6.0,
        },
        ..node(0.0, 0.0)
    };
    assert_eq!(quad.paint_rec().words[6], [1.0, 2.0, 6.0, 0.0]);
    let inner = Node {
        shadow: Shadow::Inner([
            InnerShadow {
                offset: [1.0, 2.0],
                sigma: 3.0,
                spread: 4.0,
                colour: [0.1, 0.2, 0.3, 0.4],
            },
            InnerShadow::NONE,
        ]),
        ..node(0.0, 0.0)
    };
    let rec = inner.paint_rec();
    assert_eq!(rec.words[7], [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(rec.words[8], [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(rec.words[9], [0.0; 4], "one layer leaves the second zero");
    assert_eq!(rec.words[10], [0.0; 4]);
}

#[test]
fn an_empty_scene_emits_nothing() {
    let scene = Scene::new();
    assert!(scene.is_empty());
    assert!(scene.visible_instances(&View::default(), AT).is_empty());
    let list = scene.draw_list();
    assert!(list.instances.is_empty() && list.runs.is_empty());
}

/// The common case must stay one draw call: a scene with no `mix-blend-*`
/// in it is one run, exactly as it drew before blends existed.
#[test]
fn an_all_normal_scene_is_one_run() {
    let mut scene = Scene::new();
    for i in 0..5 {
        scene.push(node(i as f32 * 12.0, 0.0));
    }
    let list = scene.draw_list();
    assert_eq!(list.instances.len(), 5);
    assert_eq!(
        list.runs,
        [Run {
            blend: Blend::Normal,
            start: 0,
            count: 5,
        }],
        "no blend in the scene means no extra draw calls"
    );
}

/// Runs split where the blend changes and nowhere else, **in document
/// order**: a sort by blend would be fewer pipeline switches and the wrong
/// picture, because paint order is document order.
#[test]
fn alternating_blends_split_into_ordered_runs() {
    let blends = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Multiply,
        Blend::Screen,
        Blend::Normal,
        Blend::Plus,
    ];
    let mut scene = Scene::new();
    for (i, blend) in blends.into_iter().enumerate() {
        scene.push(Node {
            blend,
            ..node(i as f32 * 12.0, 0.0)
        });
    }
    let list = scene.draw_list();
    assert_eq!(list.instances.len(), 6, "every node is still drawn");
    assert_eq!(
        list.runs,
        [
            Run {
                blend: Blend::Normal,
                start: 0,
                count: 1,
            },
            Run {
                blend: Blend::Multiply,
                start: 1,
                count: 2,
            },
            Run {
                blend: Blend::Screen,
                start: 3,
                count: 1,
            },
            Run {
                blend: Blend::Normal,
                start: 4,
                count: 1,
            },
            Run {
                blend: Blend::Plus,
                start: 5,
                count: 1,
            },
        ],
    );
    // The runs tile the instance list with no gap and no overlap, so a
    // draw that walks them draws everything exactly once.
    let mut next = 0;
    for run in &list.runs {
        assert_eq!(run.start, next);
        next += run.count;
    }
    assert_eq!(next as usize, list.instances.len());
    // And the instances kept document order: the x positions ascend.
    for (i, instance) in list.instances.iter().enumerate() {
        assert_eq!(instance.rect[0], i as f32 * 12.0);
    }
}

/// Culling a run's middle out must not fuse what is left into a wrong run:
/// the visible list is rebuilt from the visible nodes alone.
#[test]
fn the_visible_list_splits_runs_over_what_survives_the_cull() {
    let mut scene = Scene::new();
    scene.push(Node {
        blend: Blend::Multiply,
        ..node(0.0, 0.0)
    });
    // Offscreen, so the two multiply nodes around it become one run.
    scene.push(Node {
        blend: Blend::Screen,
        ..node(500.0, 500.0)
    });
    scene.push(Node {
        blend: Blend::Multiply,
        ..node(50.0, 50.0)
    });
    let list = scene.visible_draw_list(&View::default(), AT);
    assert_eq!(list.instances.len(), 2);
    assert_eq!(
        list.runs,
        [Run {
            blend: Blend::Multiply,
            start: 0,
            count: 2,
        }],
        "the culled screen node must not leave a seam in the runs"
    );
}

#[cfg(test)]
mod glyph_tests {
    use super::*;

    fn glyph_node() -> Node {
        Node {
            rect: [10.0, 20.0, 8.0, 12.0],
            radii: [0.0; 4],
            angle: 0.0,
            fill: [0.1, 0.1, 0.1, 1.0],
            gradient: None,
            border_widths: [0.0; 4],
            border: [0.0; 4],
            clip: None,
            glyph: Some([0.25, 0.5, 0.3, 0.6]),
            blend: Blend::Normal,
            shadow: Shadow::None,
            blur: None,
            backdrop_blur: None,
            stroke_style: crate::dash::StrokeStyle::Solid,
            image: None,
            flip: [false; 2],
            shader: None,
            photo_grade: None,
        }
    }

    /// A glyph node carries the atlas rect and the glyph kind.
    ///
    /// **The kind is how the shader tells them apart**, and it comes from
    /// `rune_paint`'s constants rather than a number written here: a change on
    /// Rune's side should be a compile error, not glyphs quietly rendering as
    /// rectangles.
    #[test]
    fn a_glyph_instance_carries_its_atlas_rect_and_kind() {
        let i = glyph_node().instance();
        assert_eq!(i.uv, [0.25, 0.5, 0.3, 0.6], "the atlas rect rides in uv");
        assert_eq!(i.params[1], rune_paint::KIND_GLYPH, "and the kind says so");
    }

    /// A plain node is still a rect, and its uv stays zero.
    #[test]
    fn a_rect_instance_is_unchanged() {
        let i = Node {
            clip: None,
            glyph: None,
            ..glyph_node()
        }
        .instance();
        assert_eq!(i.uv, [0.0; 4]);
        assert_eq!(i.params[1], rune_paint::KIND_RECT);
    }

    /// The two kinds are actually different, which is the whole premise.
    #[test]
    fn the_two_kinds_differ() {
        assert_ne!(rune_paint::KIND_RECT, rune_paint::KIND_GLYPH);
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use crate::images::{Fit, ImageFill, ImageKey, KIND_IMAGE};

    fn image_fill() -> ImageFill {
        ImageFill {
            key: ImageKey::of("logo.png"),
            fit: Fit::Contain,
            position: [0.5, 1.0],
            tile: false,
            opacity: 1.0,
        }
    }

    /// Rows 2 to 5 are shared between the two background-image kinds, so a
    /// node carrying both must write only the image: handing the image's
    /// fit words to the gradient reader would draw garbage stops.
    #[test]
    fn an_image_wins_over_a_gradient_in_the_record() {
        let rec = Node {
            image: Some(image_fill()),
            gradient: Some(crate::gradient::Gradient {
                kind: crate::gradient::Kind::Radial,
                stops: [[1.0; 4]; 3],
                positions: [0.0, 1.0, 0.0],
                count: 2,
                blend: crate::gradient::LayerBlend::Normal,
                opacity: 1.0,
            }),
            ..node(0.0, 0.0)
        }
        .paint_rec();
        assert_eq!(rec.words[1][0], KIND_IMAGE);
        assert_eq!(rec.words[3], [1.0, 0.5, 1.0, 0.0], "fit words, not stops");
        assert_eq!(rec.words[5], [0.0; 4], "no stop count leaks through");
    }

    /// A node with neither writes the zero record it always wrote: scenes
    /// without images stay byte-identical.
    #[test]
    fn no_image_writes_nothing() {
        let rec = node(0.0, 0.0).paint_rec();
        assert_eq!(rec.words[1], [0.0; 4]);
        assert_eq!(rec.words[2], [0.0; 4]);
    }

    /// The flip bits ride params[3]: x is bit 1, y is bit 2, and the
    /// unflipped node writes the zero that word has always been.
    #[test]
    fn flips_encode_in_params_3() {
        let base = node(0.0, 0.0);
        assert_eq!(base.instance().params[3], 0.0);
        for (flip, want) in [
            ([true, false], 1.0),
            ([false, true], 2.0),
            ([true, true], 3.0),
        ] {
            let i = Node { flip, ..base }.instance();
            assert_eq!(i.params[3], want, "{flip:?}");
        }
    }

    /// A flip is pure fragment geometry: the quad's rect, angle and bounds
    /// do not move, which is what keeps it free.
    #[test]
    fn a_flip_moves_no_geometry() {
        let base = node(3.0, 4.0);
        let flipped = Node {
            flip: [true, true],
            ..base
        };
        assert_eq!(base.instance().rect, flipped.instance().rect);
        assert_eq!(base.bounds(), flipped.bounds());
    }

    /// The image refs index the emitted list, culled or not, exactly like
    /// the blur jobs: a ref into pre-cull positions would patch the wrong
    /// row once anything offscreen was dropped.
    #[test]
    fn image_refs_index_the_culled_list() {
        let mut scene = Scene::new();
        scene.push(node(-500.0, -500.0)); // culled
        scene.push(node(10.0, 10.0));
        scene.push(Node {
            image: Some(image_fill()),
            ..node(20.0, 20.0)
        });
        let list = scene.visible_draw_list(&View::default(), AT);
        assert_eq!(list.instances.len(), 2, "the offscreen node is culled");
        assert_eq!(list.images.len(), 1);
        assert_eq!(list.images[0].at, 1, "the ref follows the culled index");
        assert_eq!(list.images[0].key, ImageKey::of("logo.png"));
        let full = scene.draw_list();
        assert_eq!(full.images[0].at, 2, "unculled, the same node is third");
    }
}

#[cfg(test)]
mod creative_tests {
    use super::*;
    use crate::images::{Fit, ImageFill, ImageKey, KIND_IMAGE};

    #[test]
    fn extra_rec_layout_is_256_bytes() {
        assert_eq!(core::mem::size_of::<ExtraRec>(), 256);
    }

    #[test]
    fn ordinary_scenes_leave_extras_empty() {
        let mut scene = Scene::new();
        scene.push(node(0.0, 0.0));
        scene.push(Node {
            image: Some(ImageFill {
                key: ImageKey::of("plain.png"),
                fit: Fit::Cover,
                position: [0.5, 0.5],
                tile: false,
                opacity: 1.0,
            }),
            ..node(20.0, 0.0)
        });
        let list = scene.draw_list();
        assert!(list.extras.is_empty());
        assert_eq!(list.paint[0].words[11][1], 0.0);
        assert_eq!(list.paint[1].words[11][1], 0.0);
    }

    #[test]
    fn shader_fill_packs_extra_rec_with_kind_5_and_preset_id() {
        let spec = shaders::ShaderSpec::from_preset("mesh_gradient").expect("mesh_gradient");
        let params = spec.pack_uniforms();
        let preset_id = spec.preset_gpu_id();
        assert_eq!(preset_id, 1);

        let mut scene = Scene::new();
        scene.push(node(0.0, 0.0));
        scene.push(Node {
            shader: Some(ShaderFill { preset_id, params }),
            ..node(20.0, 0.0)
        });

        let list = scene.draw_list();
        assert_eq!(list.extras.len(), 1);
        assert_eq!(list.extras[0].words, params);
        assert_eq!(list.paint[0].words[11][1], 0.0);
        assert_eq!(list.paint[1].words[1][0], KIND_SHADER);
        assert_eq!(list.paint[1].words[1][2], 1.0, "shader group opacity");
        assert_eq!(list.paint[1].words[11][1], 1.0, "1-based extra_index");
        assert_eq!(list.paint[1].words[11][2], 1.0, "mesh_gradient preset id");
    }

    #[test]
    fn photo_grade_packs_into_extras_alongside_image_fill() {
        let noir = (photo::find_preset("noir_bw").expect("noir_bw").grade)();
        let packed = noir.pack_uniforms();

        let mut scene = Scene::new();
        scene.push(Node {
            image: Some(ImageFill {
                key: ImageKey::of("photo.png"),
                fit: Fit::Cover,
                position: [0.5, 0.5],
                tile: false,
                opacity: 1.0,
            }),
            photo_grade: Some(packed),
            ..node(10.0, 10.0)
        });

        let list = scene.draw_list();
        assert_eq!(list.images.len(), 1);
        assert_eq!(list.extras.len(), 1);
        assert_eq!(list.paint[0].words[1][0], KIND_IMAGE);
        assert_eq!(list.paint[0].words[11][1], 1.0, "1-based extra_index");
        assert_eq!(list.extras[0].words[..12], packed);
        assert_eq!(list.extras[0].words[12..16], [[0.0; 4]; 4]);
    }

    #[test]
    fn shader_and_photo_grade_share_sparse_extras_in_document_order() {
        let spec = shaders::ShaderSpec::from_preset("aurora").expect("aurora");
        let noir = (photo::find_preset("noir_bw").expect("noir_bw").grade)();
        let mut scene = Scene::new();
        scene.push(Node {
            shader: Some(ShaderFill {
                preset_id: spec.preset_gpu_id(),
                params: spec.pack_uniforms(),
            }),
            ..node(0.0, 0.0)
        });
        scene.push(node(10.0, 0.0));
        scene.push(Node {
            image: Some(ImageFill {
                key: ImageKey::of("graded.png"),
                fit: Fit::Fill,
                position: [0.5, 0.5],
                tile: false,
                opacity: 1.0,
            }),
            photo_grade: Some(noir.pack_uniforms()),
            ..node(20.0, 0.0)
        });

        let list = scene.draw_list();
        assert_eq!(list.extras.len(), 2);
        assert_eq!(list.paint[0].words[1][0], KIND_SHADER);
        assert_eq!(list.paint[0].words[11][1], 1.0);
        assert_eq!(list.paint[0].words[11][2], spec.preset_gpu_id() as f32);
        assert_eq!(list.paint[1].words[11][1], 0.0);
        assert_eq!(list.paint[2].words[1][0], KIND_IMAGE);
        assert_eq!(list.paint[2].words[11][1], 2.0);
    }

    #[test]
    fn shader_preset_id_zero_does_not_emit_extra_rec() {
        let mut scene = Scene::new();
        scene.push(Node {
            shader: Some(ShaderFill {
                preset_id: 0,
                params: [[0.0; 4]; 16],
            }),
            ..node(0.0, 0.0)
        });
        let list = scene.draw_list();
        assert!(list.extras.is_empty());
        assert_eq!(list.paint[0].words[1][0], 0.0);
        assert_eq!(list.paint[0].words[11][1], 0.0);
    }
}
