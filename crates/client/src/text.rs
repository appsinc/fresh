//! What a `#text` node is, read from its class string.
//!
//! Split from `layout.rs` when the full typography section landed (`0044`
//! §10) and the run outgrew four fields. One reader, variant-aware, feeding
//! both the measure callback and the glyph flatten, so the box a label
//! solves to and the ink drawn inside it come from the same facts.
//!
//! **The theme is the scale, never a table here**: `--text-xl: 20px` is what
//! `text-xl` means in this document, and a hardcoded copy of Tailwind's
//! numbers would be wrong the moment a designer retyped one in the Theme
//! panel. The same holds for `--leading-*`, `--tracking-*` and `--font-*`.

use alloc::string::{String, ToString};

use crdt::NodeId;
use doc::theme::{Namespace, Theme};

use crate::editor::Editor;

pub use typeset::line::{Align as TextAlign, VAlign as TextVAlign};

/// What a text node is set at when its class string says nothing.
const DEFAULT_TEXT_SIZE: f32 = 16.0;

/// What a `#text` node needs measuring and drawing with.
///
/// Carried beside the flattened nodes rather than looked up inside the
/// measure callback, because the callback runs under the layout store and
/// cannot reach the document.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// The content, case transform already applied: the document keeps what
    /// was typed, and `uppercase` is how it draws.
    pub text: String,
    pub face: typeset::Face,
    pub size: f32,
    pub align: TextAlign,
    /// Where the line stack sits in a box taller than it (`align-top` /
    /// `align-middle` / `align-bottom`).
    pub valign: TextVAlign,
    /// The line box height, px, from `leading-*`. `None` is the face's
    /// natural height.
    pub leading: Option<f32>,
    /// Letter spacing, px, already converted from the token's em against
    /// the resolved size.
    pub tracking: f32,
    /// Whether soft wrapping is on: `whitespace-normal`'s default, off under
    /// `whitespace-nowrap` and `whitespace-pre` (and under `truncate`, which
    /// implies nowrap exactly as Tailwind's utility does).
    pub wrap: bool,
    /// First-line indent per paragraph, px, from `indent-*`.
    pub indent: f32,
    /// `truncate` is `Some(1)`; `line-clamp-n` is `Some(n)`.
    pub clamp: Option<u32>,
    pub figures: typeset::line::Figures,
    /// The `list-*` classes: which marker each paragraph wears, and whether
    /// it hangs outside the text or flows with it (0045).
    pub list: typeset::list::List,
    pub decorations: typeset::line::Decorations,
    /// `decoration-<colour>`: the rules' own ink. `None` draws them in the
    /// text colour, which is CSS's `currentColor` default.
    pub decoration_colour: Option<crate::paint::Rgba>,
    /// A `--font-*` family this build cannot draw: the name, so the panel
    /// and the dropdown can say which font is being substituted. The run
    /// falls back to the regular face; it never fails silently.
    pub missing: Option<String>,
}

impl TextRun {
    /// The typeset options this run lays out with.
    #[must_use]
    pub fn options(&self) -> typeset::line::Options {
        typeset::line::Options {
            face: self.face,
            size: self.size,
            leading: self.leading,
            tracking: self.tracking,
            indent: self.indent,
            clamp: self.clamp,
            figures: self.figures,
            list: self.list,
        }
    }

    /// The run at an export scale: every length in it scales together, so a
    /// 2x export is 2x glyphs on 2x leading rather than stretched 1x.
    #[must_use]
    pub fn scaled(&self, k: f32) -> Self {
        Self {
            size: self.size * k,
            leading: self.leading.map(|v| v * k),
            tracking: self.tracking * k,
            indent: self.indent * k,
            ..self.clone()
        }
    }
}

/// The case transforms the subset carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Upper,
    Lower,
    Capitalize,
}

/// The text a node is, if it is a text node at all.
pub(crate) fn text_run(
    editor: &Editor,
    node: NodeId,
    classes: &doc::class::ClassList,
    theme: &Theme,
) -> Option<TextRun> {
    if editor.document().get(node, crate::tree::TAG)? != doc::jsx::node::TEXT_TAG {
        return None;
    }
    let text = editor
        .document()
        .get(node, doc::jsx::node::key::TEXT)
        .unwrap_or_default()
        .to_owned();

    let mut size = DEFAULT_TEXT_SIZE;
    let mut weight = 400u16;
    let mut face_by_family: Option<typeset::Face> = None;
    let mut missing: Option<String> = None;
    let mut align = TextAlign::default();
    let mut valign = TextVAlign::default();
    let mut wrap = true;
    let mut clamp: Option<u32> = None;
    let mut figures = typeset::line::Figures::default();
    let mut list = typeset::list::List::NONE;
    let mut decorations = typeset::line::Decorations::default();
    let mut case: Option<Case> = None;
    // Size-relative values resolve after the loop, when the size is final.
    let mut leading_token: Option<String> = None;
    let mut tracking_token: Option<String> = None;
    let mut indent_token: Option<String> = None;
    let mut decoration_token: Option<String> = None;

    for class in classes.accepted() {
        let utility = class.utility.as_str();
        if let Some(step) = utility.strip_prefix("text-") {
            if let Some(found) = theme.get(Namespace::Text, step).and_then(px) {
                size = found;
            } else if let Some(found) = step
                .strip_prefix('[')
                .and_then(|inner| inner.strip_suffix(']'))
                .and_then(px)
            {
                // An arbitrary size, `text-[48px]`: the subset accepts it
                // (D-022) and the Scale tool writes it, so the canvas must
                // draw it rather than quietly falling back to 16.
                size = found;
            }
            match step {
                "center" => align = TextAlign::Center,
                "right" => align = TextAlign::Right,
                "left" => align = TextAlign::Left,
                "justify" => align = TextAlign::Justify,
                _ => {}
            }
        } else if let Some(step) = utility.strip_prefix("font-") {
            // A family first: the theme's value names a face, or names one
            // this build lacks, which is a fact the run carries rather than
            // swallows. Then a weight, from the theme or a bare hundred.
            if let Some(family) = theme.get(Namespace::Font, step) {
                match typeset::family(family) {
                    Some(face) => {
                        face_by_family = Some(face);
                        missing = None;
                    }
                    None => {
                        face_by_family = None;
                        missing = Some(first_family(family));
                    }
                }
            } else if let Some(found) = theme
                .get(Namespace::FontWeight, step)
                .and_then(|v| v.trim().parse::<u16>().ok())
                .or_else(|| step.parse::<u16>().ok())
            {
                weight = found;
            }
        } else if let Some(step) = utility.strip_prefix("leading-") {
            leading_token = Some(step.to_string());
        } else if let Some(step) = utility.strip_prefix("tracking-") {
            tracking_token = Some(step.to_string());
        } else if let Some(step) = utility.strip_prefix("-tracking-") {
            tracking_token = Some(alloc::format!("-{step}"));
        } else if let Some(step) = utility.strip_prefix("indent-") {
            indent_token = Some(step.to_string());
        } else if let Some(step) = utility.strip_prefix("line-clamp-") {
            clamp = match step {
                "none" => None,
                n => n.parse::<u32>().ok().filter(|n| *n > 0).or(clamp),
            };
        } else if let Some(step) = utility.strip_prefix("whitespace-") {
            wrap = !matches!(step, "nowrap" | "pre");
        } else if let Some(step) = utility.strip_prefix("align-") {
            valign = match step {
                "middle" => TextVAlign::Middle,
                "bottom" => TextVAlign::Bottom,
                // `baseline` has no honest stack position; the top is where
                // a single line's baseline already sits.
                _ => TextVAlign::Top,
            };
        } else if let Some(step) = utility.strip_prefix("decoration-") {
            // The line style keywords are carried by the format and not
            // drawn (a stated gap); the colours are real.
            if !matches!(step, "solid" | "dashed" | "dotted" | "current") {
                decoration_token = Some(step.to_string());
            }
        } else {
            match utility {
                "truncate" => {
                    clamp = Some(1);
                    wrap = false;
                }
                "uppercase" => case = Some(Case::Upper),
                "lowercase" => case = Some(Case::Lower),
                "capitalize" => case = Some(Case::Capitalize),
                "normal-case" => case = None,
                "underline" => decorations.underline = true,
                "overline" => decorations.overline = true,
                "line-through" => decorations.strike = true,
                "no-underline" => decorations = typeset::line::Decorations::default(),
                "tabular-nums" => figures.tabular = true,
                "proportional-nums" => figures.proportional = true,
                "lining-nums" => figures.lining = true,
                "oldstyle-nums" => figures.oldstyle = true,
                "list-none" => list.marker = typeset::list::Marker::None,
                "list-disc" => list.marker = typeset::list::Marker::Disc,
                "list-decimal" => list.marker = typeset::list::Marker::Decimal,
                "list-inside" => list.inside = true,
                "list-outside" => list.inside = false,
                _ => {}
            }
        }
    }

    let leading = leading_token
        .as_deref()
        .and_then(|token| leading_value(token, size, theme));
    let tracking = tracking_token
        .as_deref()
        .and_then(|token| tracking_value(token, size, theme))
        .unwrap_or(0.0);
    let indent = indent_token
        .as_deref()
        .and_then(|token| indent_value(token, theme))
        .unwrap_or(0.0);
    let decoration_colour = decoration_token
        .as_deref()
        .and_then(|token| colour_value(token, theme));

    Some(TextRun {
        text: case.map_or(text.clone(), |case| transformed(&text, case)),
        face: match face_by_family {
            Some(typeset::Face::Mono) => typeset::Face::Mono,
            // A named, available family still takes the weight classes:
            // Inter regular and Inter semibold are both "Inter".
            _ => typeset::Face::from_weight(weight),
        },
        size,
        align,
        valign,
        leading,
        tracking,
        wrap,
        indent,
        clamp,
        figures,
        list,
        decorations,
        decoration_colour,
        missing,
    })
}

/// `20px` to `20.0`, or nothing for a value this renderer cannot read.
fn px(value: &str) -> Option<f32> {
    value.trim().strip_suffix("px")?.trim().parse().ok()
}

/// The value inside an arbitrary `[...]`, or the token itself.
fn raw<'a>(token: &'a str, ns: Namespace, theme: &'a Theme) -> Option<&'a str> {
    if let Some(inner) = token.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        return Some(inner);
    }
    theme.get(ns, token)
}

/// A `leading-*` value in px: `24px`, `1.5` (a multiplier, CSS line-height's
/// unitless form and what Tailwind's own `--leading-*` tokens hold), `1.5em`,
/// or `150%`. `leading-none` is the multiplier 1.
fn leading_value(token: &str, size: f32, theme: &Theme) -> Option<f32> {
    if token == "none" {
        return Some(size);
    }
    let value = raw(token, Namespace::Leading, theme)?.trim();
    if let Some(n) = value.strip_suffix("px") {
        return n.trim().parse().ok();
    }
    if let Some(n) = value.strip_suffix("em") {
        return n.trim().parse::<f32>().ok().map(|em| em * size);
    }
    if let Some(n) = value.strip_suffix('%') {
        return n.trim().parse::<f32>().ok().map(|pc| pc / 100.0 * size);
    }
    value.parse::<f32>().ok().map(|times| times * size)
}

/// A `tracking-*` value in px. The tokens are em-based (`-0.025em`), so they
/// convert against the resolved size; arbitrary values take `px` or `em`.
/// CSS letter-spacing has no unitless form, so a bare number is refused.
fn tracking_value(token: &str, size: f32, theme: &Theme) -> Option<f32> {
    let (negate, token) = match token.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    let value = raw(token, Namespace::Tracking, theme)?.trim();
    let parsed = if let Some(n) = value.strip_suffix("px") {
        n.trim().parse().ok()
    } else if let Some(n) = value.strip_suffix("em") {
        n.trim().parse::<f32>().ok().map(|em| em * size)
    } else {
        None
    }?;
    Some(if negate { -parsed } else { parsed })
}

/// An `indent-*` value in px, through the spacing scale.
fn indent_value(token: &str, theme: &Theme) -> Option<f32> {
    px(raw(token, Namespace::Spacing, theme)?)
}

/// A `decoration-<colour>` value, through the colour tokens or an arbitrary
/// hex.
fn colour_value(token: &str, theme: &Theme) -> Option<crate::paint::Rgba> {
    crate::paint::rgba(raw(token, Namespace::Color, theme)?)
}

/// The first family in a CSS family list, quotes dropped: what the missing
/// marker names.
fn first_family(value: &str) -> String {
    value
        .split(',')
        .next()
        .unwrap_or(value)
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_string()
}

/// `text` with a case transform applied, the way CSS `text-transform` does:
/// `capitalize` raises the first letter of each word and leaves the rest as
/// typed.
fn transformed(text: &str, case: Case) -> String {
    match case {
        Case::Upper => text.to_uppercase(),
        Case::Lower => text.to_lowercase(),
        Case::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut at_word_start = true;
            for ch in text.chars() {
                if ch.is_alphanumeric() {
                    if at_word_start {
                        out.extend(ch.to_uppercase());
                    } else {
                        out.push(ch);
                    }
                    at_word_start = false;
                } else {
                    out.push(ch);
                    at_word_start = true;
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Place, ROOT};
    use alloc::vec;

    const THEME_CSS: &str = r#"
@theme {
  --text-xl: 20px;
  --text-sm: 14px;
  --font-weight-semibold: 600;
  --font-sans: "Inter", sans-serif;
  --font-mono: "IBM Plex Mono", monospace;
  --font-display: "Playfair Display", serif;
  --leading-tight: 1.25;
  --leading-7: 28px;
  --tracking-wide: 0.025em;
  --tracking-tight: -0.025em;
  --spacing-6: 24px;
  --color-accent: #006FEE;
}
"#;

    fn theme() -> Theme {
        Theme::parse(THEME_CSS)
    }

    /// A text node carrying `class`, in a live editor.
    fn run_of(class: &str) -> TextRun {
        run_with(class, Active::light())
    }

    fn run_with(class: &str, active: Active) -> TextRun {
        let mut editor = Editor::new(1);
        let applied = editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![
                    (crate::tree::TAG.to_string(), "#text".to_string()),
                    (
                        doc::jsx::node::key::TEXT.to_string(),
                        "Order 10 of 11".to_string(),
                    ),
                    (crate::layout::CLASS.to_string(), class.to_string()),
                ],
            })
            .expect("insert");
        let node = applied
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("a node");
        let theme = theme();
        let classes = crate::layout::classes_of(&editor, node, active, &theme);
        text_run(&editor, node, &classes, &theme).expect("a run")
    }

    use doc::resolve::Active;

    /// An arbitrary size draws at its own pixels: the subset accepts
    /// `text-[48px]` (D-022) and the Scale tool writes it, so a canvas
    /// that fell back to 16 would be ignoring a stored class.
    #[test]
    fn an_arbitrary_text_size_resolves_to_its_pixels() {
        assert_eq!(run_of("text-[48px]").size, 48.0);
        assert_eq!(run_of("text-xl").size, 20.0, "tokens still resolve");
    }

    #[test]
    fn leading_resolves_px_tokens_multipliers_and_arbitrary_values() {
        assert_eq!(run_of("leading-7").leading, Some(28.0));
        // A multiplier token multiplies the resolved size, after text-xl.
        assert_eq!(run_of("text-xl leading-tight").leading, Some(25.0));
        assert_eq!(run_of("leading-[24px]").leading, Some(24.0));
        assert_eq!(run_of("leading-[1.5]").leading, Some(24.0));
        assert_eq!(run_of("leading-none").leading, Some(16.0));
        assert_eq!(run_of("").leading, None, "no class is the natural height");
    }

    #[test]
    fn tracking_converts_em_tokens_against_the_size() {
        let wide = run_of("text-xl tracking-wide");
        assert!((wide.tracking - 0.5).abs() < 0.001, "{}", wide.tracking);
        let tight = run_of("tracking-tight");
        assert!((tight.tracking + 0.4).abs() < 0.001, "{}", tight.tracking);
        // The negative prefix negates the token's own value, as Tailwind does.
        let negated = run_of("-tracking-tight");
        assert!(
            (negated.tracking - 0.4).abs() < 0.001,
            "{}",
            negated.tracking
        );
        assert_eq!(run_of("tracking-[2px]").tracking, 2.0);
        assert_eq!(run_of("").tracking, 0.0);
    }

    #[test]
    fn whitespace_and_truncate_govern_wrapping() {
        assert!(run_of("").wrap, "wrapping is the default");
        assert!(!run_of("whitespace-nowrap").wrap);
        assert!(!run_of("whitespace-pre").wrap);
        assert!(run_of("whitespace-pre-wrap").wrap);
        let truncate = run_of("truncate");
        assert!(
            !truncate.wrap,
            "truncate implies nowrap, as Tailwind's does"
        );
        assert_eq!(truncate.clamp, Some(1));
        assert_eq!(run_of("line-clamp-3").clamp, Some(3));
        assert!(run_of("line-clamp-3").wrap, "a clamp still wraps");
        assert_eq!(run_of("line-clamp-none").clamp, None);
    }

    #[test]
    fn alignment_reads_all_four_and_the_vertical_keywords() {
        assert_eq!(run_of("text-justify").align, TextAlign::Justify);
        assert_eq!(run_of("text-center").align, TextAlign::Center);
        assert_eq!(run_of("").valign, TextVAlign::Top);
        assert_eq!(run_of("align-middle").valign, TextVAlign::Middle);
        assert_eq!(run_of("align-bottom").valign, TextVAlign::Bottom);
        assert_eq!(run_of("align-baseline").valign, TextVAlign::Top);
    }

    #[test]
    fn case_transforms_the_run_and_never_the_document() {
        assert_eq!(run_of("uppercase").text, "ORDER 10 OF 11");
        assert_eq!(run_of("lowercase").text, "order 10 of 11");
        assert_eq!(run_of("capitalize").text, "Order 10 Of 11");
        assert_eq!(run_of("normal-case").text, "Order 10 of 11");
    }

    #[test]
    fn decorations_and_their_colour_resolve() {
        let run = run_of("underline decoration-accent");
        assert!(run.decorations.underline);
        let colour = run.decoration_colour.expect("a colour");
        assert!((colour[2] - 238.0 / 255.0).abs() < 0.01, "{colour:?}");
        assert!(run_of("line-through").decorations.strike);
        assert!(!run_of("no-underline").decorations.underline);
        assert_eq!(run_of("underline").decoration_colour, None);
    }

    #[test]
    fn indent_reads_the_spacing_scale_and_arbitrary_px() {
        assert_eq!(run_of("indent-6").indent, 24.0);
        assert_eq!(run_of("indent-[17px]").indent, 17.0);
    }

    #[test]
    fn list_classes_set_the_marker_and_position() {
        use typeset::list::Marker;
        assert_eq!(run_of("").list, typeset::list::List::NONE);
        assert_eq!(run_of("list-disc").list.marker, Marker::Disc);
        assert!(!run_of("list-disc").list.inside, "outside is the default");
        assert_eq!(run_of("list-decimal").list.marker, Marker::Decimal);
        assert!(run_of("list-disc list-inside").list.inside);
        assert!(!run_of("list-disc list-outside").list.inside);
        assert_eq!(run_of("list-none").list.marker, Marker::None);
    }

    #[test]
    fn figure_classes_set_their_flags() {
        let run = run_of("tabular-nums oldstyle-nums");
        assert!(run.figures.tabular);
        assert!(run.figures.oldstyle);
        assert!(!run.figures.proportional);
        assert!(!run_of("").figures.any());
    }

    #[test]
    fn a_missing_family_falls_back_and_says_so() {
        let run = run_of("font-display");
        assert_eq!(run.missing.as_deref(), Some("Playfair Display"));
        assert_eq!(run.face, typeset::Face::Regular, "the honest fallback");
        // Known families carry no marker, and weights still apply over them.
        let sans = run_of("font-sans font-semibold");
        assert_eq!(sans.missing, None);
        assert_eq!(sans.face, typeset::Face::Semibold);
        let mono = run_of("font-mono");
        assert_eq!(mono.face, typeset::Face::Mono);
        assert_eq!(mono.missing, None);
    }

    #[test]
    fn variants_resolve_before_the_run_is_read() {
        let light = run_with("leading-[20px] dark:leading-[30px]", Active::light());
        let dark = run_with("leading-[20px] dark:leading-[30px]", Active::dark());
        assert_eq!(light.leading, Some(20.0));
        assert_eq!(dark.leading, Some(30.0));
        let dark_case = run_with("dark:uppercase", Active::dark());
        assert_eq!(dark_case.text, "ORDER 10 OF 11");
    }

    #[test]
    fn scaled_scales_every_length_together() {
        let run = run_of("text-xl leading-[30px] tracking-[2px] indent-6");
        let scaled = run.scaled(2.0);
        assert_eq!(scaled.size, 40.0);
        assert_eq!(scaled.leading, Some(60.0));
        assert_eq!(scaled.tracking, 4.0);
        assert_eq!(scaled.indent, 48.0);
    }
}
