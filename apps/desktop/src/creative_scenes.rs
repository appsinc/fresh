//! Dual-theme live capture scenes for Wave 1 unified creative modes:
//! Shaders Mode, Photo Mode, and Code Mode.

use crate::State;
use crate::creative_state::EditorMode;
use crate::scenes::scene_live;

/// Pick the seeded document's prominent hero card (`Order summary`), falling
/// back to the top-level artboard frame.
fn pick_hero_node(s: &State) -> Option<crdt::NodeId> {
    let page = s.active_page()?;
    let frame = s.doc.editor.children(page).first().copied()?;
    let children = s.doc.editor.children(frame);
    children.get(1).copied().or(Some(frame))
}

/// Generate a deterministic 256x160 sunset-over-ocean RGBA8 landscape photo
/// with rich shadow, midtone, and highlight distribution across RGB channels.
pub(crate) fn synthetic_sunset_photo() -> (u32, u32, Vec<u8>) {
    let (w, h) = (256u32, 160u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    let horizon = 0.56_f32;

    for y in 0..h {
        let v = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let (mut r, mut g, mut b) = if v < horizon {
                // Warm twilight sky: deep violet-indigo zenith to coral-gold horizon.
                let t = (v / horizon).clamp(0.0, 1.0);
                let r = 0.08 + 0.88 * t.powf(1.3);
                let g = 0.10 + 0.44 * t.powf(1.7) + 0.14 * (1.0 - (u - 0.5).abs() * 2.0).max(0.0);
                let b = 0.28 + 0.34 * (1.0 - t) * (0.6 + 0.4 * (1.0 - u));
                // Glowing sun disc centered near the horizon.
                let dx = (u - 0.52) * (w as f32 / h as f32);
                let dy = v - (horizon - 0.11);
                let dist = (dx * dx + dy * dy).sqrt();
                let glow = (1.0 - (dist / 0.36).clamp(0.0, 1.0)).powi(2);
                let disc = if dist < 0.09 { 1.0 } else { 0.0 };
                (
                    (r + glow * 0.45 + disc * 0.5).min(1.0),
                    (g + glow * 0.32 + disc * 0.42).min(1.0),
                    (b + glow * 0.08 + disc * 0.22).min(1.0),
                )
            } else {
                // Deep ocean below horizon with warm shimmering sun reflection.
                let t = ((v - horizon) / (1.0 - horizon)).clamp(0.0, 1.0);
                let wave = ((u * 26.0 + t * 14.0).sin() * 0.5 + 0.5) * 0.06;
                let refl_width = 0.05 + t * 0.22;
                let refl = (1.0 - ((u - 0.52).abs() / refl_width).clamp(0.0, 1.0)).powi(2)
                    * (0.65 + 0.35 * (v * 95.0).sin().abs());
                let r = 0.04 + 0.08 * (1.0 - t) + refl * 0.82 + wave;
                let g = 0.11 + 0.16 * (1.0 - t) + refl * 0.46 + wave * 0.7;
                let b = 0.22 + 0.26 * (1.0 - t * 0.6) + refl * 0.18 + wave;
                (r.min(1.0), g.min(1.0), b.min(1.0))
            };

            // Subtle dark headland silhouette along left horizon for rich shadows.
            let ridge = horizon - 0.045 * ((1.0 - u * 2.4).max(0.0)).powi(2);
            if v >= ridge && v <= horizon + 0.015 && u < 0.42 {
                r *= 0.14;
                g *= 0.14;
                b *= 0.18;
            }

            pixels.push((r.clamp(0.0, 1.0) * 255.0).round() as u8);
            pixels.push((g.clamp(0.0, 1.0) * 255.0).round() as u8);
            pixels.push((b.clamp(0.0, 1.0) * 255.0).round() as u8);
            pixels.push(255);
        }
    }
    (w, h, pixels)
}

/// Live Shaders Mode: hero card filled with the `aurora` GPU shader and the
/// 12-preset + dynamic parameter Shaders inspector open.
pub(crate) fn scene_mode_shaders(s: &mut State) {
    scene_live(s);
    if let Some(hero) = pick_hero_node(s) {
        s.doc.editor.selection_mut().select(hero);
        s.apply_shader_preset("aurora");
    }
    s.set_editor_mode(EditorMode::Shaders);
}

/// Live Photo Mode: synthetic landscape photo attached to a hero card with
/// `portra_400` grading, 50% before/after split comparator, and live histogram.
pub(crate) fn scene_mode_photo(s: &mut State) {
    scene_live(s);
    let (w, h, pixels) = synthetic_sunset_photo();
    s.assets
        .insert_decoded("demo-photo.png".to_owned(), w, h, pixels);

    if let Some(page) = s.active_page()
        && let Some(frame) = s.doc.editor.children(page).first().copied()
        && let Ok(applied) = s.doc.run(client::Command::Insert {
            parent: frame,
            place: client::Place::First,
            props: vec![
                (client::tree::NAME.to_owned(), "Sunset Horizon".to_owned()),
                (client::tree::TAG.to_owned(), "div".to_owned()),
                (
                    client::layout::CLASS.to_owned(),
                    "w-full h-[220px] rounded-xl bg-[url(assets/demo-photo.png)] bg-cover"
                        .to_owned(),
                ),
            ],
        })
    {
        s.agent.record(&applied.ops);
        if let Some(photo_node) = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        }) {
            s.doc.editor.selection_mut().select(photo_node);
            s.apply_photo_preset("portra_400");
            s.toggle_photo_before_after();
        }
    }
    s.set_editor_mode(EditorMode::Photo);
}

/// Live Code Mode: hero card selected with SwiftUI target active, showing
/// Box Model metrics and generated SwiftUI source.
pub(crate) fn scene_mode_code(s: &mut State) {
    scene_live(s);
    if let Some(hero) = pick_hero_node(s) {
        s.doc.editor.selection_mut().select(hero);
    }
    s.set_code_target(codegen::CodeTarget::SwiftUI);
    s.set_editor_mode(EditorMode::Code);
}
