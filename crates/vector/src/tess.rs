//! Adaptive cubic Bezier flattener, per-vertex corner rounding, hole-bridging
//! polygon normalizer, and ear-clipping triangle mesh tessellator.

use std::f32::consts::PI;

use crate::path::{Anchor, FillRule, HandleMode, Subpath, VectorPath};

/// Default geometric flattening tolerance in canvas units.
pub const DEFAULT_TOLERANCE: f32 = 0.5;

const MAX_SUBDIV_DEPTH: u32 = 14;

/// A 2D GPU mesh vertex with normalized `uv` coordinates across path bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
}

/// Indexed triangle mesh ready for GPU upload.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub bounds: [f32; 4],
}

impl Mesh {
    /// Total unsigned surface area of all triangles in the mesh.
    pub fn area(&self) -> f32 {
        let mut total = 0.0_f64;
        for tri in self.indices.as_chunks::<3>().0 {
            let Some(a) = self.vertices.get(tri[0] as usize) else {
                continue;
            };
            let Some(b) = self.vertices.get(tri[1] as usize) else {
                continue;
            };
            let Some(c) = self.vertices.get(tri[2] as usize) else {
                continue;
            };
            let ax = f64::from(a.pos[0]);
            let ay = f64::from(a.pos[1]);
            let bx = f64::from(b.pos[0]);
            let by = f64::from(b.pos[1]);
            let cx = f64::from(c.pos[0]);
            let cy = f64::from(c.pos[1]);
            total += ((bx - ax) * (cy - ay) - (by - ay) * (cx - ax)).abs() * 0.5;
        }
        total as f32
    }
}

/// Flatten a [`Subpath`] into a polyline using adaptive De Casteljau subdivision
/// after expanding any per-vertex `corner_radius` on sharp corners.
pub fn flatten_subpath(subpath: &Subpath, tolerance: f32) -> Vec<[f32; 2]> {
    let expanded = expand_corner_radii(subpath);
    let n = expanded.anchors.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![expanded.anchors[0].pos];
    }

    let tol = tolerance.max(1e-3);
    let mut pts = Vec::with_capacity(n * 4);
    pts.push(expanded.anchors[0].pos);

    let seg_count = if expanded.closed { n } else { n - 1 };
    for i in 0..seg_count {
        let a = &expanded.anchors[i];
        let b = &expanded.anchors[(i + 1) % n];
        if a.handle_out.is_none() && b.handle_in.is_none() {
            push_dedup(&mut pts, b.pos);
        } else {
            let p0 = a.pos;
            let p1 = a.abs_handle_out().unwrap_or(p0);
            let p2 = b.abs_handle_in().unwrap_or(b.pos);
            let p3 = b.pos;
            flatten_cubic_rec(p0, p1, p2, p3, tol * tol * 16.0, 0, &mut pts);
        }
    }

    if expanded.closed && pts.len() > 1 {
        let first = pts[0];
        while pts.len() > 1 && dist_sq(pts[pts.len() - 1], first) < 1e-10 {
            pts.pop();
        }
    }
    pts
}

/// Tessellate the filled interior of a [`VectorPath`] into a triangle [`Mesh`].
///
/// Handles convex and concave polygons, CW/CCW windings, multi-subpath contours,
/// and holes nested inside outer shells. Never panics on degenerate paths.
pub fn tessellate_fill(path: &VectorPath, tolerance: f32) -> Mesh {
    let tol = if tolerance.is_finite() && tolerance > 0.0 {
        tolerance
    } else {
        DEFAULT_TOLERANCE
    };

    let mut raw_rings: Vec<(Vec<[f32; 2]>, f64)> = Vec::new();
    for sp in &path.subpaths {
        if sp.anchors.len() < 3 {
            continue;
        }
        let ring = flatten_subpath(sp, tol);
        let ring = clean_ring(&ring);
        if ring.len() < 3 {
            continue;
        }
        let area = signed_area_f64(&ring);
        if area.abs() > 1e-7 {
            raw_rings.push((ring, area));
        }
    }

    if raw_rings.is_empty() {
        return Mesh::default();
    }

    let count = raw_rings.len();
    let bboxes: Vec<[f32; 4]> = raw_rings.iter().map(|(r, _)| ring_bbox(r)).collect();
    let mut parent_outer: Vec<Option<usize>> = vec![None; count];
    let mut is_outer = vec![false; count];
    let mut is_hole = vec![false; count];

    for i in 0..count {
        let sample = interior_sample_point(&raw_rings[i].0);
        let area_i = raw_rings[i].1;
        let mut containers: Vec<usize> = Vec::new();
        for (j, (ring_j, area_j)) in raw_rings.iter().enumerate() {
            if i == j {
                continue;
            }
            if area_j.abs() > area_i.abs() + 1e-7
                && bbox_contains(bboxes[j], bboxes[i])
                && point_in_ring(sample, ring_j)
                && raw_rings[i]
                    .0
                    .iter()
                    .all(|&v| point_in_or_on_ring(v, ring_j))
            {
                containers.push(j);
            }
        }
        // Sort containers by smallest enclosing area first.
        containers.sort_by(|&a, &b| raw_rings[a].1.abs().total_cmp(&raw_rings[b].1.abs()));

        match path.fill_rule {
            FillRule::EvenOdd => {
                if containers.len().is_multiple_of(2) {
                    is_outer[i] = true;
                } else {
                    is_hole[i] = true;
                    parent_outer[i] = containers.first().copied();
                }
            }
            FillRule::NonZero => {
                let mut parent_winding: i32 = 0;
                for &c in &containers {
                    parent_winding += if raw_rings[c].1 > 0.0 { 1 } else { -1 };
                }
                let self_sign = if area_i > 0.0 { 1 } else { -1 };
                if parent_winding == 0 {
                    is_outer[i] = true;
                } else if parent_winding + self_sign == 0 {
                    is_hole[i] = true;
                    // Attach to smallest enclosing outer shell.
                    parent_outer[i] = containers.into_iter().find(|&c| {
                        let c_sign = if raw_rings[c].1 > 0.0 { 1 } else { -1 };
                        c_sign == -self_sign
                    });
                }
            }
        }
    }

    let mut positions: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for i in 0..count {
        if !is_outer[i] {
            continue;
        }
        let mut outer = raw_rings[i].0.clone();
        if signed_area_f64(&outer) < 0.0 {
            outer.reverse();
        }

        let mut holes: Vec<Vec<[f32; 2]>> = Vec::new();
        for j in 0..count {
            if is_hole[j] && parent_outer[j] == Some(i) {
                let mut hole = raw_rings[j].0.clone();
                if signed_area_f64(&hole) > 0.0 {
                    hole.reverse();
                }
                holes.push(hole);
            }
        }

        let merged = bridge_holes(outer, holes);
        let base = positions.len() as u32;
        let tris = ear_clip(&merged);
        positions.extend_from_slice(&merged);
        for idx in tris {
            indices.push(base + idx as u32);
        }
    }

    build_mesh_from_positions(positions, indices)
}

pub(crate) fn build_mesh_from_positions(positions: Vec<[f32; 2]>, indices: Vec<u32>) -> Mesh {
    if positions.is_empty() || indices.is_empty() {
        return Mesh::default();
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in &positions {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    let w = (max_x - min_x).max(0.0);
    let h = (max_y - min_y).max(0.0);
    let vertices = positions
        .into_iter()
        .map(|pos| {
            let u = if w > 1e-6 {
                ((pos[0] - min_x) / w).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let v = if h > 1e-6 {
                ((pos[1] - min_y) / h).clamp(0.0, 1.0)
            } else {
                0.0
            };
            Vertex { pos, uv: [u, v] }
        })
        .collect();

    Mesh {
        vertices,
        indices,
        bounds: [min_x, min_y, w, h],
    }
}

fn expand_corner_radii(subpath: &Subpath) -> Subpath {
    let n = subpath.anchors.len();
    if n < 3 || !subpath.anchors.iter().any(|a| a.corner_radius > 1e-4) {
        return subpath.clone();
    }

    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let a = &subpath.anchors[i];
        let can_round = a.corner_radius > 1e-4
            && a.handle_in.is_none()
            && a.handle_out.is_none()
            && (subpath.closed || (i > 0 && i + 1 < n));

        if !can_round {
            out.push(*a);
            continue;
        }

        let prev = &subpath.anchors[(i + n - 1) % n];
        let next = &subpath.anchors[(i + 1) % n];
        if prev.handle_out.is_some() || next.handle_in.is_some() {
            out.push(*a);
            continue;
        }

        let ux = prev.pos[0] - a.pos[0];
        let uy = prev.pos[1] - a.pos[1];
        let vx = next.pos[0] - a.pos[0];
        let vy = next.pos[1] - a.pos[1];
        let du = ux.hypot(uy);
        let dv = vx.hypot(vy);
        if du < 1e-5 || dv < 1e-5 {
            out.push(*a);
            continue;
        }
        let uh = [ux / du, uy / du];
        let vh = [vx / dv, vy / dv];
        let cos_theta = (uh[0] * vh[0] + uh[1] * vh[1]).clamp(-1.0, 1.0);
        let theta = cos_theta.acos();
        if theta < 1e-3 || (PI - theta) < 1e-3 {
            out.push(*a);
            continue;
        }

        let half = theta * 0.5;
        let tan_half = half.tan();
        let max_t = (du * 0.5).min(dv * 0.5);
        let mut t = a.corner_radius / tan_half;
        let r_eff = if t > max_t {
            t = max_t;
            max_t * tan_half
        } else {
            a.corner_radius
        };

        let p1 = [a.pos[0] + uh[0] * t, a.pos[1] + uh[1] * t];
        let p2 = [a.pos[0] + vh[0] * t, a.pos[1] + vh[1] * t];
        let alpha = PI - theta;
        let k = (4.0 / 3.0) * (alpha * 0.25).tan() * r_eff;

        out.push(Anchor::cubic(
            p1,
            None,
            Some([-uh[0] * k, -uh[1] * k]),
            HandleMode::Disconnected,
        ));
        out.push(Anchor::cubic(
            p2,
            Some([-vh[0] * k, -vh[1] * k]),
            None,
            HandleMode::Disconnected,
        ));
    }

    Subpath::new(out, subpath.closed)
}

fn flatten_cubic_rec(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    tol_sq_16: f32,
    depth: u32,
    out: &mut Vec<[f32; 2]>,
) {
    let ux = 3.0 * p1[0] - 2.0 * p0[0] - p3[0];
    let uy = 3.0 * p1[1] - 2.0 * p0[1] - p3[1];
    let vx = 3.0 * p2[0] - 2.0 * p3[0] - p0[0];
    let vy = 3.0 * p2[1] - 2.0 * p3[1] - p0[1];
    let flat_err = (ux * ux).max(vx * vx) + (uy * uy).max(vy * vy);

    if flat_err <= tol_sq_16 || depth >= MAX_SUBDIV_DEPTH {
        push_dedup(out, p3);
        return;
    }

    let p01 = mid(p0, p1);
    let p12 = mid(p1, p2);
    let p23 = mid(p2, p3);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);

    flatten_cubic_rec(p0, p01, p012, p0123, tol_sq_16, depth + 1, out);
    flatten_cubic_rec(p0123, p123, p23, p3, tol_sq_16, depth + 1, out);
}

#[inline]
fn mid(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

#[inline]
fn dist_sq(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn push_dedup(out: &mut Vec<[f32; 2]>, p: [f32; 2]) {
    if let Some(&last) = out.last()
        && dist_sq(last, p) < 1e-10
    {
        return;
    }
    out.push(p);
}

fn clean_ring(ring: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(ring.len());
    for &p in ring {
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        push_dedup(&mut out, p);
    }
    while out.len() > 1 && dist_sq(out[out.len() - 1], out[0]) < 1e-10 {
        out.pop();
    }
    out
}

pub(crate) fn signed_area_f64(ring: &[[f32; 2]]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        sum += f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]);
    }
    sum * 0.5
}

fn ring_bbox(ring: &[[f32; 2]]) -> [f32; 4] {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in ring {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    [min_x, min_y, max_x, max_y]
}

fn bbox_contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    const EPS: f32 = 1e-4;
    inner[0] >= outer[0] - EPS
        && inner[1] >= outer[1] - EPS
        && inner[2] <= outer[2] + EPS
        && inner[3] <= outer[3] + EPS
}

fn point_in_or_on_ring(pt: [f32; 2], ring: &[[f32; 2]]) -> bool {
    if point_in_ring(pt, ring) {
        return true;
    }
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        if point_on_segment(pt, a, b) {
            return true;
        }
    }
    false
}

fn point_on_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> bool {
    let abx = f64::from(b[0]) - f64::from(a[0]);
    let aby = f64::from(b[1]) - f64::from(a[1]);
    let apx = f64::from(p[0]) - f64::from(a[0]);
    let apy = f64::from(p[1]) - f64::from(a[1]);
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        return apx * apx + apy * apy <= 1e-8;
    }
    let cross = (abx * apy - aby * apx).abs();
    if cross * cross > 1e-8 * len_sq {
        return false;
    }
    let dot = apx * abx + apy * aby;
    dot >= -1e-6 && dot <= len_sq + 1e-6
}

fn interior_sample_point(ring: &[[f32; 2]]) -> [f32; 2] {
    let n = ring.len();
    if n < 3 {
        return ring.first().copied().unwrap_or([0.0, 0.0]);
    }
    let sign = if signed_area_f64(ring) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    for i in 0..n {
        let a = ring[(i + n - 1) % n];
        let b = ring[i];
        let c = ring[(i + 1) % n];
        if cross_f64(a, b, c) * sign <= 1e-9 {
            continue;
        }
        let mut blocked = false;
        for (k, &p) in ring.iter().enumerate() {
            if k == i || k == (i + n - 1) % n || k == (i + 1) % n {
                continue;
            }
            if point_in_tri_inclusive(p, a, b, c) {
                blocked = true;
                break;
            }
        }
        if !blocked {
            return [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
        }
    }
    ring[0]
}

pub(crate) fn point_in_ring(pt: [f32; 2], ring: &[[f32; 2]]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let px = f64::from(pt[0]);
    let py = f64::from(pt[1]);
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let xi = f64::from(ring[i][0]);
        let yi = f64::from(ring[i][1]);
        let xj = f64::from(ring[j][0]);
        let yj = f64::from(ring[j][1]);
        let crosses = (yi > py) != (yj > py);
        if crosses {
            let x_int = xj + (py - yj) * (xi - xj) / (yi - yj);
            if px < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn bridge_holes(mut outer: Vec<[f32; 2]>, mut holes: Vec<Vec<[f32; 2]>>) -> Vec<[f32; 2]> {
    if holes.is_empty() {
        return outer;
    }
    // Sort holes by rightmost X descending so each bridge cannot hit an unbridged hole.
    holes.sort_by(|a, b| {
        let ma = rightmost_vertex(a).map_or(f32::NEG_INFINITY, |(_, p)| p[0]);
        let mb = rightmost_vertex(b).map_or(f32::NEG_INFINITY, |(_, p)| p[0]);
        mb.total_cmp(&ma)
    });

    for hole in holes {
        let Some((h_idx, m)) = rightmost_vertex(&hole) else {
            continue;
        };
        let Some(o_idx) = find_bridge_vertex(&outer, m) else {
            continue;
        };

        let mut merged = Vec::with_capacity(outer.len() + hole.len() + 2);
        merged.extend_from_slice(&outer[..=o_idx]);
        for k in 0..hole.len() {
            merged.push(hole[(h_idx + k) % hole.len()]);
        }
        merged.push(hole[h_idx]);
        merged.push(outer[o_idx]);
        merged.extend_from_slice(&outer[o_idx + 1..]);
        outer = merged;
    }
    outer
}

fn rightmost_vertex(ring: &[[f32; 2]]) -> Option<(usize, [f32; 2])> {
    ring.iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])))
        .map(|(i, &p)| (i, p))
}

fn find_bridge_vertex(outer: &[[f32; 2]], m: [f32; 2]) -> Option<usize> {
    let n = outer.len();
    if n == 0 {
        return None;
    }
    let mx = f64::from(m[0]);
    let my = f64::from(m[1]);

    // Cast ray +X from m to find closest edge intersection on outer.
    let mut best_x = f64::INFINITY;
    let mut best_edge: Option<(usize, usize)> = None;
    let mut hit_vertex: Option<usize> = None;

    for i in 0..n {
        let j = (i + 1) % n;
        let a = outer[i];
        let b = outer[j];
        let ax = f64::from(a[0]);
        let ay = f64::from(a[1]);
        let bx = f64::from(b[0]);
        let by = f64::from(b[1]);

        // Exact horizontal vertex hit
        if (ay - my).abs() < 1e-9 && ax >= mx && ax < best_x {
            best_x = ax;
            hit_vertex = Some(i);
            best_edge = None;
        }
        if (ay > my) == (by > my) {
            continue;
        }
        let t = (my - ay) / (by - ay);
        let ix = ax + t * (bx - ax);
        if ix >= mx - 1e-9 && ix < best_x {
            best_x = ix;
            hit_vertex = None;
            best_edge = Some((i, j));
        }
    }

    if let Some(v) = hit_vertex {
        return Some(v);
    }
    let (ei, ej) = match best_edge {
        Some(pair) => pair,
        None => {
            // Fallback: pick closest outer vertex to m.
            return (0..n).min_by(|&a, &b| dist_sq(outer[a], m).total_cmp(&dist_sq(outer[b], m)));
        }
    };

    let p_idx = if outer[ei][0] >= outer[ej][0] { ei } else { ej };
    let p = outer[p_idx];
    let hit = [best_x as f32, m[1]];

    // Check if any reflex vertex of outer lies inside triangle (m, hit, p).
    let mut best_reflex: Option<(usize, f64, f64)> = None;
    for i in 0..n {
        if i == p_idx {
            continue;
        }
        let prev = outer[(i + n - 1) % n];
        let curr = outer[i];
        let next = outer[(i + 1) % n];
        // Reflex vertex in positive-area outer polygon has cross <= 0.
        if cross_f64(prev, curr, next) > 1e-9 {
            continue;
        }
        if point_in_tri_inclusive(curr, m, hit, p) {
            let dx = f64::from(curr[0]) - mx;
            let dy = (f64::from(curr[1]) - my).abs();
            let dist = dx.hypot(dy);
            let angle = dy.atan2(dx.max(0.0));
            let better = match best_reflex {
                None => true,
                Some((_, best_ang, best_dist)) => {
                    angle < best_ang - 1e-9
                        || ((angle - best_ang).abs() <= 1e-9 && dist < best_dist)
                }
            };
            if better {
                best_reflex = Some((i, angle, dist));
            }
        }
    }

    Some(best_reflex.map_or(p_idx, |(idx, _, _)| idx))
}

fn ear_clip(poly: &[[f32; 2]]) -> Vec<usize> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![0, 1, 2];
    }

    let mut active: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity((n - 2) * 3);
    let mut guard = n * n + 16;

    while active.len() > 3 && guard > 0 {
        guard -= 1;
        let len = active.len();
        let mut clipped = false;

        // First drop zero-area / collinear consecutive triples if any.
        for k in 0..len {
            let prev = active[(k + len - 1) % len];
            let curr = active[k];
            let next = active[(k + 1) % len];
            if cross_f64(poly[prev], poly[curr], poly[next]) <= 1e-9 {
                continue;
            }
            if is_ear(poly, &active, k) {
                tris.push(prev);
                tris.push(curr);
                tris.push(next);
                active.remove(k);
                clipped = true;
                break;
            }
        }

        if clipped {
            continue;
        }

        // Fallback 1: prune a collinear or duplicate vertex.
        if let Some(k) = (0..len).find(|&k| {
            let prev = active[(k + len - 1) % len];
            let curr = active[k];
            let next = active[(k + 1) % len];
            cross_f64(poly[prev], poly[curr], poly[next]).abs() <= 1e-7
        }) {
            active.remove(k);
            continue;
        }

        // Fallback 2: clip the smallest-area convex corner to avoid stalling on
        // numerically degenerate or slightly self-touching polygons.
        let best_convex = (0..len)
            .filter_map(|k| {
                let prev = active[(k + len - 1) % len];
                let curr = active[k];
                let next = active[(k + 1) % len];
                let area2 = cross_f64(poly[prev], poly[curr], poly[next]);
                (area2 > 0.0).then_some((k, area2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));

        if let Some((k, _)) = best_convex {
            let prev = active[(k + len - 1) % len];
            let curr = active[k];
            let next = active[(k + 1) % len];
            tris.push(prev);
            tris.push(curr);
            tris.push(next);
            active.remove(k);
        } else {
            break;
        }
    }

    if active.len() == 3 {
        let a = active[0];
        let b = active[1];
        let c = active[2];
        if cross_f64(poly[a], poly[b], poly[c]).abs() > 1e-9 {
            tris.push(a);
            tris.push(b);
            tris.push(c);
        }
    }

    tris
}

fn is_ear(poly: &[[f32; 2]], active: &[usize], k: usize) -> bool {
    let len = active.len();
    let prev = active[(k + len - 1) % len];
    let curr = active[k];
    let next = active[(k + 1) % len];
    let a = poly[prev];
    let b = poly[curr];
    let c = poly[next];

    for &idx in active {
        if idx == prev || idx == curr || idx == next {
            continue;
        }
        let p = poly[idx];
        // Ignore bridge-duplicated vertices sharing exact triangle corner coordinates.
        if dist_sq(p, a) < 1e-10 || dist_sq(p, b) < 1e-10 || dist_sq(p, c) < 1e-10 {
            continue;
        }
        if point_in_tri_inclusive(p, a, b, c) {
            return false;
        }
    }
    true
}

#[inline]
fn cross_f64(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f64 {
    (f64::from(b[0]) - f64::from(a[0])) * (f64::from(c[1]) - f64::from(a[1]))
        - (f64::from(b[1]) - f64::from(a[1])) * (f64::from(c[0]) - f64::from(a[0]))
}

fn point_in_tri_inclusive(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let c1 = cross_f64(a, b, p);
    let c2 = cross_f64(b, c, p);
    let c3 = cross_f64(c, a, p);
    let has_neg = (c1 < -1e-9) || (c2 < -1e-9) || (c3 < -1e-9);
    let has_pos = (c1 > 1e-9) || (c2 > 1e-9) || (c3 > 1e-9);
    !(has_neg && has_pos)
}
