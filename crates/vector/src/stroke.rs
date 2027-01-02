//! Stroke styling, dash segmentation, caps/joins/arrowheads, triangle mesh
//! stroke expansion, and fillable outline stroke generation.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::path::{Anchor, FillRule, Subpath, VectorError, VectorPath};
use crate::tess::{
    DEFAULT_TOLERANCE, Mesh, build_mesh_from_positions, flatten_subpath, signed_area_f64,
};

/// Cap geometry drawn at the open endpoints of a stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LineCap {
    Butt,
    #[default]
    Round,
    Square,
}

/// Join geometry drawn where two stroke segments meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LineJoin {
    Miter,
    #[default]
    Round,
    Bevel,
}

/// Endpoint marker drawn at the start or end of an open stroke subpath.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Arrowhead {
    #[default]
    None,
    Triangle,
    Open,
    Circle,
    Diamond,
}

/// Complete stroke styling parameters serialized under [`crate::STROKE_PROP_KEY`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f32>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub dash_offset: f32,
    #[serde(default, skip_serializing_if = "is_no_arrow")]
    pub start_arrow: Arrowhead,
    #[serde(default, skip_serializing_if = "is_no_arrow")]
    pub end_arrow: Arrowhead,
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn is_no_arrow(a: &Arrowhead) -> bool {
    *a == Arrowhead::None
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 2.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            miter_limit: 4.0,
            dash: Vec::new(),
            dash_offset: 0.0,
            start_arrow: Arrowhead::None,
            end_arrow: Arrowhead::None,
        }
    }
}

impl StrokeStyle {
    /// Encode this stroke style as compact JSON.
    pub fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Decode a [`StrokeStyle`] from JSON produced by [`StrokeStyle::encode`].
    pub fn decode(raw: &str) -> Result<Self, VectorError> {
        let style: Self =
            serde_json::from_str(raw).map_err(|e| VectorError::InvalidJson(e.to_string()))?;
        if !style.width.is_finite()
            || style.width < 0.0
            || !style.miter_limit.is_finite()
            || !style.dash_offset.is_finite()
            || style.dash.iter().any(|d| !d.is_finite() || *d < 0.0)
        {
            return Err(VectorError::InvalidValue(
                "invalid non-finite or negative stroke parameter".to_string(),
            ));
        }
        Ok(style)
    }
}

/// Expand a [`VectorPath`] with the given [`StrokeStyle`] into an indexed GPU
/// triangle [`Mesh`] including dashes, caps, joins, and arrowheads.
pub fn tessellate_stroke(path: &VectorPath, style: &StrokeStyle, tolerance: f32) -> Mesh {
    if !style.width.is_finite() || style.width <= 1e-6 {
        return Mesh::default();
    }
    let tol = sanitize_tol(tolerance);
    let hw = style.width * 0.5;
    let mut buf = MeshBuf::default();

    for sp in &path.subpaths {
        let pts = flatten_subpath(sp, tol);
        if pts.len() < 2 {
            if let Some(&p) = pts.first() {
                buf.emit_point_cap(p, hw, style.cap, tol);
            }
            continue;
        }
        for (run, closed) in dash_polyline(&pts, sp.closed, &style.dash, style.dash_offset) {
            buf.tessellate_run(&run, closed, hw, style, tol);
        }
        if !sp.closed {
            if let Some((pos, dir)) = start_endpoint(&pts) {
                buf.emit_arrow(pos, dir, style.start_arrow, style.width, tol);
            }
            if let Some((pos, dir)) = end_endpoint(&pts) {
                buf.emit_arrow(pos, dir, style.end_arrow, style.width, tol);
            }
        }
    }

    build_mesh_from_positions(buf.positions, buf.indices)
}

/// Convert a stroked [`VectorPath`] into a closed, fillable outline [`VectorPath`].
pub fn outline_stroke(path: &VectorPath, style: &StrokeStyle, tolerance: f32) -> VectorPath {
    if !style.width.is_finite() || style.width <= 1e-6 {
        return VectorPath::new();
    }
    let tol = sanitize_tol(tolerance);
    let hw = style.width * 0.5;
    let mut subpaths: Vec<Subpath> = Vec::new();

    for sp in &path.subpaths {
        let pts = flatten_subpath(sp, tol);
        if pts.len() < 2 {
            continue;
        }
        for (run, closed) in dash_polyline(&pts, sp.closed, &style.dash, style.dash_offset) {
            outline_run(&run, closed, hw, style, tol, &mut subpaths);
        }
        if !sp.closed {
            if let Some((pos, dir)) = start_endpoint(&pts) {
                emit_arrow_outline(pos, dir, style.start_arrow, style.width, tol, &mut subpaths);
            }
            if let Some((pos, dir)) = end_endpoint(&pts) {
                emit_arrow_outline(pos, dir, style.end_arrow, style.width, tol, &mut subpaths);
            }
        }
    }

    VectorPath {
        subpaths,
        fill_rule: FillRule::NonZero,
    }
}

fn sanitize_tol(tol: f32) -> f32 {
    if tol.is_finite() && tol > 0.0 {
        tol.max(1e-3)
    } else {
        DEFAULT_TOLERANCE
    }
}

fn dash_polyline(
    pts: &[[f32; 2]],
    closed: bool,
    dash: &[f32],
    dash_offset: f32,
) -> Vec<(Vec<[f32; 2]>, bool)> {
    let clean: Vec<f32> = dash
        .iter()
        .copied()
        .filter(|d| d.is_finite() && *d > 1e-5)
        .collect();
    if clean.is_empty() {
        return vec![(pts.to_vec(), closed)];
    }

    let pattern: Vec<f32> = if !clean.len().is_multiple_of(2) {
        [clean.as_slice(), clean.as_slice()].concat()
    } else {
        clean
    };
    let period: f32 = pattern.iter().sum();
    if period <= 1e-5 {
        return vec![(pts.to_vec(), closed)];
    }

    let mut phase = dash_offset.rem_euclid(period);
    let mut pat_idx = 0;
    while phase >= pattern[pat_idx] {
        phase -= pattern[pat_idx];
        pat_idx = (pat_idx + 1) % pattern.len();
    }
    let mut remain = pattern[pat_idx] - phase;
    let mut drawing = pat_idx.is_multiple_of(2);

    let mut runs: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
    let mut current: Vec<[f32; 2]> = Vec::new();

    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..seg_count {
        let mut a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let mut seg_len = hypot2(a, b);
        if seg_len <= 1e-6 {
            continue;
        }
        let dir = [(b[0] - a[0]) / seg_len, (b[1] - a[1]) / seg_len];

        while seg_len > 1e-6 {
            let step = seg_len.min(remain);
            let next = [a[0] + dir[0] * step, a[1] + dir[1] * step];
            if drawing {
                if current.is_empty() {
                    current.push(a);
                }
                current.push(next);
            }
            a = next;
            seg_len -= step;
            remain -= step;

            if remain <= 1e-6 {
                if drawing && current.len() >= 2 {
                    runs.push((std::mem::take(&mut current), false));
                } else {
                    current.clear();
                }
                pat_idx = (pat_idx + 1) % pattern.len();
                drawing = pat_idx.is_multiple_of(2);
                remain = pattern[pat_idx];
            }
        }
    }

    if drawing && current.len() >= 2 {
        runs.push((current, false));
    }
    runs
}

#[derive(Default)]
struct MeshBuf {
    positions: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshBuf {
    fn push_tri(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2]) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&[a, b, c]);
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn push_quad(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&[a, b, c, d]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn emit_arc_fan(
        &mut self,
        center: [f32; 2],
        radius: f32,
        start_ang: f32,
        delta: f32,
        tol: f32,
    ) {
        let steps = arc_steps(delta.abs(), radius, tol);
        let center_idx = self.positions.len() as u32;
        self.positions.push(center);
        for k in 0..=steps {
            let ang = start_ang + delta * (k as f32 / steps as f32);
            self.positions.push([
                center[0] + radius * ang.cos(),
                center[1] + radius * ang.sin(),
            ]);
        }
        for k in 0..steps as u32 {
            self.indices
                .extend_from_slice(&[center_idx, center_idx + 1 + k, center_idx + 2 + k]);
        }
    }

    fn tessellate_run(
        &mut self,
        pts: &[[f32; 2]],
        closed: bool,
        hw: f32,
        style: &StrokeStyle,
        tol: f32,
    ) {
        let segs = extract_segments(pts, closed);
        if segs.is_empty() {
            return;
        }
        for seg in &segs {
            let l0 = add_scaled(seg.a, seg.n, hw);
            let r0 = add_scaled(seg.a, seg.n, -hw);
            let l1 = add_scaled(seg.b, seg.n, hw);
            let r1 = add_scaled(seg.b, seg.n, -hw);
            self.push_quad(l0, r0, r1, l1);
        }

        let join_count = if closed { segs.len() } else { segs.len() - 1 };
        for i in 0..join_count {
            self.emit_join(&segs[i], &segs[(i + 1) % segs.len()], hw, style, tol);
        }
        if !closed {
            let first = &segs[0];
            let last = &segs[segs.len() - 1];
            self.emit_cap(first.a, [-first.t[0], -first.t[1]], hw, style.cap, tol);
            self.emit_cap(last.b, last.t, hw, style.cap, tol);
        }
    }

    fn emit_join(&mut self, s0: &Seg, s1: &Seg, hw: f32, style: &StrokeStyle, tol: f32) {
        let cross = s0.t[0] * s1.t[1] - s0.t[1] * s1.t[0];
        if cross.abs() < 1e-6 && (s0.t[0] * s1.t[0] + s0.t[1] * s1.t[1]) > 0.0 {
            return;
        }
        let side = if cross >= 0.0 { -1.0 } else { 1.0 };
        let o0 = [s0.n[0] * side, s0.n[1] * side];
        let o1 = [s1.n[0] * side, s1.n[1] * side];
        let p = s0.b;
        let p0 = add_scaled(p, o0, hw);
        let p1 = add_scaled(p, o1, hw);

        match style.join {
            LineJoin::Bevel => self.push_tri(p, p0, p1),
            LineJoin::Miter => {
                if let Some(m) = compute_miter(p, o0, o1, hw, style.miter_limit) {
                    self.push_tri(p, p0, m);
                    self.push_tri(p, m, p1);
                } else {
                    self.push_tri(p, p0, p1);
                }
            }
            LineJoin::Round => {
                let a0 = o0[1].atan2(o0[0]);
                let a1 = o1[1].atan2(o1[0]);
                let delta = outer_angle_delta(a0, a1, side);
                self.emit_arc_fan(p, hw, a0, delta, tol);
            }
        }
    }

    fn emit_cap(&mut self, center: [f32; 2], dir: [f32; 2], hw: f32, cap: LineCap, tol: f32) {
        let n = [-dir[1], dir[0]];
        match cap {
            LineCap::Butt => {}
            LineCap::Square => {
                let l0 = add_scaled(center, n, hw);
                let r0 = add_scaled(center, n, -hw);
                let tip = add_scaled(center, dir, hw);
                self.push_quad(l0, r0, add_scaled(tip, n, -hw), add_scaled(tip, n, hw));
            }
            LineCap::Round => {
                self.emit_arc_fan(center, hw, n[1].atan2(n[0]), -PI, tol);
            }
        }
    }

    fn emit_point_cap(&mut self, c: [f32; 2], hw: f32, cap: LineCap, tol: f32) {
        match cap {
            LineCap::Butt => {}
            LineCap::Square => self.push_quad(
                [c[0] - hw, c[1] - hw],
                [c[0] + hw, c[1] - hw],
                [c[0] + hw, c[1] + hw],
                [c[0] - hw, c[1] + hw],
            ),
            LineCap::Round => self.emit_arc_fan(c, hw, 0.0, TAU, tol),
        }
    }

    fn emit_arrow(&mut self, pos: [f32; 2], dir: [f32; 2], arrow: Arrowhead, width: f32, tol: f32) {
        let (len, half_w, n) = (width * 3.2, width * 1.6, [-dir[1], dir[0]]);
        match arrow {
            Arrowhead::None => {}
            Arrowhead::Triangle => {
                let tip = add_scaled(pos, dir, len * 0.5);
                let base = add_scaled(pos, dir, -len * 0.5);
                self.push_tri(
                    tip,
                    add_scaled(base, n, half_w),
                    add_scaled(base, n, -half_w),
                );
            }
            Arrowhead::Open => {
                let base = add_scaled(pos, dir, -len);
                let wing = [
                    add_scaled(base, n, half_w),
                    pos,
                    add_scaled(base, n, -half_w),
                ];
                let style = StrokeStyle {
                    width,
                    cap: LineCap::Round,
                    join: LineJoin::Miter,
                    ..StrokeStyle::default()
                };
                self.tessellate_run(&wing, false, width * 0.5, &style, tol);
            }
            Arrowhead::Circle => self.emit_arc_fan(pos, half_w * 0.75, 0.0, TAU, tol),
            Arrowhead::Diamond => self.push_quad(
                add_scaled(pos, dir, len * 0.55),
                add_scaled(pos, n, half_w * 0.8),
                add_scaled(pos, dir, -len * 0.55),
                add_scaled(pos, n, -half_w * 0.8),
            ),
        }
    }
}

fn outline_run(
    pts: &[[f32; 2]],
    closed: bool,
    hw: f32,
    style: &StrokeStyle,
    tol: f32,
    subpaths: &mut Vec<Subpath>,
) {
    let segs = extract_segments(pts, closed);
    if segs.is_empty() {
        return;
    }

    if closed {
        let mut left_loop = Vec::with_capacity(segs.len() * 2);
        let mut right_loop = Vec::with_capacity(segs.len() * 2);
        for i in 0..segs.len() {
            let prev = &segs[(i + segs.len() - 1) % segs.len()];
            let curr = &segs[i];
            append_corner(&mut left_loop, prev, curr, 1.0, hw, style, tol);
            append_corner(&mut right_loop, prev, curr, -1.0, hw, style, tol);
        }
        let orig_area = signed_area_f64(pts);
        let left_area = signed_area_f64(&left_loop);
        let right_area = signed_area_f64(&right_loop);
        let (mut outer, outer_a, mut inner, inner_a) = if left_area.abs() >= right_area.abs() {
            (left_loop, left_area, right_loop, right_area)
        } else {
            (right_loop, right_area, left_loop, left_area)
        };
        if outer_a.abs() > 1e-6 {
            if outer_a < 0.0 {
                outer.reverse();
            }
            subpaths.push(ring_to_subpath(&outer));
        }
        if inner_a.abs() > 1e-6 && (orig_area == 0.0 || inner_a.signum() == orig_area.signum()) {
            if inner_a > 0.0 {
                inner.reverse();
            }
            subpaths.push(ring_to_subpath(&inner));
        }
        return;
    }

    let mut ring: Vec<[f32; 2]> = Vec::with_capacity(segs.len() * 4 + 16);
    let first = &segs[0];
    let last = &segs[segs.len() - 1];

    ring.push(add_scaled(first.a, first.n, hw));
    for i in 0..segs.len() - 1 {
        append_corner(&mut ring, &segs[i], &segs[i + 1], 1.0, hw, style, tol);
    }
    ring.push(add_scaled(last.b, last.n, hw));
    append_cap_outline(&mut ring, last.b, last.t, hw, style.cap, tol);

    ring.push(add_scaled(last.b, last.n, -hw));
    for i in (0..segs.len() - 1).rev() {
        let mut corner = Vec::new();
        append_corner(&mut corner, &segs[i], &segs[i + 1], -1.0, hw, style, tol);
        corner.reverse();
        ring.extend(corner);
    }
    ring.push(add_scaled(first.a, first.n, -hw));
    append_cap_outline(
        &mut ring,
        first.a,
        [-first.t[0], -first.t[1]],
        hw,
        style.cap,
        tol,
    );

    if signed_area_f64(&ring) < 0.0 {
        ring.reverse();
    }
    if ring.len() >= 3 {
        subpaths.push(ring_to_subpath(&ring));
    }
}

struct Seg {
    a: [f32; 2],
    b: [f32; 2],
    t: [f32; 2],
    n: [f32; 2],
}

fn extract_segments(pts: &[[f32; 2]], closed: bool) -> Vec<Seg> {
    let count = if closed {
        pts.len()
    } else {
        pts.len().saturating_sub(1)
    };
    let mut segs = Vec::with_capacity(count);
    for i in 0..count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let len = hypot2(a, b);
        if len <= 1e-6 {
            continue;
        }
        let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        segs.push(Seg {
            a,
            b,
            t,
            n: [-t[1], t[0]],
        });
    }
    segs
}

fn append_corner(
    out: &mut Vec<[f32; 2]>,
    s0: &Seg,
    s1: &Seg,
    side: f32,
    hw: f32,
    style: &StrokeStyle,
    tol: f32,
) {
    let cross = s0.t[0] * s1.t[1] - s0.t[1] * s1.t[0];
    let o0 = [s0.n[0] * side, s0.n[1] * side];
    let o1 = [s1.n[0] * side, s1.n[1] * side];
    let p = s0.b;
    let is_outer = (cross > 1e-6 && side < 0.0) || (cross < -1e-6 && side > 0.0);

    if !is_outer {
        if let Some(m) = compute_miter(p, o0, o1, hw, 2.0) {
            out.push(m);
        } else {
            out.push(add_scaled(p, o0, hw));
            out.push(add_scaled(p, o1, hw));
        }
        return;
    }

    match style.join {
        LineJoin::Bevel => {
            out.push(add_scaled(p, o0, hw));
            out.push(add_scaled(p, o1, hw));
        }
        LineJoin::Miter => {
            if let Some(m) = compute_miter(p, o0, o1, hw, style.miter_limit) {
                out.push(m);
            } else {
                out.push(add_scaled(p, o0, hw));
                out.push(add_scaled(p, o1, hw));
            }
        }
        LineJoin::Round => {
            let a0 = o0[1].atan2(o0[0]);
            let a1 = o1[1].atan2(o1[0]);
            let delta = outer_angle_delta(a0, a1, side);
            let steps = arc_steps(delta.abs(), hw, tol);
            for k in 0..=steps {
                let ang = a0 + delta * (k as f32 / steps as f32);
                out.push([p[0] + hw * ang.cos(), p[1] + hw * ang.sin()]);
            }
        }
    }
}

fn append_cap_outline(
    out: &mut Vec<[f32; 2]>,
    center: [f32; 2],
    dir: [f32; 2],
    hw: f32,
    cap: LineCap,
    tol: f32,
) {
    let n = [-dir[1], dir[0]];
    match cap {
        LineCap::Butt => {}
        LineCap::Square => {
            let tip = add_scaled(center, dir, hw);
            out.push(add_scaled(tip, n, hw));
            out.push(add_scaled(tip, n, -hw));
        }
        LineCap::Round => {
            let start_ang = n[1].atan2(n[0]);
            let steps = arc_steps(PI, hw, tol);
            for k in 1..steps {
                let ang = start_ang - PI * (k as f32 / steps as f32);
                out.push([center[0] + hw * ang.cos(), center[1] + hw * ang.sin()]);
            }
        }
    }
}

fn start_endpoint(pts: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2])> {
    let p0 = *pts.first()?;
    pts[1..].iter().find_map(|&p1| {
        let len = hypot2(p0, p1);
        (len > 1e-6).then_some((p0, [(p0[0] - p1[0]) / len, (p0[1] - p1[1]) / len]))
    })
}

fn end_endpoint(pts: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2])> {
    let pn = *pts.last()?;
    pts[..pts.len() - 1].iter().rev().find_map(|&prev| {
        let len = hypot2(prev, pn);
        (len > 1e-6).then_some((pn, [(pn[0] - prev[0]) / len, (pn[1] - prev[1]) / len]))
    })
}

fn emit_arrow_outline(
    pos: [f32; 2],
    dir: [f32; 2],
    arrow: Arrowhead,
    width: f32,
    tol: f32,
    subpaths: &mut Vec<Subpath>,
) {
    let (len, half_w, n) = (width * 3.2, width * 1.6, [-dir[1], dir[0]]);
    match arrow {
        Arrowhead::None => {}
        Arrowhead::Triangle => {
            let tip = add_scaled(pos, dir, len * 0.5);
            let base = add_scaled(pos, dir, -len * 0.5);
            subpaths.push(ring_to_subpath(&[
                tip,
                add_scaled(base, n, half_w),
                add_scaled(base, n, -half_w),
            ]));
        }
        Arrowhead::Open => {
            let base = add_scaled(pos, dir, -len);
            let wing = [
                add_scaled(base, n, half_w),
                pos,
                add_scaled(base, n, -half_w),
            ];
            let style = StrokeStyle {
                width,
                cap: LineCap::Round,
                join: LineJoin::Miter,
                ..StrokeStyle::default()
            };
            outline_run(&wing, false, width * 0.5, &style, tol, subpaths);
        }
        Arrowhead::Circle => {
            let r = half_w * 0.75;
            let steps = arc_steps(TAU, r, tol);
            let ring: Vec<[f32; 2]> = (0..steps)
                .map(|k| {
                    let ang = TAU * (k as f32 / steps as f32);
                    [pos[0] + r * ang.cos(), pos[1] + r * ang.sin()]
                })
                .collect();
            subpaths.push(ring_to_subpath(&ring));
        }
        Arrowhead::Diamond => subpaths.push(ring_to_subpath(&[
            add_scaled(pos, dir, len * 0.55),
            add_scaled(pos, n, half_w * 0.8),
            add_scaled(pos, dir, -len * 0.55),
            add_scaled(pos, n, -half_w * 0.8),
        ])),
    }
}

fn compute_miter(p: [f32; 2], o0: [f32; 2], o1: [f32; 2], hw: f32, limit: f32) -> Option<[f32; 2]> {
    let denom = 1.0 + o0[0] * o1[0] + o0[1] * o1[1];
    if denom <= 1e-5 {
        return None;
    }
    let scale = hw / denom;
    let mx = (o0[0] + o1[0]) * scale;
    let my = (o0[1] + o1[1]) * scale;
    (mx.hypot(my) / hw.max(1e-6) <= limit.max(1.0)).then_some([p[0] + mx, p[1] + my])
}

fn outer_angle_delta(a0: f32, a1: f32, side: f32) -> f32 {
    let mut delta = a1 - a0;
    while delta > PI {
        delta -= TAU;
    }
    while delta < -PI {
        delta += TAU;
    }
    if delta.abs() < 1e-5 || (delta.abs() - PI).abs() < 1e-4 {
        return if side < 0.0 { PI } else { -PI };
    }
    delta
}

fn arc_steps(angle: f32, radius: f32, tol: f32) -> usize {
    if radius <= 1e-5 || angle <= 1e-5 {
        return 1;
    }
    let cos_arg = (1.0 - (tol / radius).min(0.5)).clamp(-1.0, 1.0);
    let max_step = (2.0 * cos_arg.acos()).max(0.05);
    ((angle / max_step).ceil() as usize).clamp(2, 64)
}

fn ring_to_subpath(ring: &[[f32; 2]]) -> Subpath {
    Subpath::new(ring.iter().map(|&p| Anchor::corner(p)).collect(), true)
}

#[inline]
fn add_scaled(p: [f32; 2], v: [f32; 2], s: f32) -> [f32; 2] {
    [p[0] + v[0] * s, p[1] + v[1] * s]
}

#[inline]
fn hypot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
