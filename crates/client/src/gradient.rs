//! A node's gradient fill, resolved through the theme and the mode in force.
//!
//! The reader half of parity §5's gradients: `bg-linear-*`, `bg-radial`,
//! `bg-conic` and the `from`/`via`/`to` stops, in Tailwind v4's spellings.
//! Like [`crate::paint`], this lives here rather than in a shell because both
//! shells paint the same document, and a second copy would be a second answer
//! to "what does this gradient look like".
//!
//! **What a stop defaults to is Tailwind's emission, verified against its
//! source, not guessed.** `--tw-gradient-from-position` is `0%`,
//! `--tw-gradient-to-position` is `100%`, and `--tw-gradient-via-position`
//! is an explicit `50%`: Tailwind positions the middle stop rather than
//! leaving it to CSS's midway-between-neighbours rule, so a positioned
//! `from-20%` with an unpositioned `via` sits at 50%, not 60%. A missing end
//! colour is `#0000` (Tailwind's `@property` initial), which is why a
//! from-only gradient fades to transparent.

use doc::class::ClassList;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;
use crate::paint::{Rgba, rgba};
use doc::resolve::Active;

/// One resolved stop: straight sRGB colour, position along the line 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    pub colour: Rgba,
    pub position: f32,
}

/// Where a linear gradient points.
///
/// A side is an exact angle, but a **corner is not**: CSS aims a corner
/// gradient perpendicular to the diagonal between the two neighbouring
/// corners, so its angle depends on the box. The reader cannot know the box,
/// so the corner survives to the flatten, which can.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// `bg-linear-to-{t,r,b,l}`, `bg-linear-<angle>`: CSS degrees, 0 up,
    /// clockwise positive.
    Linear { angle: f32 },
    /// `bg-linear-to-{tr,br,bl,tl}`: resolved against the solved box.
    LinearCorner(Corner),
    /// `bg-radial`: CSS's default, a farthest-corner ellipse centred in the
    /// box. Positioned radials are outside the subset.
    Radial,
    /// `bg-conic` / `bg-conic-<angle>`: the from-angle, CSS degrees.
    Conic { from: f32 },
}

/// The four corners a linear gradient can aim at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopRight,
    BottomRight,
    BottomLeft,
    TopLeft,
}

impl Corner {
    /// The CSS angle (degrees, 0 up, clockwise) of `to <corner>` in a `w`
    /// by `h` box: perpendicular to the diagonal between the two
    /// neighbouring corners, which is 45 degrees only when the box is
    /// square.
    #[must_use]
    pub fn angle(self, w: f32, h: f32) -> f32 {
        let base = h.atan2(w).to_degrees();
        match self {
            Self::TopRight => base,
            Self::BottomRight => 180.0 - base,
            Self::BottomLeft => 180.0 + base,
            Self::TopLeft => 360.0 - base,
        }
    }
}

/// A resolved gradient: its shape and two or three stops, positions
/// non-decreasing, exactly what the renderer interpolates.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub kind: Kind,
    /// Two or three stops, in order.
    pub stops: alloc::vec::Vec<Stop>,
}

/// The `background-blend-mode` family: how a gradient composites over the
/// `bg-*` colour beneath it, inside the node's own background. The full CSS
/// set, because the shader has both colours in hand (unlike `mix-blend-*`,
/// which is limited to what a fixed-function blend unit can express).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LayerBlend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// A node's `bg-blend-*`, from an already-resolved class list. Last wins.
#[must_use]
pub fn bg_blend(classes: &ClassList) -> LayerBlend {
    classes
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("bg-blend-"))
        .next_back()
        .map_or(LayerBlend::Normal, |mode| match mode {
            "multiply" => LayerBlend::Multiply,
            "screen" => LayerBlend::Screen,
            "overlay" => LayerBlend::Overlay,
            "darken" => LayerBlend::Darken,
            "lighten" => LayerBlend::Lighten,
            "color-dodge" => LayerBlend::ColorDodge,
            "color-burn" => LayerBlend::ColorBurn,
            "hard-light" => LayerBlend::HardLight,
            "soft-light" => LayerBlend::SoftLight,
            "difference" => LayerBlend::Difference,
            "exclusion" => LayerBlend::Exclusion,
            "hue" => LayerBlend::Hue,
            "saturation" => LayerBlend::Saturation,
            "color" => LayerBlend::Color,
            "luminosity" => LayerBlend::Luminosity,
            _ => LayerBlend::Normal,
        })
}

/// The gradient in an already-resolved class list, or `None`.
///
/// `None` when no kind utility is present, and also when neither a `from-*`
/// nor a `to-*` colour is: a shape with no colours at both ends is
/// transparent-to-transparent, which paints nothing, and "none" is the honest
/// spelling of nothing. One missing end is Tailwind's `#0000` default, so
/// `from-accent` alone fades to transparent.
#[must_use]
pub fn gradient(classes: &ClassList, theme: &Theme) -> Option<Gradient> {
    let mut kind: Option<Kind> = None;
    let mut from: (Option<Rgba>, Option<f32>) = (None, None);
    let mut via: (Option<Rgba>, Option<f32>) = (None, None);
    let mut to: (Option<Rgba>, Option<f32>) = (None, None);

    for class in classes.accepted() {
        let utility = class.utility.as_str();
        if let Some(found) = kind_of(utility) {
            // Last wins, like the fill: `conflict::merge` normally leaves
            // one, and taking the last keeps this agreeing with CSS when an
            // inert survivor does not.
            kind = Some(found);
        } else if let Some(value) = utility.strip_prefix("from-") {
            read_stop(value, theme, &mut from);
        } else if let Some(value) = utility.strip_prefix("via-") {
            read_stop(value, theme, &mut via);
        } else if let Some(value) = utility.strip_prefix("to-") {
            read_stop(value, theme, &mut to);
        }
    }

    let kind = kind?;
    if from.0.is_none() && to.0.is_none() {
        return None;
    }

    // Tailwind's own defaults: a missing end colour is transparent
    // (`@property` initial `#0000`), from at 0%, to at 100%, via at an
    // explicit 50%. CSS then requires positions to be non-decreasing, so
    // each stop is clamped to at least the one before it, exactly as a
    // browser reads the same list.
    const TRANSPARENT: Rgba = [0.0, 0.0, 0.0, 0.0];
    let first = Stop {
        colour: from.0.unwrap_or(TRANSPARENT),
        position: from.1.unwrap_or(0.0),
    };
    let mut stops = alloc::vec![first];
    if let Some(colour) = via.0 {
        stops.push(Stop {
            colour,
            position: via.1.unwrap_or(0.5).max(first.position),
        });
    }
    let last = stops.last().map_or(0.0, |stop| stop.position);
    stops.push(Stop {
        colour: to.0.unwrap_or(TRANSPARENT),
        position: to.1.unwrap_or(1.0).max(last),
    });
    Some(Gradient { kind, stops })
}

/// [`gradient`], from a node in the mode in force.
#[must_use]
pub fn gradient_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<Gradient> {
    gradient(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// [`bg_blend`], from a node in the mode in force.
#[must_use]
pub fn bg_blend_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> LayerBlend {
    bg_blend(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// Which gradient shape a utility names, or `None` when it is not one.
fn kind_of(utility: &str) -> Option<Kind> {
    if let Some(side) = utility.strip_prefix("bg-linear-to-") {
        return Some(match side {
            "t" => Kind::Linear { angle: 0.0 },
            "r" => Kind::Linear { angle: 90.0 },
            "b" => Kind::Linear { angle: 180.0 },
            "l" => Kind::Linear { angle: 270.0 },
            "tr" => Kind::LinearCorner(Corner::TopRight),
            "br" => Kind::LinearCorner(Corner::BottomRight),
            "bl" => Kind::LinearCorner(Corner::BottomLeft),
            "tl" => Kind::LinearCorner(Corner::TopLeft),
            _ => return None,
        });
    }
    // The negative forms keep their leading dash in the utility text.
    if let Some(value) = utility.strip_prefix("-bg-linear-") {
        return Some(Kind::Linear {
            angle: -angle_value(value)?,
        });
    }
    if let Some(value) = utility.strip_prefix("bg-linear-") {
        return Some(Kind::Linear {
            angle: angle_value(value)?,
        });
    }
    if utility == "bg-radial" {
        return Some(Kind::Radial);
    }
    if let Some(value) = utility.strip_prefix("-bg-conic-") {
        return Some(Kind::Conic {
            from: -angle_value(value)?,
        });
    }
    if let Some(value) = utility.strip_prefix("bg-conic-") {
        return Some(Kind::Conic {
            from: angle_value(value)?,
        });
    }
    if utility == "bg-conic" {
        return Some(Kind::Conic { from: 0.0 });
    }
    None
}

/// `45` or `[33deg]` as degrees. Anything else is not an angle, and a kind
/// utility whose angle cannot be read resolves to nothing rather than to a
/// guessed direction.
fn angle_value(value: &str) -> Option<f32> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return inner.strip_suffix("deg")?.trim().parse().ok();
    }
    value.parse().ok()
}

/// One `from-`/`via-`/`to-` value into the stop it refines: a trailing `%`
/// is the position, anything else is the colour. Last of each wins.
fn read_stop(value: &str, theme: &Theme, stop: &mut (Option<Rgba>, Option<f32>)) {
    if let Some(percent) = value.strip_suffix('%')
        && let Ok(n) = percent.parse::<f32>()
    {
        stop.1 = Some(n / 100.0);
        return;
    }
    if value == "transparent" {
        stop.0 = Some([0.0, 0.0, 0.0, 0.0]);
        return;
    }
    // An arbitrary hex (`from-[#0D99FF]`), or a theme token. `current` falls
    // through both and is ignored: resolving it needs the text colour, and a
    // guessed colour is a design decision made for the user.
    let found = value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .map_or_else(
            || theme.get(Namespace::Color, value).and_then(rgba),
            rgba,
        );
    if let Some(colour) = found {
        stop.0 = Some(colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(input: &str) -> ClassList {
        let (list, _) = doc::class::parse(input, &theme());
        list
    }

    fn theme() -> Theme {
        Theme::parse(
            r"@theme {
                --color-accent: #006FEE;
                --color-ink: #11181C;
                --color-paper: #FFFFFF;
            }",
        )
    }

    fn resolved(input: &str) -> Option<Gradient> {
        gradient(&classes(input), &theme())
    }

    #[test]
    fn a_side_gradient_resolves_with_css_defaults() {
        let g = resolved("bg-linear-to-r from-accent to-ink").expect("a gradient");
        assert_eq!(g.kind, Kind::Linear { angle: 90.0 });
        assert_eq!(g.stops.len(), 2);
        assert_eq!(g.stops[0].position, 0.0, "from defaults to 0%");
        assert_eq!(g.stops[1].position, 1.0, "to defaults to 100%");
        assert_eq!(
            g.stops[0].colour,
            [0.0, 0x6F as f32 / 255.0, 0xEE as f32 / 255.0, 1.0]
        );
    }

    #[test]
    fn every_side_has_its_exact_angle_and_corners_wait_for_the_box() {
        for (side, angle) in [("t", 0.0), ("r", 90.0), ("b", 180.0), ("l", 270.0)] {
            let g = resolved(&format!("bg-linear-to-{side} from-accent to-ink")).unwrap();
            assert_eq!(g.kind, Kind::Linear { angle }, "to-{side}");
        }
        let g = resolved("bg-linear-to-tr from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::LinearCorner(Corner::TopRight));
    }

    /// The CSS corner rule: perpendicular to the diagonal between the two
    /// neighbouring corners, which is 45 degrees only in a square box.
    #[test]
    fn a_corner_angle_depends_on_the_box() {
        assert_eq!(Corner::TopRight.angle(100.0, 100.0), 45.0);
        assert_eq!(Corner::BottomRight.angle(100.0, 100.0), 135.0);
        assert_eq!(Corner::BottomLeft.angle(100.0, 100.0), 225.0);
        assert_eq!(Corner::TopLeft.angle(100.0, 100.0), 315.0);
        // Twice as wide: the neighbouring diagonal flattens, so the
        // perpendicular steepens toward vertical.
        let wide = Corner::TopRight.angle(200.0, 100.0);
        assert!((wide - 26.565).abs() < 0.01, "{wide}");
    }

    #[test]
    fn explicit_and_arbitrary_angles_parse_signed() {
        let g = resolved("bg-linear-45 from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Linear { angle: 45.0 });
        let g = resolved("-bg-linear-45 from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Linear { angle: -45.0 });
        let g = resolved("bg-linear-[33deg] from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Linear { angle: 33.0 });
    }

    #[test]
    fn radial_and_conic_resolve() {
        let g = resolved("bg-radial from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Radial);
        let g = resolved("bg-conic from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Conic { from: 0.0 });
        let g = resolved("bg-conic-180 from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Conic { from: 180.0 });
        let g = resolved("-bg-conic-90 from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Conic { from: -90.0 });
    }

    /// Tailwind's emitted via default is an explicit 50%, not CSS's
    /// midway-between-neighbours; both agree when from and to are
    /// unpositioned, and the explicit one is what Chrome paints.
    #[test]
    fn a_via_stop_lands_at_fifty_percent_unpositioned() {
        let g = resolved("bg-linear-to-r from-accent via-paper to-ink").unwrap();
        assert_eq!(g.stops.len(), 3);
        assert_eq!(g.stops[1].position, 0.5);
        assert_eq!(g.stops[1].colour, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn stop_positions_read_and_clamp_non_decreasing() {
        let g = resolved("bg-linear-to-r from-accent from-10% via-paper via-30% to-ink to-90%")
            .unwrap();
        assert_eq!(g.stops[0].position, 0.1);
        assert_eq!(g.stops[1].position, 0.3);
        assert_eq!(g.stops[2].position, 0.9);
        // CSS clamps a stop to at least the one before it; so does this.
        let g = resolved("bg-linear-to-r from-accent from-80% via-paper to-ink").unwrap();
        assert_eq!(g.stops[1].position, 0.8, "via's 50% rises to from's 80%");
        assert_eq!(g.stops[2].position, 1.0);
    }

    /// A missing end colour is Tailwind's `#0000`: from-only fades out.
    #[test]
    fn a_from_only_gradient_fades_to_transparent() {
        let g = resolved("bg-linear-to-r from-accent").unwrap();
        assert_eq!(g.stops.len(), 2);
        assert_eq!(g.stops[1].colour, [0.0, 0.0, 0.0, 0.0]);
        let g = resolved("bg-linear-to-r to-ink").unwrap();
        assert_eq!(g.stops[0].colour, [0.0, 0.0, 0.0, 0.0]);
    }

    /// No colours at either end is nothing to paint, whatever else is set.
    #[test]
    fn a_gradient_without_from_and_to_colours_is_none() {
        assert_eq!(resolved("bg-linear-to-r"), None);
        assert_eq!(resolved("bg-linear-to-r from-10% to-90%"), None);
        assert_eq!(resolved("bg-linear-to-r via-paper"), None);
        assert_eq!(resolved("from-accent to-ink"), None, "no kind, no gradient");
    }

    #[test]
    fn an_arbitrary_hex_stop_is_read() {
        let g = resolved("bg-linear-to-r from-[#0D99FF] to-ink").unwrap();
        assert_eq!(
            g.stops[0].colour,
            [0x0D as f32 / 255.0, 0x99 as f32 / 255.0, 1.0, 1.0]
        );
    }

    /// A variant-prefixed token only applies in its variant's state: the
    /// reader sees the resolved list, and a `dark:` class in light mode is
    /// not in it.
    #[test]
    fn a_variant_prefixed_gradient_waits_for_its_variant() {
        let theme = theme();
        let (list, _) =
            doc::class::parse("dark:bg-linear-to-r dark:from-accent dark:to-ink", &theme);
        let light = doc::resolve::resolved_list(&list, &doc::resolve::Active::light());
        assert_eq!(gradient(&light, &theme), None);
        let dark = doc::resolve::resolved_list(&list, &doc::resolve::Active::dark());
        assert!(gradient(&dark, &theme).is_some());
    }

    #[test]
    fn bg_blend_reads_the_full_set_and_defaults_to_normal() {
        assert_eq!(bg_blend(&classes("")), LayerBlend::Normal);
        assert_eq!(
            bg_blend(&classes("bg-blend-multiply")),
            LayerBlend::Multiply
        );
        assert_eq!(
            bg_blend(&classes("bg-blend-color-dodge")),
            LayerBlend::ColorDodge
        );
        assert_eq!(
            bg_blend(&classes("bg-blend-luminosity")),
            LayerBlend::Luminosity
        );
        assert_eq!(
            bg_blend(&classes("bg-blend-screen bg-blend-overlay")),
            LayerBlend::Overlay,
            "last wins"
        );
    }

    #[test]
    fn the_last_kind_wins() {
        let g = resolved("bg-linear-to-r bg-radial from-accent to-ink").unwrap();
        assert_eq!(g.kind, Kind::Radial);
    }
}
