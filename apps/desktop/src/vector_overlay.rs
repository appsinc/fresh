//! GPU tessellation bridge for vector path nodes and Bezier handle overlay
//! rendering in Vector Mode.

use canvas::{MeshDraw, Scene, ShaderFill};
use client::Editor;
use crdt::NodeId;
use vector::{VectorPath, Vertex};

use crate::creative_state::EditorMode;
use crate::document_scene::INSET;

/// Accent blue for active Bezier anchors and outlines.
const ACCENT_BLUE: [f32; 4] = [0.145, 0.388, 0.922, 1.0];
/// Crisp white fill for inactive anchors and handle circles.
const HANDLE_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// Subtle slate-blue for Bezier tangent arms.
const ARM_INK: [f32; 4] = [0.46, 0.62, 0.96, 0.85];
/// Default stroke ink for open vector paths when no CSS border color is set.
const DEFAULT_STROKE_INK: [f32; 4] = [0.92, 0.94, 0.98, 1.0];

/// Tessellate `path`'s fill and optional stroke into GPU `MeshDraw`s on `scene`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_vector_meshes(
    scene: &mut Scene,
    editor: &Editor,
    node: NodeId,
    path: &VectorPath,
    origin: [f32; 2],
    fill: [f32; 4],
    alpha: f32,
    shader: Option<ShaderFill>,
    css_stroke: Option<([f32; 4], [f32; 4])>,
    clip: Option<[f32; 4]>,
) {
    let mesh_fill = if shader.is_some() {
        fill
    } else {
        [fill[0], fill[1], fill[2], fill[3] * alpha]
    };

    if shader.is_some() || mesh_fill[3] > 0.001 {
        let fill_mesh = vector::tessellate_fill(path, vector::DEFAULT_TOLERANCE);
        if !fill_mesh.vertices.is_empty() && fill_mesh.indices.len() >= 3 {
            scene.push_mesh(MeshDraw {
                origin,
                vertices: fill_mesh.vertices,
                indices: fill_mesh.indices,
                fill: mesh_fill,
                shader,
                clip,
            });
        }
    }

    let has_explicit_stroke = editor
        .document()
        .get(node, vector::STROKE_PROP_KEY)
        .is_some_and(|raw| !doc::jsx::unquote(raw).trim().is_empty());
    let has_open_subpath = path.subpaths.iter().any(|sp| !sp.closed);
    let css_width = css_stroke.map_or(0.0, |(_, w)| w[0].max(w[1]).max(w[2]).max(w[3]));

    if has_explicit_stroke || css_width > 0.0 || has_open_subpath {
        let mut style = client::vector_motion::read_stroke_style(editor, node);
        if !has_explicit_stroke && css_width > 0.0 {
            style.width = css_width;
        }
        if style.width > 0.0 {
            let stroke_mesh = vector::tessellate_stroke(path, &style, vector::DEFAULT_TOLERANCE);
            if !stroke_mesh.vertices.is_empty() && stroke_mesh.indices.len() >= 3 {
                let stroke_color = if let Some((c, _)) = css_stroke {
                    [c[0], c[1], c[2], c[3] * alpha]
                } else if has_open_subpath && shader.is_none() && fill[3] > 0.01 {
                    [fill[0], fill[1], fill[2], fill[3] * alpha]
                } else {
                    [
                        DEFAULT_STROKE_INK[0],
                        DEFAULT_STROKE_INK[1],
                        DEFAULT_STROKE_INK[2],
                        DEFAULT_STROKE_INK[3] * alpha,
                    ]
                };
                scene.push_mesh(MeshDraw {
                    origin,
                    vertices: stroke_mesh.vertices,
                    indices: stroke_mesh.indices,
                    fill: stroke_color,
                    shader: None,
                    clip,
                });
            }
        }
    }
}

/// Draw crisp Bezier handle arms, handle circles, and anchor squares on top of
/// the selected vector node when Vector Mode is active.
pub(crate) fn draw(scene: &mut Scene, s: &crate::State, rects: &[client::layout::Rect], zoom: f32) {
    if s.creative.mode != EditorMode::Vector {
        return;
    }
    let Some(node) = s.doc.editor.selection().key() else {
        return;
    };
    let Some(path) = client::vector_motion::read_path(&s.doc.editor, node) else {
        return;
    };
    let Some(rect) = rects.iter().find(|r| r.node == node) else {
        return;
    };
    let origin = [rect.x + INSET, rect.y + INSET];
    let active = s.resolved_active_anchor(&path);
    let hair = 1.25 / zoom;
    let anchor_half = 4.0 / zoom;
    let anchor_inner = 2.6 / zoom;
    let handle_r = 3.0 / zoom;
    let handle_inner = 1.8 / zoom;

    // 1. Tangent handle arms and handle circles.
    for sp in &path.subpaths {
        for anchor in &sp.anchors {
            let p = [origin[0] + anchor.pos[0], origin[1] + anchor.pos[1]];
            for handle in [anchor.abs_handle_in(), anchor.abs_handle_out()]
                .into_iter()
                .flatten()
            {
                let h = [origin[0] + handle[0], origin[1] + handle[1]];
                push_segment_mesh(scene, p, h, hair, ARM_INK);
                push_circle_mesh(scene, h, handle_r, ACCENT_BLUE);
                push_circle_mesh(scene, h, handle_inner, HANDLE_WHITE);
            }
        }
    }

    // 2. Anchor squares on top of arms, active anchor highlighted in accent blue.
    for (si, sp) in path.subpaths.iter().enumerate() {
        for (ai, anchor) in sp.anchors.iter().enumerate() {
            let p = [origin[0] + anchor.pos[0], origin[1] + anchor.pos[1]];
            let is_active = active == Some((si, ai));
            let outer = if is_active {
                anchor_half * 1.25
            } else {
                anchor_half
            };
            push_square_mesh(scene, p, outer, ACCENT_BLUE);
            if !is_active {
                push_square_mesh(scene, p, anchor_inner, HANDLE_WHITE);
            }
        }
    }
}

fn push_segment_mesh(scene: &mut Scene, a: [f32; 2], b: [f32; 2], thickness: f32, fill: [f32; 4]) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-4 {
        return;
    }
    let nx = -dy / len * (thickness * 0.5);
    let ny = dx / len * (thickness * 0.5);
    let vertices = vec![
        Vertex {
            pos: [a[0] + nx, a[1] + ny],
            uv: [0.0, 0.0],
        },
        Vertex {
            pos: [b[0] + nx, b[1] + ny],
            uv: [1.0, 0.0],
        },
        Vertex {
            pos: [b[0] - nx, b[1] - ny],
            uv: [1.0, 1.0],
        },
        Vertex {
            pos: [a[0] - nx, a[1] - ny],
            uv: [0.0, 1.0],
        },
    ];
    scene.push_mesh(MeshDraw {
        origin: [0.0, 0.0],
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3],
        fill,
        shader: None,
        clip: None,
    });
}

fn push_square_mesh(scene: &mut Scene, center: [f32; 2], half: f32, fill: [f32; 4]) {
    let [cx, cy] = center;
    let vertices = vec![
        Vertex {
            pos: [cx - half, cy - half],
            uv: [0.0, 0.0],
        },
        Vertex {
            pos: [cx + half, cy - half],
            uv: [1.0, 0.0],
        },
        Vertex {
            pos: [cx + half, cy + half],
            uv: [1.0, 1.0],
        },
        Vertex {
            pos: [cx - half, cy + half],
            uv: [0.0, 1.0],
        },
    ];
    scene.push_mesh(MeshDraw {
        origin: [0.0, 0.0],
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3],
        fill,
        shader: None,
        clip: None,
    });
}

fn push_circle_mesh(scene: &mut Scene, center: [f32; 2], radius: f32, fill: [f32; 4]) {
    const SEGMENTS: usize = 10;
    let [cx, cy] = center;
    let mut vertices = Vec::with_capacity(SEGMENTS + 1);
    let mut indices = Vec::with_capacity(SEGMENTS * 3);
    vertices.push(Vertex {
        pos: [cx, cy],
        uv: [0.5, 0.5],
    });
    for i in 0..SEGMENTS {
        let angle = (i as f32 / SEGMENTS as f32) * core::f32::consts::TAU;
        vertices.push(Vertex {
            pos: [cx + radius * angle.cos(), cy + radius * angle.sin()],
            uv: [0.5 + 0.5 * angle.cos(), 0.5 + 0.5 * angle.sin()],
        });
    }
    for i in 0..SEGMENTS {
        let next = if i + 1 == SEGMENTS { 1 } else { i + 2 };
        indices.push(0);
        indices.push((i + 1) as u32);
        indices.push(next as u32);
    }
    scene.push_mesh(MeshDraw {
        origin: [0.0, 0.0],
        vertices,
        indices,
        fill,
        shader: None,
        clip: None,
    });
}
