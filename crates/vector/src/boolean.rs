//! Constructive 2D polygon Boolean engine (`Union`, `Subtract`, `Intersect`, `Exclude`).

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::path::{Anchor, FillRule, Subpath, VectorPath};
use crate::tess::{DEFAULT_TOLERANCE, flatten_subpath};

/// Constructive Boolean operation between two 2D vector shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

impl BoolOp {
    fn eval(self, in_a: bool, in_b: bool) -> bool {
        match self {
            Self::Union => in_a || in_b,
            Self::Subtract => in_a && !in_b,
            Self::Intersect => in_a && in_b,
            Self::Exclude => in_a ^ in_b,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

impl Pt {
    fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    fn len(self) -> f64 {
        self.x.hypot(self.y)
    }

    fn dist_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    fn key(self) -> (i64, i64) {
        ((self.x * 1e5).round() as i64, (self.y * 1e5).round() as i64)
    }
}

#[derive(Debug, Clone, Copy)]
struct Seg {
    a: Pt,
    b: Pt,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl Seg {
    fn new(a: Pt, b: Pt) -> Self {
        Self {
            a,
            b,
            min_x: a.x.min(b.x),
            max_x: a.x.max(b.x),
            min_y: a.y.min(b.y),
            max_y: a.y.max(b.y),
        }
    }

    fn aabb_overlaps(&self, other: &Self, pad: f64) -> bool {
        self.min_x <= other.max_x + pad
            && self.max_x + pad >= other.min_x
            && self.min_y <= other.max_y + pad
            && self.max_y + pad >= other.min_y
    }
}

/// Compute a constructive 2D Boolean operation between `a` and `b`.
///
/// Output outer contours are oriented with positive signed area and holes with
/// negative signed area, so the returned [`VectorPath`] renders identically under
/// both `NonZero` and `EvenOdd` fill rules.
pub fn boolean_op(a: &VectorPath, b: &VectorPath, op: BoolOp, tolerance: f32) -> VectorPath {
    let tol = if tolerance.is_finite() && tolerance > 0.0 {
        tolerance.max(1e-3)
    } else {
        DEFAULT_TOLERANCE
    };

    let rings_a = extract_rings(a, tol);
    let rings_b = extract_rings(b, tol);

    if rings_a.is_empty() && rings_b.is_empty() {
        return VectorPath::new();
    }
    if rings_a.is_empty() {
        return match op {
            BoolOp::Union | BoolOp::Exclude => rings_to_path(&rings_b),
            BoolOp::Subtract | BoolOp::Intersect => VectorPath::new(),
        };
    }
    if rings_b.is_empty() {
        return match op {
            BoolOp::Union | BoolOp::Subtract | BoolOp::Exclude => rings_to_path(&rings_a),
            BoolOp::Intersect => VectorPath::new(),
        };
    }

    // Collect all segments from both operands.
    let mut all_segs: Vec<Seg> = Vec::new();
    for ring in rings_a.iter().chain(rings_b.iter()) {
        for i in 0..ring.len() {
            let p0 = ring[i];
            let p1 = ring[(i + 1) % ring.len()];
            if p0.dist_sq(p1) > 1e-12 {
                all_segs.push(Seg::new(p0, p1));
            }
        }
    }

    if all_segs.is_empty() {
        return VectorPath::new();
    }

    // Compute all intersection split parameters for every segment.
    let mut splits: Vec<Vec<f64>> = vec![Vec::new(); all_segs.len()];
    for i in 0..all_segs.len() {
        let (head, tail) = splits.split_at_mut(i + 1);
        for j in (i + 1)..all_segs.len() {
            if !all_segs[i].aabb_overlaps(&all_segs[j], 1e-6) {
                continue;
            }
            record_intersections(
                &all_segs[i],
                &all_segs[j],
                &mut head[i],
                &mut tail[j - (i + 1)],
            );
        }
    }

    // Split segments into atomic sub-segments and snap endpoints to canonical coords.
    let mut snap_map: HashMap<(i64, i64), Pt> = HashMap::new();
    let mut atomic: Vec<Seg> = Vec::new();
    for (idx, seg) in all_segs.iter().enumerate() {
        let mut ts = std::mem::take(&mut splits[idx]);
        ts.push(0.0);
        ts.push(1.0);
        ts.sort_by(f64::total_cmp);

        let mut dedup_t: Vec<f64> = Vec::with_capacity(ts.len());
        for t in ts {
            let t = t.clamp(0.0, 1.0);
            if dedup_t.last().is_none_or(|&prev| (t - prev) > 1e-7) {
                dedup_t.push(t);
            }
        }

        let dir = seg.b.sub(seg.a);
        for w in dedup_t.windows(2) {
            let p0 = snap_point(seg.a.add(dir.scale(w[0])), &mut snap_map);
            let p1 = snap_point(seg.a.add(dir.scale(w[1])), &mut snap_map);
            if p0.key() != p1.key() && p0.dist_sq(p1) > 1e-10 {
                atomic.push(Seg::new(p0, p1));
            }
        }
    }

    // Classify every atomic segment via two-sided face probing.
    let mut kept_set: HashSet<((i64, i64), (i64, i64))> = HashSet::new();
    let mut kept: Vec<(Pt, Pt)> = Vec::new();

    for (idx, seg) in atomic.iter().enumerate() {
        let mid = seg.a.add(seg.b).scale(0.5);
        let dir = seg.b.sub(seg.a);
        let len = dir.len();
        if len <= 1e-7 {
            continue;
        }
        let n_left = Pt::new(-dir.y / len, dir.x / len);

        // Shrink probe if another non-coincident atomic segment is very close to mid.
        let mut probe = (len * 0.05).min(1e-4);
        let ka = seg.a.key();
        let kb = seg.b.key();
        for (other_idx, other) in atomic.iter().enumerate() {
            if other_idx == idx {
                continue;
            }
            let oa = other.a.key();
            let ob = other.b.key();
            if (oa == ka && ob == kb) || (oa == kb && ob == ka) {
                continue;
            }
            let pad = probe * 3.0;
            if mid.x < other.min_x - pad
                || mid.x > other.max_x + pad
                || mid.y < other.min_y - pad
                || mid.y > other.max_y + pad
            {
                continue;
            }
            let d = point_to_seg_dist(mid, other.a, other.b);
            if d > 1e-9 && d * 0.25 < probe {
                probe = (d * 0.25).max(1e-8);
            }
        }

        let left_pt = mid.add(n_left.scale(probe));
        let right_pt = mid.sub(n_left.scale(probe));

        let res_l = op.eval(
            contains_path(left_pt, &rings_a, a.fill_rule),
            contains_path(left_pt, &rings_b, b.fill_rule),
        );
        let res_r = op.eval(
            contains_path(right_pt, &rings_a, a.fill_rule),
            contains_path(right_pt, &rings_b, b.fill_rule),
        );

        let directed = match (res_l, res_r) {
            (true, false) => Some((seg.a, seg.b)),
            (false, true) => Some((seg.b, seg.a)),
            _ => None,
        };

        if let Some((u, v)) = directed {
            let edge_key = (u.key(), v.key());
            if kept_set.insert(edge_key) {
                kept.push((u, v));
            }
        }
    }

    let loops = stitch_loops(&kept);
    rings_to_path(&loops)
}

fn extract_rings(path: &VectorPath, tol: f32) -> Vec<Vec<Pt>> {
    let mut rings = Vec::new();
    for sp in &path.subpaths {
        if sp.anchors.len() < 3 {
            continue;
        }
        let flat = flatten_subpath(sp, tol);
        let mut ring: Vec<Pt> = Vec::with_capacity(flat.len());
        for p in flat {
            if !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            let pt = Pt::new(f64::from(p[0]), f64::from(p[1]));
            if ring.last().is_none_or(|&prev| prev.dist_sq(pt) > 1e-12) {
                ring.push(pt);
            }
        }
        while ring.len() > 1 && ring[ring.len() - 1].dist_sq(ring[0]) <= 1e-12 {
            ring.pop();
        }
        if ring.len() >= 3 && ring_signed_area(&ring).abs() > 1e-7 {
            rings.push(ring);
        }
    }
    rings
}

fn snap_point(p: Pt, map: &mut HashMap<(i64, i64), Pt>) -> Pt {
    *map.entry(p.key()).or_insert(p)
}

fn record_intersections(s1: &Seg, s2: &Seg, out1: &mut Vec<f64>, out2: &mut Vec<f64>) {
    let d1 = s1.b.sub(s1.a);
    let d2 = s2.b.sub(s2.a);
    let denom = d1.cross(d2);
    let diff = s2.a.sub(s1.a);

    if denom.abs() > 1e-11 {
        let t = diff.cross(d2) / denom;
        let u = diff.cross(d1) / denom;
        if (-1e-8..=1.0 + 1e-8).contains(&t) && (-1e-8..=1.0 + 1e-8).contains(&u) {
            let tc = t.clamp(0.0, 1.0);
            let uc = u.clamp(0.0, 1.0);
            if tc > 1e-7 && tc < 1.0 - 1e-7 {
                out1.push(tc);
            }
            if uc > 1e-7 && uc < 1.0 - 1e-7 {
                out2.push(uc);
            }
        }
        return;
    }

    // Parallel / collinear case: project endpoints onto each other if collinear.
    let l1_sq = d1.dot(d1);
    let l2_sq = d2.dot(d2);
    if l1_sq <= 1e-12 || l2_sq <= 1e-12 {
        return;
    }
    let perp = diff.cross(d1).abs() / l1_sq.sqrt();
    if perp > 1e-6 {
        return;
    }

    for p in [s2.a, s2.b] {
        let t = p.sub(s1.a).dot(d1) / l1_sq;
        if t > 1e-7 && t < 1.0 - 1e-7 {
            out1.push(t);
        }
    }
    for p in [s1.a, s1.b] {
        let u = p.sub(s2.a).dot(d2) / l2_sq;
        if u > 1e-7 && u < 1.0 - 1e-7 {
            out2.push(u);
        }
    }
}

fn point_to_seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let ab = b.sub(a);
    let len_sq = ab.dot(ab);
    if len_sq <= 1e-14 {
        return p.sub(a).len();
    }
    let t = (p.sub(a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = a.add(ab.scale(t));
    p.sub(proj).len()
}

fn contains_path(pt: Pt, rings: &[Vec<Pt>], fill_rule: FillRule) -> bool {
    match fill_rule {
        FillRule::EvenOdd => {
            let mut inside = false;
            for ring in rings {
                if point_in_ring_evenodd(pt, ring) {
                    inside = !inside;
                }
            }
            inside
        }
        FillRule::NonZero => {
            let mut winding: i32 = 0;
            for ring in rings {
                winding += winding_number(pt, ring);
            }
            winding != 0
        }
    }
}

fn point_in_ring_evenodd(pt: Pt, ring: &[Pt]) -> bool {
    let n = ring.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = ring[i];
        let pj = ring[j];
        if (pi.y > pt.y) != (pj.y > pt.y) {
            let x_int = pj.x + (pt.y - pj.y) * (pi.x - pj.x) / (pi.y - pj.y);
            if pt.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn winding_number(pt: Pt, ring: &[Pt]) -> i32 {
    let n = ring.len();
    let mut wn = 0_i32;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        if a.y <= pt.y {
            if b.y > pt.y && b.sub(a).cross(pt.sub(a)) > 0.0 {
                wn += 1;
            }
        } else if b.y <= pt.y && b.sub(a).cross(pt.sub(a)) < 0.0 {
            wn -= 1;
        }
    }
    wn
}

fn stitch_loops(edges: &[(Pt, Pt)]) -> Vec<Vec<Pt>> {
    if edges.is_empty() {
        return Vec::new();
    }
    let mut outgoing: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (idx, (u, _)) in edges.iter().enumerate() {
        outgoing.entry(u.key()).or_default().push(idx);
    }

    let mut used = vec![false; edges.len()];
    let mut loops: Vec<Vec<Pt>> = Vec::new();

    for start_idx in 0..edges.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let (start_pt, mut curr_pt) = edges[start_idx];
        let mut prev_pt = start_pt;
        let start_key = start_pt.key();
        let mut poly = vec![start_pt];

        let max_steps = edges.len() + 2;
        for _ in 0..max_steps {
            if curr_pt.key() == start_key {
                break;
            }
            poly.push(curr_pt);
            let Some(cands) = outgoing.get(&curr_pt.key()) else {
                break;
            };
            let back = prev_pt.sub(curr_pt);
            let back_ang = back.y.atan2(back.x);

            // Pick the unused outgoing edge encountered first sweeping CW from `back`
            // so pinch vertices split cleanly into simple non-crossing contours.
            let next_edge = cands
                .iter()
                .copied()
                .filter(|&e| !used[e])
                .min_by(|&a, &b| {
                    let ang_a = cw_angle_from(back_ang, edges[a].1.sub(curr_pt));
                    let ang_b = cw_angle_from(back_ang, edges[b].1.sub(curr_pt));
                    ang_a.total_cmp(&ang_b)
                });

            let Some(e_idx) = next_edge else {
                break;
            };
            used[e_idx] = true;
            prev_pt = curr_pt;
            curr_pt = edges[e_idx].1;
        }

        if curr_pt.key() == start_key && poly.len() >= 3 {
            let simplified = simplify_collinear(&poly);
            if simplified.len() >= 3 && ring_signed_area(&simplified).abs() > 1e-6 {
                loops.push(simplified);
            }
        }
    }

    loops
}

fn cw_angle_from(back_ang: f64, out: Pt) -> f64 {
    let out_ang = out.y.atan2(out.x);
    let mut cw = (back_ang - out_ang).rem_euclid(TAU);
    if cw < 1e-9 {
        cw = TAU;
    }
    cw
}

fn simplify_collinear(poly: &[Pt]) -> Vec<Pt> {
    let mut cur = poly.to_vec();
    let mut changed = true;
    while changed && cur.len() >= 3 {
        changed = false;
        let n = cur.len();
        let mut next = Vec::with_capacity(n);
        for i in 0..n {
            let prev = cur[(i + n - 1) % n];
            let p = cur[i];
            let nxt = cur[(i + 1) % n];
            let v1 = p.sub(prev);
            let v2 = nxt.sub(p);
            let len_prod = v1.len() * v2.len();
            if len_prod <= 1e-12 || (v1.cross(v2).abs() <= 1e-7 * len_prod && v1.dot(v2) > 0.0) {
                changed = true;
            } else {
                next.push(p);
            }
        }
        cur = next;
    }
    cur
}

fn ring_signed_area(ring: &[Pt]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

fn rings_to_path(rings: &[Vec<Pt>]) -> VectorPath {
    let subpaths = rings
        .iter()
        .filter(|r| r.len() >= 3)
        .map(|ring| {
            let anchors = ring
                .iter()
                .map(|p| Anchor::corner([p.x as f32, p.y as f32]))
                .collect();
            Subpath::new(anchors, true)
        })
        .collect();
    VectorPath {
        subpaths,
        fill_rule: FillRule::NonZero,
    }
}
