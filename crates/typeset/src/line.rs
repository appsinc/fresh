//! Lines: how one run of text becomes several, and where everything sits.
//!
//! **This is the layout half of typography, and it is pure arithmetic.** The
//! canvas flatten, the export and the golden suite all need the same answer to
//! "where does this glyph go", so the answer lives here, once, with no GPU, no
//! document and no `rune` anywhere near it. A copy in each caller is how a
//! wrapped label measures one height and draws another.
//!
//! The CSS this models, stated honestly:
//!
//! - A typed `\n` is always a line break, in every mode. CSS `white-space:
//!   normal` would collapse it; our documents keep what was typed, so the
//!   default here behaves as CSS `pre-line`/`pre-wrap` and the no-wrap mode as
//!   CSS `pre`. The serialised classes say exactly that (`whitespace-*`).
//! - Whitespace is never collapsed. Two typed spaces are two spaces wide.
//! - A word wider than the wrap width overflows on its own line, which is
//!   CSS's own answer with `overflow-wrap: normal`.
//! - The baseline sits half the extra leading down the line box, which is
//!   CSS's half-leading model: at the face's natural height the two agree.

use rune_font::{Cmap, FeatureSetting, FontRef, ScaledMetrics, ShapeBuffer, ShapePlan, Tag, tags};

use crate::{Face, face_of};

/// OpenType figure variants, the `*-nums` classes.
///
/// Applied to the ten ASCII digits through the font's own `GSUB`, so a face
/// without the feature simply keeps its default figures, exactly as a browser
/// would. See [`DigitMap`] for the deliberate limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Figures {
    /// `tabular-nums`: every digit on the same fixed advance.
    pub tabular: bool,
    /// `proportional-nums`: each digit on its own advance.
    pub proportional: bool,
    /// `lining-nums`: digits on the cap height.
    pub lining: bool,
    /// `oldstyle-nums`: digits with ascenders and descenders.
    pub oldstyle: bool,
}

impl Figures {
    /// Whether any feature is requested at all, so the common run skips the
    /// shaper entirely.
    #[must_use]
    pub const fn any(self) -> bool {
        self.tabular || self.proportional || self.lining || self.oldstyle
    }
}

/// Everything a block of text is set with, except the box it sits in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub face: Face,
    pub size: f32,
    /// The line box height, px. `None` is the face's natural height.
    pub leading: Option<f32>,
    /// Extra advance after every glyph, px. CSS `letter-spacing` applies
    /// after the last glyph too, so a tracked run measures wider by one
    /// tracking than its glyphs alone, matching what a browser measures.
    pub tracking: f32,
    /// How far the first line of each paragraph starts in, px.
    pub indent: f32,
    /// Keep at most this many lines; the last kept line is ellipsised.
    /// `Some(1)` with no wrap is `truncate`; `Some(n)` wrapped is
    /// `line-clamp-n`.
    pub clamp: Option<u32>,
    pub figures: Figures,
    /// The `list-*` classes: a marker per paragraph, hanging or inline.
    /// The arithmetic and its stated approximations live in [`crate::list`].
    pub list: crate::list::List,
}

impl Options {
    #[must_use]
    pub const fn new(face: Face, size: f32) -> Self {
        Self {
            face,
            size,
            leading: None,
            tracking: 0.0,
            indent: 0.0,
            clamp: None,
            figures: Figures {
                tabular: false,
                proportional: false,
                lining: false,
                oldstyle: false,
            },
            list: crate::list::List::NONE,
        }
    }

    /// The line box height in force: explicit leading, or the face's natural.
    #[must_use]
    pub fn leading_px(&self) -> f32 {
        self.leading
            .unwrap_or_else(|| crate::line_height(self.face, self.size))
    }
}

/// One laid-out line: a byte range into the text, and its measured width.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Byte range into the original text. The whitespace a soft wrap broke
    /// at is excluded: CSS hangs it off the end of the line.
    pub start: usize,
    pub end: usize,
    /// Advance width of everything in the range, the first-line indent
    /// included.
    pub width: f32,
    /// This line's own indent: the paragraph indent on a first line, zero
    /// after a soft wrap.
    pub indent: f32,
    /// Inter-word gaps `text-justify` may stretch. Zero on a line that ended
    /// at a typed `\n` or at the end of the text, because CSS never
    /// justifies the last line of a paragraph.
    pub stretch: u32,
    /// Lines were cut after this one, so it carries the ellipsis.
    pub ellipsis: bool,
}

/// The digit substitutions one [`Figures`] choice makes on one face.
///
/// **Deliberately the ten ASCII digits and nothing else.** The full features
/// also touch a handful of punctuation in some faces; applying them there
/// would mean shaping every run, and the whole glyph pipeline (the atlas,
/// the wrap, the measure) walks characters. Digits are what the classes are
/// for, and the limit is stated rather than hidden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigitMap {
    gid: [u16; 10],
    advance: [f32; 10],
}

impl DigitMap {
    /// The substituted glyph and advance for an ASCII digit, or `None` for
    /// every other character.
    #[must_use]
    pub fn get(&self, ch: char) -> Option<(u16, f32)> {
        let index = (ch as usize).checked_sub('0' as usize)?;
        if index < 10 {
            Some((self.gid[index], self.advance[index]))
        } else {
            None
        }
    }
}

/// Build the digit map for a face at a size, through the font's own shaper.
///
/// `None` when no feature is requested, or when the face's tables cannot be
/// shaped; in that case the digits keep their defaults, which is what a
/// browser does with a font that lacks the feature.
#[must_use]
pub fn digit_map(face: Face, size: f32, figures: Figures) -> Option<DigitMap> {
    if !figures.any() {
        return None;
    }
    let font = face_of(face)?;
    let mut features = Vec::new();
    if figures.tabular {
        features.push(FeatureSetting::on(tags::TNUM));
    }
    if figures.proportional {
        features.push(FeatureSetting::on(tags::PNUM));
    }
    if figures.lining {
        features.push(FeatureSetting::on(Tag::new(*b"lnum")));
    }
    if figures.oldstyle {
        features.push(FeatureSetting::on(Tag::new(*b"onum")));
    }
    let plan = ShapePlan::new(
        &font,
        tags::LATN,
        None,
        rune_font::Direction::Ltr,
        &features,
        &[],
    )
    .ok()?;
    let mut buffer = ShapeBuffer::new();
    plan.shape(&font, "0123456789", &[], &mut buffer).ok()?;
    let shaped = buffer.glyphs();
    if shaped.len() != 10 {
        return None;
    }
    let mut gid = [0u16; 10];
    let mut advance = [0f32; 10];
    for (at, glyph) in shaped.iter().enumerate() {
        gid[at] = glyph.gid.0;
        // The advance of the *substituted* glyph at the requested size, from
        // hmtx like every other advance in the pipeline, so a tabular digit
        // and a letter cannot scale through two different paths.
        advance[at] = font
            .advance_width(glyph.gid, Some(size), &[])
            .unwrap_or(0.0);
    }
    Some(DigitMap { gid, advance })
}

/// One character's glyph and advance, figures applied, tracking included.
fn glyph_of(
    font: &FontRef<'_>,
    cmap: &Cmap<'_>,
    digits: Option<&DigitMap>,
    ch: char,
    size: f32,
    tracking: f32,
) -> (u16, f32) {
    if let Some((gid, advance)) = digits.and_then(|map| map.get(ch)) {
        return (gid, advance + tracking);
    }
    let gid = cmap.map_codepoint(ch as u32).unwrap_or_default();
    let advance = font.advance_width(gid, Some(size), &[]).unwrap_or(0.0);
    (gid.0, advance + tracking)
}

/// Break `text` into lines: typed `\n` always, soft wraps at whitespace when
/// `wrap` gives a width. [`Options::clamp`] cuts the tail here, so measuring
/// and drawing cannot disagree about how many lines exist.
///
/// A list narrows the lines rather than widening the block: an outside
/// marker's gutter comes off the wrap width, and an inside marker's slot
/// rides the paragraph indent, so every caller that adds
/// [`crate::list::gutter`] back gets the same total the box was given.
#[must_use]
pub fn lines(text: &str, options: &Options, wrap: Option<f32>) -> Vec<Line> {
    let Some(font) = face_of(options.face) else {
        return Vec::new();
    };
    let Ok(cmap) = font.cmap() else {
        return Vec::new();
    };
    let gutter = crate::list::gutter(text, options);
    let slot = crate::list::slot(text, options);
    let wrap = wrap.map(|w| (w - gutter).max(0.0));
    let effective = Options {
        indent: options.indent + slot,
        ..*options
    };
    let digits = digit_map(options.face, options.size, options.figures);
    let advance = |ch: char| {
        glyph_of(
            &font,
            &cmap,
            digits.as_ref(),
            ch,
            options.size,
            options.tracking,
        )
        .1
    };

    let mut out = Vec::new();
    let mut paragraph_start = 0usize;
    // `split('\n')` yields one empty paragraph for empty text, which is the
    // one empty line an empty text layer still occupies.
    for paragraph in text.split('\n') {
        paragraph_lines(
            paragraph,
            paragraph_start,
            &effective,
            wrap,
            &advance,
            &mut out,
        );
        paragraph_start += paragraph.len() + 1;
    }
    if let Some(clamp) = options.clamp {
        let keep = clamp.max(1) as usize;
        if out.len() > keep {
            out.truncate(keep);
            if let Some(last) = out.last_mut() {
                last.ellipsis = true;
                last.stretch = 0;
            }
        }
    }
    out
}

/// The latest place a soft wrap may happen on the line being built.
struct Breakpoint {
    /// The line's content ends here: where the whitespace run began.
    end: usize,
    /// The advance up to `end`.
    width: f32,
    /// The next line resumes here: past the whitespace run.
    resume: usize,
    /// Inter-word gaps in the kept range, for `text-justify`.
    stretch: u32,
}

/// Lay one paragraph (no `\n` inside) into `out`.
fn paragraph_lines(
    paragraph: &str,
    offset: usize,
    options: &Options,
    wrap: Option<f32>,
    advance: &dyn Fn(char) -> f32,
    out: &mut Vec<Line>,
) {
    let mut start = 0usize;
    let mut pen = options.indent;
    let mut indent = options.indent;
    let mut stretch = 0u32;
    // The advance of the word being walked, so a wrap can carry a half-walked
    // word onto the new line without re-measuring it.
    let mut word = 0.0f32;
    let mut breakpoint: Option<Breakpoint> = None;
    let mut in_space = false;

    for (at, ch) in paragraph.char_indices() {
        let step = advance(ch);
        let breakable = ch == ' ' || ch == '\t';
        if breakable {
            if in_space {
                // The run this breakpoint swallows grows with it.
                if let Some(bp) = &mut breakpoint
                    && bp.resume == at
                {
                    bp.resume = at + ch.len_utf8();
                }
            } else {
                if at > start {
                    breakpoint = Some(Breakpoint {
                        end: at,
                        width: pen,
                        resume: at + ch.len_utf8(),
                        stretch,
                    });
                }
                stretch += 1;
                in_space = true;
            }
            word = 0.0;
        } else {
            in_space = false;
            if let Some(budget) = wrap
                && pen + step > budget
                && let Some(bp) = breakpoint.take()
            {
                out.push(Line {
                    start: offset + start,
                    end: offset + bp.end,
                    width: bp.width,
                    indent,
                    stretch: bp.stretch,
                    ellipsis: false,
                });
                start = bp.resume;
                // The word in progress rode over the wrap; its walked-so-far
                // width opens the new line.
                pen = word;
                indent = 0.0;
                stretch = 0;
            }
            word += step;
        }
        pen += step;
    }
    out.push(Line {
        start: offset + start,
        end: offset + paragraph.len(),
        width: pen,
        indent,
        // A paragraph's last line never justifies.
        stretch: 0,
        ellipsis: false,
    });
}

/// How big a block measures: the widest line, and the lines times the leading.
///
/// This is what the layout engine's leaf measure returns, and it is computed
/// from the same [`lines`] the draw walks, so the box and the ink cannot
/// disagree.
#[must_use]
pub fn extent(text: &str, options: &Options, wrap: Option<f32>) -> (f32, f32) {
    let laid = lines(text, options, wrap);
    // An outside marker's gutter is part of the block: a hugging box must
    // grow by it or the markers would hang outside their own node.
    let gutter = crate::list::gutter(text, options);
    let width = gutter + laid.iter().map(|l| l.width).fold(0.0f32, f32::max);
    let height = laid.len() as f32 * options.leading_px();
    (width, height)
}

/// Where a run of glyphs sits in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    /// Stretch the inter-word gaps of soft-wrapped lines; never the last
    /// line of a paragraph.
    Justify,
}

/// Where the line stack sits in a box taller than it.
///
/// The classes this serialises to are `align-top` / `align-middle` /
/// `align-bottom`. Stated honestly: CSS `vertical-align` positions inline
/// boxes and table cells, not a block's own content, so a browser rendering
/// the exported JSX applies this only where the node is laid out as a cell
/// or flex child. Inside the editor the text node is its own leaf box and
/// the keywords place its line stack, which is what the control means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// One glyph, placed: its id, its pen x, and its baseline y, both relative to
/// the box's top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedGlyph {
    pub gid: u16,
    pub x: f32,
    pub baseline: f32,
}

/// One decoration rule: a thin quad, relative to the box's top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Which rules a flow draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decorations {
    pub underline: bool,
    pub overline: bool,
    pub strike: bool,
}

/// A block of text, flowed into a box and ready to draw.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Flow {
    pub glyphs: Vec<PlacedGlyph>,
    pub rules: Vec<Rule>,
    /// The laid-out stack's size: widest line, lines times leading.
    pub width: f32,
    pub height: f32,
}

/// Flow `text` into a `box_w` by `box_h` box.
///
/// `wrap` is the wrap width: usually `box_w` for a wrapping node, `None`
/// for `whitespace-nowrap`. The box is what alignment, justification,
/// ellipsis and vertical placement measure against.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn flow(
    text: &str,
    options: &Options,
    wrap: Option<f32>,
    box_w: f32,
    box_h: f32,
    align: Align,
    valign: VAlign,
    decorations: Decorations,
) -> Flow {
    let Some(font) = face_of(options.face) else {
        return Flow::default();
    };
    let Ok(cmap) = font.cmap() else {
        return Flow::default();
    };
    let digits = digit_map(options.face, options.size, options.figures);
    let laid = lines(text, options, wrap);
    let leading = options.leading_px();
    let metrics = font.scaled_metrics(Some(options.size), &[]);
    let natural = metrics.ascent - metrics.descent;
    let height = laid.len() as f32 * leading;
    let stack_top = match valign {
        VAlign::Top => 0.0,
        VAlign::Middle => (box_h - height) / 2.0,
        VAlign::Bottom => box_h - height,
    };
    let ellipsis_gid = cmap.map_codepoint('…' as u32).unwrap_or_default();
    let ellipsis_advance = font
        .advance_width(ellipsis_gid, Some(options.size), &[])
        .unwrap_or(0.0)
        + options.tracking;
    // List markers: the outside gutter shifts every line right; each
    // paragraph's first line also gets its marker's glyphs, placed below.
    let gutter = crate::list::gutter(text, options);
    let marker_gap = crate::list::gap(options.size);
    let mut item = 0usize;

    let mut out = Flow {
        glyphs: Vec::new(),
        rules: Vec::new(),
        width: gutter + laid.iter().map(|l| l.width).fold(0.0f32, f32::max),
        height,
    };
    for (index, line) in laid.iter().enumerate() {
        let baseline =
            stack_top + index as f32 * leading + (leading - natural) / 2.0 + metrics.ascent;
        let slice = &text[line.start..line.end];
        let content = line.width - line.indent;
        let avail = box_w - gutter - line.indent;
        // An ellipsis is only as truncated as the box: a clamp of one with no
        // wrap still shows the whole line when it fits.
        let truncating =
            line.ellipsis || (options.clamp == Some(1) && wrap.is_none() && content > avail);
        let budget = if truncating {
            (avail - ellipsis_advance).max(0.0)
        } else {
            f32::INFINITY
        };
        let justify = align == Align::Justify && line.stretch > 0 && !truncating;
        let per_gap = if justify {
            ((avail - content) / line.stretch as f32).max(0.0)
        } else {
            0.0
        };
        let mut pen = gutter
            + line.indent
            + match align {
                Align::Left | Align::Justify => 0.0,
                Align::Center => ((avail - content) / 2.0).max(0.0),
                Align::Right => (avail - content).max(0.0),
            };
        let line_x = pen;
        // A paragraph's first line wears its marker: hanging in the gutter
        // for `list-outside`, flowing just before the text for `list-inside`.
        let starts_paragraph =
            line.start == 0 || text.as_bytes().get(line.start - 1) == Some(&b'\n');
        if starts_paragraph {
            if let Some(marker) = crate::list::marker_text(options.list.marker, item) {
                let end_x = if options.list.inside {
                    pen - marker_gap
                } else {
                    gutter - marker_gap
                };
                crate::list::place_marker(
                    &font,
                    &cmap,
                    &marker,
                    options.size,
                    end_x,
                    baseline,
                    &mut out.glyphs,
                );
            }
            item += 1;
        }
        // Built per line so an ellipsis can drop trailing whitespace before
        // it lands, without reaching back into other lines' glyphs.
        let mut placed: Vec<(char, PlacedGlyph)> = Vec::new();
        let mut in_space = false;
        let mut cut = false;
        for ch in slice.chars() {
            let (gid, step) = glyph_of(
                &font,
                &cmap,
                digits.as_ref(),
                ch,
                options.size,
                options.tracking,
            );
            if truncating && pen - line_x + step > budget {
                cut = true;
                break;
            }
            placed.push((
                ch,
                PlacedGlyph {
                    gid,
                    x: pen,
                    baseline,
                },
            ));
            pen += step;
            let breakable = ch == ' ' || ch == '\t';
            if justify && breakable && !in_space {
                pen += per_gap;
            }
            in_space = breakable;
        }
        if truncating && (cut || line.ellipsis) {
            // Hang the ellipsis after what survived, trailing whitespace
            // dropped so it does not float off the end of a half word.
            while let Some((ch, glyph)) = placed.last() {
                if matches!(ch, ' ' | '\t') {
                    pen = glyph.x;
                    placed.pop();
                } else {
                    break;
                }
            }
            placed.push((
                '…',
                PlacedGlyph {
                    gid: ellipsis_gid.0,
                    x: pen,
                    baseline,
                },
            ));
            pen += ellipsis_advance;
        }
        out.glyphs
            .extend(placed.into_iter().map(|(_, glyph)| glyph));
        rules_for(
            &mut out.rules,
            &metrics,
            options.size,
            line_x,
            pen,
            baseline,
            decorations,
        );
    }
    out
}

/// The decoration quads for one line, from the face's own tables.
///
/// The `post` and `OS/2` offsets are up-positive distances from the baseline
/// to the rule's top; screen y grows down, so each subtracts. A face missing
/// the table falls back to documented fractions of the size.
fn rules_for(
    out: &mut Vec<Rule>,
    metrics: &ScaledMetrics,
    size: f32,
    x0: f32,
    x1: f32,
    baseline: f32,
    decorations: Decorations,
) {
    let w = x1 - x0;
    if w <= 0.0 {
        return;
    }
    let fallback = size * 0.07;
    if decorations.underline {
        let (offset, thickness) = metrics
            .underline
            .map_or((-size * 0.1, fallback), |d| (d.offset, d.thickness));
        out.push(Rule {
            x: x0,
            y: baseline - offset,
            w,
            h: thickness.max(1.0),
        });
    }
    if decorations.strike {
        let (offset, thickness) = metrics
            .strikeout
            .map_or((size * 0.27, fallback), |d| (d.offset, d.thickness));
        out.push(Rule {
            x: x0,
            y: baseline - offset,
            w,
            h: thickness.max(1.0),
        });
    }
    if decorations.overline {
        // Neither font table names an overline; CSS draws it at the ascender.
        let thickness = metrics.underline.map_or(fallback, |d| d.thickness).max(1.0);
        out.push(Rule {
            x: x0,
            y: baseline - metrics.ascent,
            w,
            h: thickness,
        });
    }
}
