//! Rotation: the `rotate-*` family read, composed down the tree, and written.
//!
//! Three parts of one feature, kept in one module because they have to agree:
//! [`degrees_of`] reads the class the document carries, [`spins`] composes it
//! into the angle and centre the canvas, the hit test and the selection chrome
//! all share, and [`class_for`] serialises a gesture's result back into the
//! same family. A canvas that painted by one convention and hit-tested by
//! another would miss the very pixels it just drew.
//!
//! **Degrees in the document, radians on the GPU.** The class is what a person
//! reads, so everything up to the instance stream speaks degrees; a
//! [`Spin::angle`] is the one radian value, because it exists to be written
//! into the instance word the vertex shader reads.
//!
//! **A child of a rotated frame rotates with it.** The layout solver knows
//! nothing of rotation, so every solved rectangle is axis-aligned; rotation is
//! a post-transform, composed parent-first. The composition stays a rotation
//! plus a translation, never a general matrix: each node's own rotation is
//! about its own solved centre, and an ancestor's rigid map carries that
//! centre to where it finally lands.

use std::collections::HashMap;

use crdt::NodeId;
use doc::theme::Theme;

use crate::document_scene::INSET;

/// The fixed `rotate-*` steps Tailwind names. A gesture that lands on one of
/// these writes the name, so a hand-rotated 45 serialises exactly as a
/// hand-written `rotate-45` would.
const SCALE: &[u16] = &[1, 2, 3, 6, 12, 45, 90, 180];

/// The degrees a single `rotate-*` utility declares, if it is one.
///
/// Reads the three spellings the subset accepts: the scale (`rotate-45`), its
/// negation (`-rotate-45`), and the arbitrary form (`rotate-[33.5deg]`, whose
/// value may itself be signed). Anything else is `None`, including other
/// utilities that merely start with the letters.
pub(crate) fn degrees_of(utility: &str) -> Option<f32> {
    let (negative, body) = match utility.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, utility),
    };
    let value = body.strip_prefix("rotate-")?;
    let degrees = if let Some(inner) = value.strip_prefix('[') {
        inner.strip_suffix("deg]")?.parse::<f32>().ok()?
    } else {
        // The parser accepted a bare non-negative integer; anything else in
        // this position is a class the subset would have rejected.
        value.parse::<u32>().ok().map(|n| n as f32)?
    };
    Some(if negative { -degrees } else { degrees })
}

/// The rotation an already-resolved class list declares, in degrees.
///
/// Last wins, like `paint::from_classes`: the list is canonically ordered and
/// conflicts are merged on the way in, so there is normally one.
pub(crate) fn from_classes(classes: &doc::class::ClassList) -> f32 {
    classes
        .accepted()
        .iter()
        .filter_map(|class| degrees_of(&class.utility))
        .next_back()
        .unwrap_or(0.0)
}

/// A node's own declared rotation, in degrees, in the mode in force.
pub(crate) fn own_degrees(
    editor: &client::Editor,
    node: NodeId,
    active: doc::resolve::Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> f32 {
    from_classes(&client::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// An angle wrapped into `(-180, 180]` degrees.
///
/// The class serialises the wrapped value because `rotate-[370deg]` and
/// `rotate-[10deg]` are the same picture, and a gesture that kept counting
/// past a full turn would write a number no inspector field wants to show.
pub(crate) fn normalise(degrees: f32) -> f32 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped > 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

/// The class a rotation serialises as, or `None` for no rotation at all.
///
/// Normalised to one decimal, which is the most a drag can honestly claim.
/// A value landing exactly on the fixed scale writes the scale name
/// (`rotate-45`, `-rotate-45`); any other value writes the arbitrary form
/// with the sign inside the brackets, where the subset accepts it.
pub(crate) fn class_for(degrees: f32) -> Option<String> {
    let tenths = (normalise(degrees) * 10.0).round() / 10.0;
    if tenths.abs() < f32::EPSILON {
        return None;
    }
    let abs = tenths.abs();
    if abs.fract() < f32::EPSILON && SCALE.contains(&(abs as u16)) {
        let name = abs as u16;
        return Some(if tenths < 0.0 {
            format!("-rotate-{name}")
        } else {
            format!("rotate-{name}")
        });
    }
    let text = format!("{tenths:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    Some(format!("rotate-[{text}deg]"))
}

/// A class string with its rotation replaced.
///
/// The same shape as `resize_selection`'s rewrite: keep everything that is not
/// a base `rotate-*`, then append the new value. Variant-prefixed rotations
/// (`hover:rotate-12`) are not this write's to change, so a `:` anywhere in
/// the token keeps it.
pub(crate) fn rewrite(current: &str, degrees: f32) -> String {
    let mut kept: Vec<&str> = current
        .split_whitespace()
        .filter(|token| token.contains(':') || degrees_of(token).is_none())
        .collect();
    let class = class_for(degrees);
    if let Some(class) = class.as_deref() {
        kept.push(class);
    }
    kept.join(" ")
}

/// A rotation plus a translation: `p' = R p + t`. Deliberately not a general
/// matrix, so nothing downstream ever has to decompose one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rigid {
    cos: f32,
    sin: f32,
    tx: f32,
    ty: f32,
}

impl Rigid {
    pub(crate) const IDENTITY: Self = Self {
        cos: 1.0,
        sin: 0.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Rotation by `radians` about `centre`. Positive is clockwise on screen,
    /// which is CSS's `rotate()` in the same y-down space the canvas uses.
    pub(crate) fn about(radians: f32, centre: [f32; 2]) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self {
            cos,
            sin,
            tx: centre[1].mul_add(sin, centre[0].mul_add(-cos, centre[0])),
            ty: centre[0].mul_add(-sin, centre[1].mul_add(-cos, centre[1])),
        }
    }

    pub(crate) fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.cos.mul_add(p[0], self.sin.mul_add(-p[1], self.tx)),
            self.sin.mul_add(p[0], self.cos.mul_add(p[1], self.ty)),
        ]
    }

    /// `self` after `inner`: the map that takes a point through `inner` first.
    pub(crate) fn compose(&self, inner: Self) -> Self {
        let t = self.apply([inner.tx, inner.ty]);
        Self {
            cos: self.cos.mul_add(inner.cos, -(self.sin * inner.sin)),
            sin: self.sin.mul_add(inner.cos, self.cos * inner.sin),
            tx: t[0],
            ty: t[1],
        }
    }
}

/// Where a node finally sits: its composed angle and the centre its unrotated
/// box is drawn about, both in canvas space (the [`INSET`] included).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spin {
    /// The composed rotation, radians, clockwise positive. The value the
    /// instance stream carries.
    pub angle: f32,
    /// Where the node's centre lands once every ancestor has turned.
    pub centre: [f32; 2],
    /// The node's whole world map, for points *inside* it: a glyph laid out in
    /// the unrotated frame rides this to where the text actually paints.
    pub map: Rigid,
}

impl Spin {
    /// No rotation anywhere above or on the node: the identity every
    /// unrotated document composes to, and what a caller without a spin table
    /// (the export path) passes so one glyph routine serves both.
    pub(crate) const fn flat(centre: [f32; 2]) -> Self {
        Self {
            angle: 0.0,
            centre,
            map: Rigid::IDENTITY,
        }
    }
}

/// A canvas point in a node's own unrotated frame, relative to its centre.
///
/// The inverse the hit test and the handle test share: undo the spin, then
/// measure from the centre the box is drawn about.
pub(crate) fn to_local(spin: &Spin, x: f32, y: f32) -> [f32; 2] {
    let p = Rigid::about(-spin.angle, spin.centre).apply([x, y]);
    [p[0] - spin.centre[0], p[1] - spin.centre[1]]
}

/// Every node's [`Spin`], composed parent-first.
///
/// `rects` is the solve the caller already ran, parents before children, which
/// is what lets one linear pass compose the whole tree. `preview` substitutes
/// one node's own angle, so a rotation in progress can draw without being
/// written into the document until the gesture ends.
pub(crate) fn spins(
    editor: &client::Editor,
    rects: &[client::layout::Rect],
    library: &doc::jsx::Library,
    theme: &Theme,
    preview: Option<(NodeId, f32)>,
) -> HashMap<NodeId, Spin> {
    let mut map: HashMap<NodeId, Spin> = HashMap::with_capacity(rects.len());
    for rect in rects {
        let degrees = match preview {
            Some((node, to)) if node == rect.node => to,
            _ => own_degrees(editor, rect.node, rect.active, library, theme),
        };
        let own = degrees.to_radians();
        let centre = [rect.x + INSET + rect.w / 2.0, rect.y + INSET + rect.h / 2.0];
        // The parent's map, identity at the root. Parents come first in the
        // solve, so a missing entry means "no ancestor turned".
        let above = editor
            .document()
            .placement(rect.node)
            .and_then(|(parent, _)| map.get(&parent))
            .copied();
        let (inherited, above) = above.map_or((0.0, Rigid::IDENTITY), |s| (s.angle, s.map));
        map.insert(
            rect.node,
            Spin {
                angle: inherited + own,
                // The node's own rotation is about this very centre, so only
                // the ancestors move it.
                centre: above.apply(centre),
                map: above.compose(Rigid::about(own, centre)),
            },
        );
    }
    map
}

/// What the gestures need to know about the selection's rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Selected {
    pub node: NodeId,
    /// The composed spin the canvas draws the selection with.
    pub spin: Spin,
    /// The node's own declared degrees, which is what a gesture edits: the
    /// ancestors' share of the composed angle is not this node's class.
    pub degrees: f32,
    pub size: (f32, f32),
}

impl crate::State {
    /// The selected node's [`Spin`], through the same solve the canvas draws.
    pub(crate) fn selection_spin(&self) -> Option<Selected> {
        let node = self.doc.editor.selection().key()?;
        let page = self.active_page()?;
        let active = self.active();
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let rects = crate::document_scene::rects(&self.doc.editor, page, active);
        let own = rects.iter().find(|rect| rect.node == node)?;
        let spin = spins(&self.doc.editor, &rects, &library, &theme, None)
            .get(&node)
            .copied()?;
        Some(Selected {
            node,
            spin,
            degrees: own_degrees(&self.doc.editor, node, own.active, &library, &theme),
            size: (own.w, own.h),
        })
    }
}

// --- the gesture ------------------------------------------------------------

/// How far past a corner handle's own grab radius the rotate band reaches.
///
/// The band starts where the resize grip ends, because `begin_drag` asks the
/// grip first: anything inside `reach` of the corner resizes, the ring just
/// beyond it rotates, and past the band a press is an ordinary click.
const BAND: f32 = 2.5;

/// Whether a point sits in the rotate band just outside a corner.
///
/// Pure, so the headless test can drive it: the point is carried into the
/// box's unrotated frame (the same inverse `grip_at` applies), then it is in
/// the band when it is outside the box but within `reach * BAND` of the
/// nearest corner.
pub(crate) fn corner_band(
    x: f32,
    y: f32,
    centre: [f32; 2],
    size: (f32, f32),
    angle: f32,
    reach: f32,
) -> bool {
    let local = to_local(&Spin::flat(centre), x, y);
    let local = Rigid::about(-angle, [0.0, 0.0]).apply(local);
    let (hw, hh) = (size.0 / 2.0, size.1 / 2.0);
    let outside = local[0].abs() > hw || local[1].abs() > hh;
    // Negative components mean the point is inside that axis's span; squaring
    // still measures to the nearest corner either way.
    let (dx, dy) = (local[0].abs() - hw, local[1].abs() - hh);
    outside && dx.hypot(dy) <= reach * BAND
}

/// The pointer's bearing about a centre, in degrees, clockwise positive.
///
/// `atan2(dy, dx)` is counterclockwise in a y-up plane and the canvas's y
/// grows downward, so the same expression reads clockwise on screen: the
/// convention CSS, [`Rigid`] and the shader already share.
pub(crate) fn bearing(centre: [f32; 2], x: f32, y: f32) -> f32 {
    (y - centre[1]).atan2(x - centre[0]).to_degrees()
}

/// The angle a gesture has turned the node to.
///
/// `base` is the node's own degrees at the press, `from` the pointer's bearing
/// at the press, `to` its bearing now: the node turns by exactly what the
/// pointer swept, so the grab point stays under the finger. With `snap`, the
/// result lands on the nearest 15-degree step, which is Shift's meaning in
/// every tool that rotates.
pub(crate) fn turned(base: f32, from: f32, to: f32, snap: bool) -> f32 {
    let degrees = normalise(to - from + base);
    if snap {
        normalise((degrees / 15.0).round() * 15.0)
    } else {
        degrees
    }
}

impl crate::State {
    /// The rotation a press at `(x, y)` would start, if it is in the band.
    pub(crate) fn rotation_drag_at(&self, x: f32, y: f32, reach: f32) -> Option<crate::edit::Drag> {
        let sel = self.selection_spin()?;
        corner_band(x, y, sel.spin.centre, sel.size, sel.spin.angle, reach).then(|| {
            crate::edit::Drag::Rotate {
                node: sel.node,
                centre: sel.spin.centre,
                base: sel.degrees,
                from: bearing(sel.spin.centre, x, y),
                snap: false,
                to: sel.degrees,
            }
        })
    }

    /// Carry a rotation drag forward. `dx`/`dy` are totals from the press,
    /// like every drag's, so each event is idempotent.
    pub(crate) fn rotate_drag_to(&mut self, dx: f32, dy: f32) {
        let Some(crate::edit::Drag::Rotate {
            node,
            centre,
            base,
            from,
            snap,
            ..
        }) = self.drag
        else {
            return;
        };
        let (sx, sy) = self.drag_start;
        let (px, py) = self.to_canvas(sx + dx, sy + dy);
        self.drag = Some(crate::edit::Drag::Rotate {
            node,
            centre,
            base,
            from,
            snap,
            to: turned(base, from, bearing(centre, px, py), snap),
        });
    }

    /// Whether Shift is down, read off the drag event each move: snapping has
    /// to follow the key, not the press, or holding Shift mid-drag does
    /// nothing until the next gesture.
    pub(crate) fn set_rotation_snap(&mut self, held: bool) {
        if let Some(crate::edit::Drag::Rotate { snap, .. }) = &mut self.drag {
            *snap = held;
        }
    }

    /// Write a rotation into the node's class string: one command, so the
    /// whole gesture is one undo step.
    pub(crate) fn apply_rotation(&mut self, node: NodeId, degrees: f32) {
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        let value = rewrite(current, degrees);
        if value == current {
            // A gesture that went nowhere must not become an undo step.
            return;
        }
        if let Ok(applied) = self.doc.run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value,
        }) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

#[cfg(test)]
#[path = "rotate_tests.rs"]
mod rotate_tests;
