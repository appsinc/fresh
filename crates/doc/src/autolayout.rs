//! Convert-to-auto-layout: absolute boxes in, a flex plan out (0047, D-102).
//!
//! An imported or hand-drawn frame whose children are absolutely positioned
//! carries the *picture* of a layout without the layout. This module infers
//! the flex frame that would draw the same picture: direction, gap, padding,
//! alignment, child order, and nested bands where the children cluster into
//! rows-of-columns: and it **refuses** rather than produce a frame that
//! re-solves somewhere else. The quality bar is stated as a constant: a plan
//! whose predicted drift exceeds [`MAX_DRIFT`] is not returned.
//!
//! **Pure geometry.** The input is a tree of boxes, so the same engine serves
//! the desktop (solved rectangles), MCP (boxes read back out of classes) and
//! the importers (boxes straight off the source file), and it is testable
//! with hand-computed fixtures. Nothing here solves layout; it *predicts*
//! what the one engine we drive will solve, and the client's re-solve tests
//! hold it to that prediction.

use alloc::string::String;
use alloc::vec::Vec;

use crate::layout::{Align, Axis, spacing_utility};
use crate::theme::Theme;

/// The refusal threshold: the largest predicted drift, in pixels, a plan may
/// carry. Above it the conversion refuses with the number, because a frame
/// that moves its content is worse than a frame left absolute.
///
/// Gap jitter has no gate of its own: jittered gaps are planned with the
/// median and the jitter surfaces as drift, so ±2px of jitter is tolerated
/// exactly as far as it keeps the boxes within ±2px.
pub const MAX_DRIFT: f32 = 2.0;

/// How much two boxes may overlap along an axis and still count as a clean
/// run: half a pixel of anti-aliasing slop, not a design decision.
const SLOP: f32 = 0.5;

/// One node's solved box, absolute in any one consistent space.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Whether this node is absolutely positioned inside its parent. Only
    /// frames whose children are all absolute are converted.
    pub absolute: bool,
    pub children: Vec<Item>,
}

/// Why a frame could not be converted.
#[derive(Debug, Clone, PartialEq)]
pub enum Refuse {
    /// No children: there is nothing to infer a layout from.
    Empty,
    /// Some children are already in flow, so the frame is half a layout
    /// already and a guess would fight it.
    Mixed,
    /// The boxes overlap in both axes and no banding explains them: a
    /// collage, not a layout.
    Overlap,
    /// A plan exists but its boxes would move further than [`MAX_DRIFT`].
    Drift(f32),
}

impl core::fmt::Display for Refuse {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Empty => write!(f, "the frame has no children to lay out"),
            Self::Mixed => write!(f, "some children are already in flow"),
            Self::Overlap => write!(f, "the children overlap; no row or column explains them"),
            Self::Drift(px) => write!(
                f,
                "converting would move content {px:.1}px, above the {MAX_DRIFT}px limit"
            ),
        }
    }
}

/// A member of a converted frame's final child order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Member {
    /// An existing child, by id.
    Node(u64),
    /// A new wrapper frame: an index into [`Plan::bands`].
    Band(usize),
}

/// A wrapper frame the plan inserts: one band of children that cluster into
/// a row inside a column, or the reverse.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// What the wrapper is named in the layer list.
    pub name: &'static str,
    /// The wrapper's whole class string: it is a new node, so there is
    /// nothing to merge with.
    pub class: String,
    /// Existing children it takes, in order.
    pub members: Vec<u64>,
}

/// One frame's conversion: the utilities to merge into its class, the final
/// child order, and which children lose their position classes.
#[derive(Debug, Clone, PartialEq)]
pub struct FramePlan {
    pub frame: u64,
    /// Utilities to merge into the frame's class list: `flex`, the
    /// direction, gap, padding and alignment.
    pub utilities: Vec<String>,
    /// Every direct child and band, in main-axis order.
    pub order: Vec<Member>,
    /// Direct children whose position families must be stripped.
    pub strip: Vec<u64>,
}

/// The whole conversion: every converted frame, the wrappers, the fidelity.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Outermost frame first; nested frames after it.
    pub frames: Vec<FramePlan>,
    /// Wrapper frames, indexed by [`Member::Band`].
    pub bands: Vec<Band>,
    /// The fidelity score: the largest predicted movement of any box, px.
    pub drift: f32,
    /// Predicted post-solve boxes, absolute, for every child the plan
    /// touches: what a preview draws as ghost outlines.
    pub ghosts: Vec<[f32; 4]>,
    /// Nested frames that were left alone because their own conversion
    /// refused. The parent plan still stands.
    pub skipped: Vec<u64>,
}

/// The class position families a converted child sheds.
pub const POSITION_FAMILIES: [&str; 8] = [
    "absolute", "left-", "top-", "right-", "bottom-", "inset-", "inset-x-", "inset-y-",
];

/// Plan the conversion of `frame` and every nested frame whose children are
/// also all absolute.
///
/// # Errors
/// A [`Refuse`] naming why the *root* frame cannot convert. A nested frame
/// that refuses is skipped and listed, never fatal.
pub fn plan(frame: &Item, theme: &Theme) -> Result<Plan, Refuse> {
    let mut out = Plan {
        frames: Vec::new(),
        bands: Vec::new(),
        drift: 0.0,
        ghosts: Vec::new(),
        skipped: Vec::new(),
    };
    convert(frame, theme, &mut out)?;
    descend(frame, theme, &mut out);
    Ok(out)
}

/// Try every nested frame under `frame` whose children are all absolute.
///
/// When a nested frame refuses (`Overlap` or `Drift`), [`convert`] leaves
/// `out` untouched and this function records `child.id` in `out.skipped`
/// rather than failing the root plan. It still descends into `child`'s own
/// children so a convertible grandchild inside a skipped frame is not lost.
fn descend(frame: &Item, theme: &Theme, out: &mut Plan) {
    for child in &frame.children {
        if !child.children.is_empty() && child.children.iter().all(|c| c.absolute) {
            if convert(child, theme, out).is_err() {
                out.skipped.push(child.id);
            }
            descend(child, theme, out);
        }
    }
}

/// A box relative to the frame being converted.
#[derive(Debug, Clone, Copy)]
struct Boxed {
    id: u64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Boxed {
    const fn start(&self, axis: Axis) -> f32 {
        if axis.is_horizontal() { self.x } else { self.y }
    }
    const fn size(&self, axis: Axis) -> f32 {
        if axis.is_horizontal() { self.w } else { self.h }
    }
    const fn cross_start(&self, axis: Axis) -> f32 {
        if axis.is_horizontal() { self.y } else { self.x }
    }
    const fn cross_size(&self, axis: Axis) -> f32 {
        if axis.is_horizontal() { self.h } else { self.w }
    }
}

/// Quantise to half a pixel: class strings are read by people, and a
/// `gap-[11.999998px]` is a solver artefact, not a design token.
fn q(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

/// Whether the boxes form one clean run along `axis`: sorted by their start,
/// no two overlap beyond [`SLOP`].
fn clean_run(boxes: &[Boxed], axis: Axis) -> bool {
    let mut sorted: Vec<&Boxed> = boxes.iter().collect();
    sorted.sort_by(|a, b| a.start(axis).total_cmp(&b.start(axis)));
    sorted
        .windows(2)
        .all(|pair| pair[1].start(axis) >= pair[0].start(axis) + pair[0].size(axis) - SLOP)
}

/// Cluster boxes into bands along `axis`: maximal groups whose intervals
/// overlap. Returns index groups in axis order, members still unordered.
fn bands_along(boxes: &[Boxed], axis: Axis) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| boxes[*a].start(axis).total_cmp(&boxes[*b].start(axis)));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut reach = f32::MIN;
    for index in order {
        let b = &boxes[index];
        if b.start(axis) >= reach - SLOP || groups.is_empty() {
            groups.push(Vec::new());
            reach = b.start(axis) + b.size(axis);
        } else {
            reach = reach.max(b.start(axis) + b.size(axis));
        }
        groups
            .last_mut()
            .expect("a group was just pushed")
            .push(index);
    }
    groups
}

/// The union box of a group.
fn union(boxes: &[Boxed], group: &[usize], id: u64) -> Boxed {
    let mut x0 = f32::MAX;
    let mut y0 = f32::MAX;
    let mut x1 = f32::MIN;
    let mut y1 = f32::MIN;
    for &i in group {
        x0 = x0.min(boxes[i].x);
        y0 = y0.min(boxes[i].y);
        x1 = x1.max(boxes[i].x + boxes[i].w);
        y1 = y1.max(boxes[i].y + boxes[i].h);
    }
    Boxed {
        id,
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// How the children arrange: the main axis, and index groups in main order.
/// Every group of one is a plain child; a larger group becomes a band.
fn arrange(boxes: &[Boxed]) -> Result<(Axis, Vec<Vec<usize>>), Refuse> {
    let singles = |axis: Axis| {
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by(|a, b| boxes[*a].start(axis).total_cmp(&boxes[*b].start(axis)));
        order.into_iter().map(|i| alloc::vec![i]).collect()
    };
    if boxes.len() == 1 {
        return Ok((Axis::Row, singles(Axis::Row)));
    }
    let row = clean_run(boxes, Axis::Row);
    let column = clean_run(boxes, Axis::Column);
    match (row, column) {
        // Both disjoint is a diagonal; the wider spread wins, and a tie is a
        // row because a row is CSS's own default.
        (true, true) => {
            let span = |axis: Axis| {
                let lo = boxes.iter().map(|b| b.start(axis)).fold(f32::MAX, f32::min);
                let hi = boxes
                    .iter()
                    .map(|b| b.start(axis) + b.size(axis))
                    .fold(f32::MIN, f32::max);
                hi - lo
            };
            let axis = if span(Axis::Row) >= span(Axis::Column) {
                Axis::Row
            } else {
                Axis::Column
            };
            Ok((axis, singles(axis)))
        }
        (true, false) => Ok((Axis::Row, singles(Axis::Row))),
        (false, true) => Ok((Axis::Column, singles(Axis::Column))),
        // Neither: the children may still cluster into bands: rows stacked
        // in a column first, since that is how interfaces usually read.
        (false, false) => {
            for outer in [Axis::Column, Axis::Row] {
                let cross = if outer.is_horizontal() {
                    Axis::Column
                } else {
                    Axis::Row
                };
                let groups = bands_along(boxes, outer);
                let banded = groups.len() >= 2
                    && groups.iter().all(|g| {
                        let members: Vec<Boxed> = g.iter().map(|&i| boxes[i]).collect();
                        members.len() == 1 || clean_run(&members, cross)
                    });
                if banded {
                    return Ok((outer, groups));
                }
            }
            Err(Refuse::Overlap)
        }
    }
}

/// The gap a run of boxes keeps along `axis`: the median of the spacings,
/// which is what lets ±2px of jitter read as one gap.
fn gap_of(boxes: &[&Boxed], axis: Axis) -> f32 {
    if boxes.len() < 2 {
        return 0.0;
    }
    let mut gaps: Vec<f32> = boxes
        .windows(2)
        .map(|pair| pair[1].start(axis) - (pair[0].start(axis) + pair[0].size(axis)))
        .collect();
    gaps.sort_by(f32::total_cmp);
    let mid = gaps.len() / 2;
    let median = if gaps.len().is_multiple_of(2) {
        f32::midpoint(gaps[mid - 1], gaps[mid])
    } else {
        gaps[mid]
    };
    q(median).max(0.0)
}

/// The cross-axis alignment that best explains the members, and the largest
/// residual it leaves. `stretch` is never chosen (children keep their sizes)
/// and `baseline` needs glyph metrics a box does not carry.
fn align_of(members: &[&Boxed], axis: Axis, cross_size: f32, pads: (f32, f32)) -> (Align, f32) {
    let (lead, tail) = pads;
    let content = cross_size - lead - tail;
    let residual = |predict: &dyn Fn(&Boxed) -> f32| {
        members
            .iter()
            .map(|m| (m.cross_start(axis) - predict(m)).abs())
            .fold(0.0, f32::max)
    };
    let start = residual(&|_| lead);
    let center = residual(&|m| lead + (content - m.cross_size(axis)) / 2.0);
    let end = residual(&|m| cross_size - tail - m.cross_size(axis));
    if start <= center && start <= end {
        (Align::Start, start)
    } else if center <= end {
        (Align::Center, center)
    } else {
        (Align::End, end)
    }
}

/// One run's inferred geometry, shared by frames and bands.
struct Run {
    gap: f32,
    pads: [f32; 4],
    align: Align,
    /// Predicted relative box per member, in the members' order.
    predicted: Vec<[f32; 4]>,
    drift: f32,
}

/// Infer a run: members in main order inside a `w` by `h` box, with or
/// without padding (a band's box is the union, so its padding is zero).
fn infer(members: &[&Boxed], axis: Axis, w: f32, h: f32, padded: bool) -> Run {
    let pads = if padded {
        let left = members.iter().map(|m| m.x).fold(f32::MAX, f32::min);
        let top = members.iter().map(|m| m.y).fold(f32::MAX, f32::min);
        let right = w - members.iter().map(|m| m.x + m.w).fold(f32::MIN, f32::max);
        let bottom = h - members.iter().map(|m| m.y + m.h).fold(f32::MIN, f32::max);
        [
            q(top).max(0.0),
            q(right).max(0.0),
            q(bottom).max(0.0),
            q(left).max(0.0),
        ]
    } else {
        [0.0; 4]
    };
    let gap = gap_of(members, axis);
    let (main_lead, cross_size, cross_pads) = if axis.is_horizontal() {
        (pads[3], h, (pads[0], pads[2]))
    } else {
        (pads[0], w, (pads[3], pads[1]))
    };
    let (align, cross_residual) = align_of(members, axis, cross_size, cross_pads);
    let content = cross_size - cross_pads.0 - cross_pads.1;

    let mut predicted = Vec::with_capacity(members.len());
    let mut drift = cross_residual;
    let mut at = main_lead;
    for member in members {
        let cross = match align {
            Align::Center => cross_pads.0 + (content - member.cross_size(axis)) / 2.0,
            Align::End => cross_size - cross_pads.1 - member.cross_size(axis),
            _ => cross_pads.0,
        };
        let (px, py) = if axis.is_horizontal() {
            (at, cross)
        } else {
            (cross, at)
        };
        drift = drift.max((px - member.x).abs()).max((py - member.y).abs());
        predicted.push([px, py, member.w, member.h]);
        at += member.size(axis) + gap;
    }
    Run {
        gap,
        pads,
        align,
        predicted,
        drift,
    }
}

/// The utilities a run writes on its container.
fn utilities(axis: Axis, run: &Run, theme: &Theme) -> Vec<String> {
    let mut out = alloc::vec![String::from("flex"), String::from(axis.utility())];
    if run.gap > 0.0 {
        out.push(spacing_utility("gap", run.gap, theme));
    }
    let [top, right, bottom, left] = run.pads;
    if top == right && right == bottom && bottom == left {
        if top > 0.0 {
            out.push(spacing_utility("p", top, theme));
        }
    } else {
        for (pair, lead, tail, a, b) in [
            ("py", "pt", "pb", top, bottom),
            ("px", "pl", "pr", left, right),
        ] {
            if a == b {
                if a > 0.0 {
                    out.push(spacing_utility(pair, a, theme));
                }
            } else {
                if a > 0.0 {
                    out.push(spacing_utility(lead, a, theme));
                }
                if b > 0.0 {
                    out.push(spacing_utility(tail, b, theme));
                }
            }
        }
    }
    out.push(String::from(run.align.utility()));
    out
}

/// Convert one frame, appending to the plan. Children keep their own sizing
/// classes: a box that did not move and did not resize is the whole contract,
/// and hug versus fixed cannot be told apart from geometry, so what the child
/// already says stands.
fn convert(frame: &Item, theme: &Theme, out: &mut Plan) -> Result<(), Refuse> {
    if frame.children.is_empty() {
        return Err(Refuse::Empty);
    }
    if frame.children.iter().any(|c| !c.absolute) {
        return Err(Refuse::Mixed);
    }
    let boxes: Vec<Boxed> = frame
        .children
        .iter()
        .map(|c| Boxed {
            id: c.id,
            x: c.x - frame.x,
            y: c.y - frame.y,
            w: c.w,
            h: c.h,
        })
        .collect();
    let (axis, mut groups) = arrange(&boxes)?;
    let cross = if axis.is_horizontal() {
        Axis::Column
    } else {
        Axis::Row
    };
    // Members within a band run along the cross axis; order them so.
    for group in &mut groups {
        group.sort_by(|a, b| boxes[*a].start(cross).total_cmp(&boxes[*b].start(cross)));
    }

    // The outer run sees each band as one box: its union.
    let outer_boxes: Vec<Boxed> = groups.iter().map(|group| union(&boxes, group, 0)).collect();
    let members: Vec<&Boxed> = outer_boxes.iter().collect();
    let outer = infer(&members, axis, frame.w, frame.h, true);
    let mut drift = outer.drift;

    let mut order = Vec::with_capacity(groups.len());
    let mut bands = Vec::new();
    let mut ghosts = Vec::new();
    let base_band = out.bands.len();
    for (group, slot) in groups.iter().zip(&outer.predicted) {
        if let [only] = group.as_slice() {
            order.push(Member::Node(boxes[*only].id));
            ghosts.push([frame.x + slot[0], frame.y + slot[1], slot[2], slot[3]]);
            continue;
        }
        // A band: infer its inner run against the union box, then place the
        // inner predictions inside the band's own predicted slot.
        let inner_members: Vec<&Boxed> = group.iter().map(|&i| &boxes[i]).collect();
        let band_box = union(&boxes, group, 0);
        let rel: Vec<Boxed> = inner_members
            .iter()
            .map(|m| Boxed {
                id: m.id,
                x: m.x - band_box.x,
                y: m.y - band_box.y,
                w: m.w,
                h: m.h,
            })
            .collect();
        let rel_refs: Vec<&Boxed> = rel.iter().collect();
        let inner = infer(&rel_refs, cross, band_box.w, band_box.h, false);
        drift = drift.max(inner.drift);
        ghosts.push([frame.x + slot[0], frame.y + slot[1], slot[2], slot[3]]);
        for (member, at) in rel.iter().zip(&inner.predicted) {
            ghosts.push([
                frame.x + slot[0] + at[0],
                frame.y + slot[1] + at[1],
                member.w,
                member.h,
            ]);
        }
        let class = utilities(cross, &inner, theme).join(" ");
        order.push(Member::Band(base_band + bands.len()));
        bands.push(Band {
            name: if cross.is_horizontal() {
                "Row"
            } else {
                "Column"
            },
            class,
            members: rel.iter().map(|m| m.id).collect(),
        });
    }

    if drift > MAX_DRIFT {
        return Err(Refuse::Drift(drift));
    }

    out.bands.extend(bands);
    out.frames.push(FramePlan {
        frame: frame.id,
        utilities: utilities(axis, &outer, theme),
        order,
        strip: boxes.iter().map(|b| b.id).collect(),
    });
    out.ghosts.extend(ghosts);
    out.drift = out.drift.max(drift);
    Ok(())
}

#[cfg(test)]
#[path = "autolayout_tests.rs"]
mod tests;
