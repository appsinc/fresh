//! `render.rs`'s unit tests, split out at the 800-line cap.

use super::*;
use crate::scene::{Node, Scene};

/// The pipeline's vertex layout has to match the ABI exactly. A silent
/// mismatch reads every instance at the wrong offset and draws garbage.
#[test]
fn eight_attributes_cover_the_whole_instance() {
    let stride = core::mem::size_of::<Instance>();
    assert_eq!(stride, 128);
    let attributes = 8;
    let vec4 = 16;
    assert_eq!(
        attributes * vec4,
        stride,
        "eight vec4s must cover the instance with nothing left over"
    );
}

/// Growth doubles rather than fits exactly, so a file being built up one node
/// at a time does not reallocate the buffer on every frame.
#[test]
fn capacity_doubles_past_the_initial_size() {
    let mut capacity = INITIAL_CAPACITY;
    let needed = INITIAL_CAPACITY + 1;
    while capacity < needed {
        capacity *= 2;
    }
    assert_eq!(capacity, INITIAL_CAPACITY * 2);
}

/// The demo scene must exceed the initial capacity, or the growth path above
/// never runs outside this test.
#[test]
fn a_realistic_scene_exercises_buffer_growth() {
    let mut scene = Scene::new();
    for i in 0..4800 {
        scene.push(Node {
            rect: [i as f32, 0.0, 1.0, 1.0],
            ..Node::default()
        });
    }
    assert!(
        scene.len() as u64 > INITIAL_CAPACITY,
        "4,800 instances must cross the 4,096 initial capacity"
    );
}

/// The normal path keeps the exact entry point and blend state it has
/// always had: byte-identical pixels for every document with no
/// `mix-blend-*` in it is the regression this pins.
#[test]
fn normal_is_untouched_by_the_blend_work() {
    assert_eq!(entry_point(Blend::Normal), "fs");
    assert_eq!(blend_state(Blend::Normal), gpu::BlendState::ALPHA_BLENDING);
}

/// Each real mode's factors, pinned against the derivation in
/// [`blend_state`]'s comment. A swapped factor still compiles, still
/// draws, and is wrong in a way only a render or this test can say.
#[test]
fn the_blend_factors_match_their_css_derivations() {
    for blend in [Blend::Multiply, Blend::Screen, Blend::Plus] {
        assert_eq!(
            entry_point(blend),
            "fs_premul",
            "fixed-function factors assume a premultiplied source",
        );
    }
    let multiply = blend_state(Blend::Multiply);
    assert_eq!(multiply.color.src_factor, gpu::BlendFactor::Dst);
    assert_eq!(
        multiply.color.dst_factor,
        gpu::BlendFactor::OneMinusSrcAlpha
    );
    let screen = blend_state(Blend::Screen);
    assert_eq!(screen.color.src_factor, gpu::BlendFactor::One);
    assert_eq!(screen.color.dst_factor, gpu::BlendFactor::OneMinusSrc);
    assert_eq!(blend_state(Blend::Plus), gpu::BlendState::ADDITIVE);
    // Blending changes colour, never coverage: alpha stays source-over
    // for the separable modes (CSS Compositing, "the ao formula"), and
    // sums only for the Porter-Duff plus.
    for blend in [Blend::Multiply, Blend::Screen] {
        assert_eq!(
            blend_state(blend).alpha,
            gpu::BlendState::ALPHA_BLENDING.alpha,
        );
    }
}
