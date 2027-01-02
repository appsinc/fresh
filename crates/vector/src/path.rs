//! Cubic Bezier vector path model, editing primitives, built-in shapes, and
//! compact lossless JSON serialization.

use std::f32::consts::PI;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Document property key storing an encoded [`VectorPath`].
pub const PROP_KEY: &str = "prop:path";
/// JSX attribute name storing an encoded [`VectorPath`] or SVG `d` string.
pub const ATTR_NAME: &str = "data-path";
/// Document property key storing an encoded [`crate::StrokeStyle`].
pub const STROKE_PROP_KEY: &str = "prop:stroke-style";

/// Cubic Bezier circular-arc handle factor: `4 * (sqrt(2) - 1) / 3`.
const KAPPA: f32 = 0.552_284_8;

/// Error returned when decoding a vector path, stroke style, or SVG `d` string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VectorError {
    /// Failed to decode JSON representation.
    InvalidJson(String),
    /// Failed to parse SVG path `d` syntax.
    InvalidSvgPath(String),
    /// Invalid or non-finite numeric value.
    InvalidValue(String),
}

impl fmt::Display for VectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "invalid vector json: {msg}"),
            Self::InvalidSvgPath(msg) => write!(f, "invalid svg path: {msg}"),
            Self::InvalidValue(msg) => write!(f, "invalid vector value: {msg}"),
        }
    }
}

impl std::error::Error for VectorError {}

/// Symmetry constraint governing an [`Anchor`]'s incoming and outgoing handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HandleMode {
    /// Sharp vertex with no tangent constraint between handles.
    #[default]
    Corner,
    /// Handles are collinear and equal in length on opposite sides of the anchor.
    Mirrored,
    /// Handles are collinear on opposite sides with independent lengths.
    Asymmetric,
    /// Handles move completely independently.
    Disconnected,
}

impl HandleMode {
    fn is_corner(&self) -> bool {
        *self == Self::Corner
    }
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

/// A single control anchor along a [`Subpath`].
///
/// `handle_in` and `handle_out` are stored as offsets relative to `pos` so
/// translating or mirroring an anchor preserves handle geometry cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub pos: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_in: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_out: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub corner_radius: f32,
    #[serde(default, skip_serializing_if = "HandleMode::is_corner")]
    pub mode: HandleMode,
}

impl Anchor {
    /// Create a sharp corner anchor with no curve handles.
    pub fn corner(pos: [f32; 2]) -> Self {
        Self {
            pos,
            handle_in: None,
            handle_out: None,
            corner_radius: 0.0,
            mode: HandleMode::Corner,
        }
    }

    /// Create a corner anchor with a per-vertex rounding radius.
    pub fn rounded(pos: [f32; 2], corner_radius: f32) -> Self {
        Self {
            pos,
            handle_in: None,
            handle_out: None,
            corner_radius: corner_radius.max(0.0),
            mode: HandleMode::Corner,
        }
    }

    /// Create a mirrored smooth anchor from its outgoing handle offset.
    pub fn smooth(pos: [f32; 2], handle_out: [f32; 2]) -> Self {
        Self {
            pos,
            handle_in: Some([-handle_out[0], -handle_out[1]]),
            handle_out: Some(handle_out),
            corner_radius: 0.0,
            mode: HandleMode::Mirrored,
        }
    }

    /// Create an anchor with explicit handle offsets and handle mode.
    pub fn cubic(
        pos: [f32; 2],
        handle_in: Option<[f32; 2]>,
        handle_out: Option<[f32; 2]>,
        mode: HandleMode,
    ) -> Self {
        Self {
            pos,
            handle_in,
            handle_out,
            corner_radius: 0.0,
            mode,
        }
    }

    /// Absolute canvas position of `handle_in`, if present.
    pub fn abs_handle_in(&self) -> Option<[f32; 2]> {
        self.handle_in
            .map(|h| [self.pos[0] + h[0], self.pos[1] + h[1]])
    }

    /// Absolute canvas position of `handle_out`, if present.
    pub fn abs_handle_out(&self) -> Option<[f32; 2]> {
        self.handle_out
            .map(|h| [self.pos[0] + h[0], self.pos[1] + h[1]])
    }
}

/// A single open or closed contour composed of cubic Bezier anchors.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Subpath {
    pub anchors: Vec<Anchor>,
    pub closed: bool,
}

impl Subpath {
    /// Construct a new subpath from anchors and closure flag.
    pub fn new(anchors: Vec<Anchor>, closed: bool) -> Self {
        Self { anchors, closed }
    }

    /// Returns `true` when the subpath contains no anchors.
    pub fn is_empty(&self) -> bool {
        self.anchors.is_empty()
    }
}

/// Winding rule used to classify interior vs exterior regions of a [`VectorPath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

impl FillRule {
    fn is_nonzero(&self) -> bool {
        *self == Self::NonZero
    }
}

/// Complete vector path consisting of one or more subpaths and a fill rule.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VectorPath {
    pub subpaths: Vec<Subpath>,
    #[serde(default, skip_serializing_if = "FillRule::is_nonzero")]
    pub fill_rule: FillRule,
}

impl VectorPath {
    /// Create an empty vector path with `FillRule::NonZero`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when no subpath contains any anchors.
    pub fn is_empty(&self) -> bool {
        self.subpaths.iter().all(Subpath::is_empty)
    }

    /// Tight axis-aligned bounding box `[min_x, min_y, width, height]` accounting
    /// for cubic Bezier extrema, or `None` if the path has no anchors.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut any = false;

        let mut include = |p: [f32; 2]| {
            if p[0].is_finite() && p[1].is_finite() {
                any = true;
                min_x = min_x.min(p[0]);
                min_y = min_y.min(p[1]);
                max_x = max_x.max(p[0]);
                max_y = max_y.max(p[1]);
            }
        };

        for sp in &self.subpaths {
            let n = sp.anchors.len();
            if n == 0 {
                continue;
            }
            for a in &sp.anchors {
                include(a.pos);
            }
            let seg_count = if sp.closed { n } else { n.saturating_sub(1) };
            for i in 0..seg_count {
                let a = &sp.anchors[i];
                let b = &sp.anchors[(i + 1) % n];
                if a.handle_out.is_none() && b.handle_in.is_none() {
                    continue;
                }
                let p0 = a.pos;
                let p1 = a.abs_handle_out().unwrap_or(p0);
                let p2 = b.abs_handle_in().unwrap_or(b.pos);
                let p3 = b.pos;
                for t in cubic_extrema_1d(p0[0], p1[0], p2[0], p3[0]) {
                    include(eval_cubic(p0, p1, p2, p3, t));
                }
                for t in cubic_extrema_1d(p0[1], p1[1], p2[1], p3[1]) {
                    include(eval_cubic(p0, p1, p2, p3, t));
                }
            }
        }

        if any {
            Some([
                min_x,
                min_y,
                (max_x - min_x).max(0.0),
                (max_y - min_y).max(0.0),
            ])
        } else {
            None
        }
    }

    /// Translate every anchor by `(dx, dy)`. Relative handles stay invariant.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        for sp in &mut self.subpaths {
            for a in &mut sp.anchors {
                a.pos[0] += dx;
                a.pos[1] += dy;
            }
        }
    }

    /// Scale all anchors, handles, and corner radii by `(sx, sy)` around the origin.
    pub fn scale(&mut self, sx: f32, sy: f32) {
        if !sx.is_finite() || !sy.is_finite() {
            return;
        }
        let r_scale = sx.abs().min(sy.abs());
        for sp in &mut self.subpaths {
            for a in &mut sp.anchors {
                a.pos[0] *= sx;
                a.pos[1] *= sy;
                if let Some(h) = &mut a.handle_in {
                    h[0] *= sx;
                    h[1] *= sy;
                }
                if let Some(h) = &mut a.handle_out {
                    h[0] *= sx;
                    h[1] *= sy;
                }
                a.corner_radius *= r_scale;
            }
        }
    }

    /// Move an anchor to a new absolute position `pos`.
    pub fn move_anchor(&mut self, subpath: usize, index: usize, pos: [f32; 2]) -> bool {
        if !pos[0].is_finite() || !pos[1].is_finite() {
            return false;
        }
        let Some(anchor) = self
            .subpaths
            .get_mut(subpath)
            .and_then(|sp| sp.anchors.get_mut(index))
        else {
            return false;
        };
        anchor.pos = pos;
        true
    }

    /// Move an anchor's incoming or outgoing relative handle offset, enforcing
    /// [`HandleMode::Mirrored`] and [`HandleMode::Asymmetric`] symmetry rules.
    pub fn move_handle(
        &mut self,
        subpath: usize,
        index: usize,
        is_out: bool,
        offset: [f32; 2],
    ) -> bool {
        if !offset[0].is_finite() || !offset[1].is_finite() {
            return false;
        }
        let Some(anchor) = self
            .subpaths
            .get_mut(subpath)
            .and_then(|sp| sp.anchors.get_mut(index))
        else {
            return false;
        };

        let (primary, opposite) = if is_out {
            (&mut anchor.handle_out, &mut anchor.handle_in)
        } else {
            (&mut anchor.handle_in, &mut anchor.handle_out)
        };
        *primary = Some(offset);

        match anchor.mode {
            HandleMode::Mirrored => {
                *opposite = Some([-offset[0], -offset[1]]);
            }
            HandleMode::Asymmetric => {
                let len_new = offset[0].hypot(offset[1]);
                if len_new > 1e-6
                    && let Some(opp) = *opposite
                {
                    let len_opp = opp[0].hypot(opp[1]);
                    if len_opp > 1e-6 {
                        let scale = -len_opp / len_new;
                        *opposite = Some([offset[0] * scale, offset[1] * scale]);
                    }
                }
            }
            HandleMode::Corner | HandleMode::Disconnected => {}
        }
        true
    }

    /// Toggle an anchor between sharp `Corner` and smooth `Mirrored`, synthesizing
    /// tangent handles from neighboring anchors when switching to smooth.
    pub fn toggle_smooth(&mut self, subpath: usize, index: usize) -> bool {
        let Some(sp) = self.subpaths.get_mut(subpath) else {
            return false;
        };
        let n = sp.anchors.len();
        if index >= n {
            return false;
        }
        let is_sharp = sp.anchors[index].mode == HandleMode::Corner
            && sp.anchors[index].handle_in.is_none()
            && sp.anchors[index].handle_out.is_none();

        if !is_sharp && sp.anchors[index].mode != HandleMode::Corner {
            let a = &mut sp.anchors[index];
            a.mode = HandleMode::Corner;
            a.handle_in = None;
            a.handle_out = None;
            return true;
        }
        if !is_sharp {
            // Corner mode with stray handles -> clear to pure sharp corner.
            let a = &mut sp.anchors[index];
            a.handle_in = None;
            a.handle_out = None;
            return true;
        }

        let pos = sp.anchors[index].pos;
        let prev = if index > 0 {
            Some(sp.anchors[index - 1].pos)
        } else if sp.closed && n >= 2 {
            Some(sp.anchors[n - 1].pos)
        } else {
            None
        };
        let next = if index + 1 < n {
            Some(sp.anchors[index + 1].pos)
        } else if sp.closed && n >= 2 {
            Some(sp.anchors[0].pos)
        } else {
            None
        };

        let tangent = match (prev, next) {
            (Some(p), Some(q)) => {
                let dx = q[0] - p[0];
                let dy = q[1] - p[1];
                let d = dx.hypot(dy);
                let leg_in = (pos[0] - p[0]).hypot(pos[1] - p[1]);
                let leg_out = (q[0] - pos[0]).hypot(q[1] - pos[1]);
                let handle_len = leg_in.min(leg_out) / 3.0;
                if d > 1e-6 && handle_len > 1e-6 {
                    [dx / d * handle_len, dy / d * handle_len]
                } else {
                    [0.0, 0.0]
                }
            }
            (None, Some(q)) => [(q[0] - pos[0]) / 3.0, (q[1] - pos[1]) / 3.0],
            (Some(p), None) => [(pos[0] - p[0]) / 3.0, (pos[1] - p[1]) / 3.0],
            (None, None) => [0.0, 0.0],
        };

        let a = &mut sp.anchors[index];
        a.mode = HandleMode::Mirrored;
        a.handle_out = Some(tangent);
        a.handle_in = Some([-tangent[0], -tangent[1]]);
        true
    }

    /// Insert an anchor at `index` within `subpath`.
    pub fn insert_anchor(&mut self, subpath: usize, index: usize, anchor: Anchor) -> bool {
        let Some(sp) = self.subpaths.get_mut(subpath) else {
            return false;
        };
        if index > sp.anchors.len() {
            return false;
        }
        sp.anchors.insert(index, anchor);
        true
    }

    /// Remove the anchor at `index` within `subpath`.
    pub fn remove_anchor(&mut self, subpath: usize, index: usize) -> bool {
        let Some(sp) = self.subpaths.get_mut(subpath) else {
            return false;
        };
        if index >= sp.anchors.len() {
            return false;
        }
        sp.anchors.remove(index);
        true
    }

    /// Construct a rectangle in `[0..w] x [0..h]` with optional uniform corner radius `r`.
    pub fn rect(w: f32, h: f32, r: f32) -> Self {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
        if r <= 1e-4 {
            return Self {
                subpaths: vec![Subpath::new(
                    vec![
                        Anchor::corner([0.0, 0.0]),
                        Anchor::corner([w, 0.0]),
                        Anchor::corner([w, h]),
                        Anchor::corner([0.0, h]),
                    ],
                    true,
                )],
                fill_rule: FillRule::NonZero,
            };
        }
        if (w - 2.0 * r).abs() <= 1e-4 && (h - 2.0 * r).abs() <= 1e-4 {
            return Self::ellipse(w, h);
        }
        let k = r * KAPPA;
        let anchors = vec![
            Anchor::cubic([r, 0.0], Some([-k, 0.0]), None, HandleMode::Disconnected),
            Anchor::cubic([w - r, 0.0], None, Some([k, 0.0]), HandleMode::Disconnected),
            Anchor::cubic([w, r], Some([0.0, -k]), None, HandleMode::Disconnected),
            Anchor::cubic([w, h - r], None, Some([0.0, k]), HandleMode::Disconnected),
            Anchor::cubic([w - r, h], Some([k, 0.0]), None, HandleMode::Disconnected),
            Anchor::cubic([r, h], None, Some([-k, 0.0]), HandleMode::Disconnected),
            Anchor::cubic([0.0, h - r], Some([0.0, k]), None, HandleMode::Disconnected),
            Anchor::cubic([0.0, r], None, Some([0.0, -k]), HandleMode::Disconnected),
        ];
        Self {
            subpaths: vec![Subpath::new(anchors, true)],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Construct a 4-anchor cubic Bezier ellipse in `[0..w] x [0..h]`.
    pub fn ellipse(w: f32, h: f32) -> Self {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let rx = w * 0.5;
        let ry = h * 0.5;
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;
        Self {
            subpaths: vec![Subpath::new(
                vec![
                    Anchor::smooth([rx, 0.0], [kx, 0.0]),
                    Anchor::smooth([w, ry], [0.0, ky]),
                    Anchor::smooth([rx, h], [-kx, 0.0]),
                    Anchor::smooth([0.0, ry], [0.0, -ky]),
                ],
                true,
            )],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Construct a regular `sides`-gon inscribed in `[0..w] x [0..h]`.
    pub fn polygon(sides: usize, w: f32, h: f32) -> Self {
        let sides = sides.max(3);
        let cx = w.max(0.0) * 0.5;
        let cy = h.max(0.0) * 0.5;
        let mut anchors = Vec::with_capacity(sides);
        for i in 0..sides {
            let angle = -PI * 0.5 + 2.0 * PI * (i as f32) / (sides as f32);
            anchors.push(Anchor::corner([
                cx + cx * angle.cos(),
                cy + cy * angle.sin(),
            ]));
        }
        Self {
            subpaths: vec![Subpath::new(anchors, true)],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Construct a symmetric star with `points` outer tips in `[0..w] x [0..h]`.
    pub fn star(points: usize, w: f32, h: f32, inner_ratio: f32) -> Self {
        let points = points.max(2);
        let ratio = inner_ratio.clamp(0.05, 0.99);
        let cx = w.max(0.0) * 0.5;
        let cy = h.max(0.0) * 0.5;
        let total = points * 2;
        let mut anchors = Vec::with_capacity(total);
        for i in 0..total {
            let angle = -PI * 0.5 + PI * (i as f32) / (points as f32);
            let scale = if i.is_multiple_of(2) { 1.0 } else { ratio };
            anchors.push(Anchor::corner([
                cx + cx * scale * angle.cos(),
                cy + cy * scale * angle.sin(),
            ]));
        }
        Self {
            subpaths: vec![Subpath::new(anchors, true)],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Construct a smooth open sine-like cubic Bezier wave across `[0..w] x [0..h]`.
    pub fn wave(w: f32, h: f32) -> Self {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let mid_y = h * 0.5;
        let dx = w * 0.09;
        let dy = h * 0.28;
        let anchors = vec![
            Anchor::cubic(
                [0.0, mid_y],
                None,
                Some([dx, -dy]),
                HandleMode::Disconnected,
            ),
            Anchor::smooth([w * 0.25, 0.0], [dx, 0.0]),
            Anchor::smooth([w * 0.5, mid_y], [dx, dy]),
            Anchor::smooth([w * 0.75, h], [dx, 0.0]),
            Anchor::cubic([w, mid_y], Some([-dx, dy]), None, HandleMode::Disconnected),
        ];
        Self {
            subpaths: vec![Subpath::new(anchors, false)],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Construct a smooth closed heart shape fitting inside `[0..w] x [0..h]`.
    pub fn heart(w: f32, h: f32) -> Self {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let anchors = vec![
            // Top center cleft
            Anchor::cubic(
                [0.5 * w, 0.24 * h],
                Some([-0.06 * w, -0.22 * h]),
                Some([0.06 * w, -0.22 * h]),
                HandleMode::Disconnected,
            ),
            // Right lobe peak
            Anchor::smooth([0.82 * w, 0.05 * h], [0.16 * w, 0.04 * h]),
            // Right side cheek
            Anchor::cubic(
                [w, 0.36 * h],
                Some([0.0, -0.14 * h]),
                Some([0.0, 0.24 * h]),
                HandleMode::Asymmetric,
            ),
            // Bottom point
            Anchor::cubic(
                [0.5 * w, h],
                Some([0.22 * w, -0.16 * h]),
                Some([-0.22 * w, -0.16 * h]),
                HandleMode::Disconnected,
            ),
            // Left side cheek
            Anchor::cubic(
                [0.0, 0.36 * h],
                Some([0.0, 0.24 * h]),
                Some([0.0, -0.14 * h]),
                HandleMode::Asymmetric,
            ),
            // Left lobe peak
            Anchor::smooth([0.18 * w, 0.05 * h], [0.16 * w, -0.04 * h]),
        ];
        Self {
            subpaths: vec![Subpath::new(anchors, true)],
            fill_rule: FillRule::NonZero,
        }
    }

    /// Encode this path as compact lossless JSON.
    pub fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Decode a [`VectorPath`] from compact JSON produced by [`VectorPath::encode`].
    pub fn decode(raw: &str) -> Result<Self, VectorError> {
        let path: Self =
            serde_json::from_str(raw).map_err(|e| VectorError::InvalidJson(e.to_string()))?;
        for sp in &path.subpaths {
            for a in &sp.anchors {
                if !a.pos[0].is_finite()
                    || !a.pos[1].is_finite()
                    || !a.corner_radius.is_finite()
                    || a.corner_radius < 0.0
                {
                    return Err(VectorError::InvalidValue(
                        "non-finite anchor coordinates or negative corner radius".to_string(),
                    ));
                }
                for h in [a.handle_in, a.handle_out].into_iter().flatten() {
                    if !h[0].is_finite() || !h[1].is_finite() {
                        return Err(VectorError::InvalidValue(
                            "non-finite handle offset".to_string(),
                        ));
                    }
                }
            }
        }
        Ok(path)
    }
}

pub(crate) fn eval_cubic(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;
    let w0 = mt2 * mt;
    let w1 = 3.0 * mt2 * t;
    let w2 = 3.0 * mt * t2;
    let w3 = t2 * t;
    [
        w0 * p0[0] + w1 * p1[0] + w2 * p2[0] + w3 * p3[0],
        w0 * p0[1] + w1 * p1[1] + w2 * p2[1] + w3 * p3[1],
    ]
}

fn cubic_extrema_1d(p0: f32, p1: f32, p2: f32, p3: f32) -> Vec<f32> {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let mut roots = Vec::with_capacity(2);
    if a.abs() < 1e-7 {
        if b.abs() > 1e-7 {
            let t = -c / b;
            if t > 0.0 && t < 1.0 {
                roots.push(t);
            }
        }
        return roots;
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return roots;
    }
    let sq = disc.sqrt();
    for t in [(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)] {
        if t > 0.0 && t < 1.0 {
            roots.push(t);
        }
    }
    roots
}
