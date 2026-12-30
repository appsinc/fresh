//! The primitives every screen is assembled from.
//!
//! **These draw. They do not decide.** A component reaching for application
//! state is a bug — the caller owns the state and passes in what to render.
//! That is what keeps `crates/client` the only place behaviour lives.
//!
//! Every surface takes a [`Palette`], so both themes come from one call site and
//! neither can be forgotten. `cargo xtask check` fails on a literal colour in
//! this crate for the same reason.

use rune::{El, TextStyle, col, el, row, text};

use crate::tokens::{
    Color, Palette, fixed, leading, radius, space, text as size, tracking, weight,
};

/// The smallest type in the ramp, for initials inside a 22px avatar.
///
/// Without it they used `label_style` at 11px, and `PD` overflowed its 22px
/// circle — two avatars side by side read as one smear of letters.
#[must_use]
pub fn micro_style() -> TextStyle {
    TextStyle::new(size::MICRO, f32::from(weight::SEMIBOLD)).lh(leading::MICRO)
}

/// Our type scale, not Rune's. The token work exists so that every glyph on
/// screen traces back to the Paper export — using `rune::tok::type_` here would
/// quietly reintroduce a second scale.
#[must_use]
pub fn label_style() -> TextStyle {
    TextStyle::new(size::LABEL, f32::from(weight::MEDIUM)).lh(leading::LABEL)
}

#[must_use]
pub fn body_style() -> TextStyle {
    TextStyle::new(size::BODY, f32::from(weight::REGULAR)).lh(leading::UI)
}

/// For a thing the person is meant to copy verbatim: a URL, a command, a
/// token. Monospace because a proportional font makes `l` and `1` the same
/// shape, and somebody is going to read this one character at a time.
#[must_use]
pub fn mono_style() -> TextStyle {
    TextStyle::new(size::LABEL, f32::from(weight::REGULAR))
        .lh(leading::UI)
        .mono()
}

/// A tab's own label: 10px medium.
///
/// Medium where [`body_style`] is regular, because a tab label carries the
/// weight of a destination rather than of a sentence, and because at 10px the
/// unselected tabs in a segmented control vanish without it.
#[must_use]
pub fn tab_label_style() -> TextStyle {
    TextStyle::new(size::BODY, f32::from(weight::MEDIUM)).lh(leading::LABEL)
}

/// An instance's repeat count, as the artboard writes it: `×3`.
///
/// Monospace and regular, a step below [`chip_style`]: the count qualifies the
/// name beside it rather than competing with it.
#[must_use]
pub fn micro_mono_style() -> TextStyle {
    TextStyle::new(size::MICRO, f32::from(weight::REGULAR))
        .lh(leading::MICRO)
        .mono()
}

/// A breakpoint chip: monospace, 8px, medium.
///
/// The one place the artboard asks for medium explicitly, because at 8px a
/// regular weight on a lit chip disappears into its own background.
#[must_use]
pub fn chip_style() -> TextStyle {
    TextStyle::new(size::MICRO, f32::from(weight::MEDIUM))
        .lh(leading::MICRO)
        .mono()
}

/// A measurement read at a glance: a frame size, a coordinate, a percentage.
///
/// Monospace so a column of them lines up by digit, and 9px/12 rather than
/// [`mono_style`]'s 9px/14 because this sits in a 28px strip where two extra
/// points of leading push it off centre.
#[must_use]
pub fn mono_label_style() -> TextStyle {
    TextStyle::new(size::LABEL, f32::from(weight::REGULAR))
        .lh(leading::LABEL)
        .mono()
}

/// Secondary chrome text at its drawn weight.
///
/// **Regular, where [`label_style`] is medium.** The artboards set a weight
/// only where they want one, and the status strip is not one of those places;
/// at 9px the difference between the two is clearly visible.
#[must_use]
pub fn status_style() -> TextStyle {
    TextStyle::new(size::LABEL, f32::from(weight::REGULAR)).lh(leading::LABEL)
}

/// A section header: 9px, medium, uppercase, open tracking.
///
/// The tracking is what makes uppercase readable at this size. Without it the
/// letters of "COMPONENTS" run together into one block, which is why the
/// artboard sets `--tracking-caps` on every one of these and why dropping it
/// is not a detail.
#[must_use]
pub fn caps_style() -> TextStyle {
    TextStyle::new(size::LABEL, f32::from(weight::MEDIUM))
        .lh(leading::LABEL)
        .tracking(tracking::CAPS)
}

#[must_use]
pub fn ui_style() -> TextStyle {
    TextStyle::new(size::UI, f32::from(weight::MEDIUM)).lh(leading::UI)
}

/// A modal or panel heading: the step between body and title.
#[must_use]
pub fn heading_style() -> TextStyle {
    TextStyle::new(size::HEADING, f32::from(weight::SEMIBOLD)).lh(leading::HEADING)
}

#[must_use]
pub fn title_style() -> TextStyle {
    TextStyle::new(size::TITLE, f32::from(weight::SEMIBOLD)).lh(leading::TITLE)
}

/// What names the page you are on.
///
/// **A size up from a section title, and tighter.** At 20px the heading sat
/// in the same register as the cards under it and the screen had no entry
/// point; the reference tools all open with a large, quiet word. Tracking
/// comes in because large type set at default spacing reads loose.
#[must_use]
pub fn page_style() -> TextStyle {
    // **Medium, not semibold.** At this size semibold reads as a shout; the
    // tools we are measuring against all set their page title in a regular
    // or medium weight and let the size do the work.
    TextStyle::new(size::DISPLAY, f32::from(weight::MEDIUM))
        .lh(leading::DISPLAY)
        .tracking(-0.02)
}

/// Bridge a token colour into Rune's.
///
/// Tokens stay framework-free so `crates/canvas` could use them without
/// breaking D-006, which means exactly one place performs this conversion.
#[must_use]
pub fn c(v: Color) -> rune::Color {
    rune::Color::srgba_u8(v.r, v.g, v.b, v.a)
}

/// The same colour at a fraction of its alpha.
///
/// **It multiplies the colour's own alpha rather than replacing it**, which is
/// what `color-mix` does in the Paper export. Replacing it makes
/// `--color-line` (already 8% white) jump to 40% the moment anything is
/// disabled, so a disabled row drew a *stronger* rule than an enabled one.
#[must_use]
pub fn fade(v: Color, by: f32) -> Color {
    Color {
        a: (f32::from(v.a) * by).round().clamp(0.0, 255.0) as u8,
        ..v
    }
}

/// Fully transparent — a ghost button's fill, and an unselected tree row.
#[must_use]
pub fn clear() -> rune::Color {
    rune::Color::srgba_u8(0, 0, 0, 0)
}

/// How much weight a button carries. Figma's vocabulary, not Tailwind's (D-022).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// The one action a screen wants you to take.
    Primary,
    /// Available, not urged.
    Secondary,
    /// Present but quiet — toolbar and menu actions.
    Ghost,
    /// Destructive. The one action a person should not take by accident.
    ///
    /// Filled rather than outlined, because the thing that makes a delete
    /// safe is being unmistakable at a glance — and `reject` against
    /// `on_accent` is the only pair in the palette that cannot be read as
    /// ordinary furniture.
    Danger,
}

/// A button. `key` is required because Rune needs stable identity across frames
/// for motion and accessibility to work.
#[must_use]
pub fn button(key: &str, label: &str, emphasis: Emphasis, p: Palette) -> El {
    build(key, label, None, emphasis, p)
}

/// [`button`] with an icon before its label.
///
/// A second function rather than an `Option<&Icon>` on [`button`]: the dozens
/// of plain buttons in the product would all have to pass `None`, and an
/// argument that is almost always absent is an argument nobody reads.
#[must_use]
pub fn button_icon(
    key: &str,
    label: &str,
    icon: &'static rune::Icon,
    emphasis: Emphasis,
    p: Palette,
) -> El {
    build(key, label, Some(icon), emphasis, p)
}

fn build(
    key: &str,
    label: &str,
    icon: Option<&'static rune::Icon>,
    emphasis: Emphasis,
    p: Palette,
) -> El {
    let (fill, fg, border) = match emphasis {
        Emphasis::Primary => (c(p.accent), c(p.on_accent), None),
        Emphasis::Secondary => (c(p.panel), c(p.text), Some(c(p.line_strong))),
        Emphasis::Ghost => (clear(), c(p.text_dim), None),
        // White rather than `on_accent`: `on_accent` is the dark green the
        // accent is read against, and it disappears on crimson.
        Emphasis::Danger => (c(p.reject), rune::Color::srgba_u8(255, 255, 255, 255), None),
    };

    let mut b = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(28.0)
        // A touch tighter with an icon: the glyph's own sidebearing reads as
        // padding, so the same number looks wider on an icon button.
        .px(if icon.is_some() { space::S4 } else { space::S5 })
        .gap(space::S3)
        .radius(radius::CONTROL)
        .fill(fill);
    if let Some(glyph) = icon {
        b = b.child(rune::icon(glyph, 13.0).color(fg));
    }
    b = b.child(text(label).font(body_style()).color(fg));

    if let Some(stroke) = border {
        b = b.border(1.0, stroke);
    }
    b
}

/// How long a copy confirmation stays up.
///
/// Long enough to read without looking for it, short enough that the button
/// is back to saying what it does before you want it again. A confirmation
/// that lingers becomes a label.
pub const COPIED_FOR: f64 = 1.8;

/// The button on anything copyable, in one of its two states.
///
/// **It changes rather than announcing.** A toast in the corner makes you
/// look away from the thing you just clicked to find out whether the click
/// worked; the answer belongs on the control. The check is `accept` because
/// that is the palette's word for "this went well", and it comes from the
/// icon registry like every other glyph (`AGENTS.md`).
#[must_use]
pub fn copy_button(key: &str, copied: bool, p: Palette) -> El {
    let (label, tone) = if copied {
        ("Copied", p.accept)
    } else {
        ("Copy", p.text_dim)
    };
    let mut b = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(28.0)
        .gap(space::S3)
        .px(space::S4)
        .radius(radius::CONTROL)
        .fill(clear());
    if copied {
        b = b.child(rune::icon(&crate::icon::CONFIRM, 14.0).color(c(tone)));
    }
    b.child(text(label.to_owned()).font(body_style()).color(c(tone)))
}

/// The bare text input, styled. **The caller binds it** with `.on_edit(..)`
/// and `.on_submit(..)`, then wraps it in [`field_shell`].
///
/// # Two functions, because one of them was a silent bug
///
/// The first version returned the bordered well with the input *inside* it, so
/// the caller's `.on_edit(..)` landed on the wrapper — a plain row with no
/// input spec, where that builder does nothing at all. No error, no warning:
/// the dialog drew a field, focused it, and dropped every keystroke. Handing
/// the input back directly makes the binding land on the only element that
/// can hold it.
#[must_use]
pub fn input(edit: &rune::TextEdit, placeholder: &str, p: Palette) -> El {
    rune::text_input(edit, body_style())
        .key("input")
        .focusable(true)
        .single_line()
        .grow(1.0)
        .color(c(p.text))
        .caret_color(c(p.accent))
        .placeholder(placeholder.to_owned(), c(p.text_faint))
}

/// The well an [`input`] sits in: fill, hairline, and the ring that says where
/// typing goes.
///
/// Focus used to be a one-pixel colour change on the border, which on a dark
/// panel is almost invisible. A focused field now carries a ring *outside* its
/// border, the way every platform draws one.
#[must_use]
pub fn field_shell(key: &str, p: Palette, input: El) -> El {
    row()
        .key(key)
        .center_y()
        .h(32.0)
        .px(space::S4)
        .grow(1.0)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line_strong))
        .focus_ring_for("input", 2.0, 1.0, c(p.accent))
        .focus_ring_radius(radius::CONTROL + 1.0)
        .child(input)
}

/// A field as a **picture** of one, for the gallery screens that document the
/// design system.
///
/// Those screens are renders of what a control looks like in each state, not
/// working controls — F-2 shows an empty field beside a focused one, and
/// neither is attached to anything. Keeping them separate is what lets
/// [`field`] be a real input without the gallery needing ten `TextEdit`s it
/// would never read.
#[must_use]
pub fn field_static(key: &str, value: &str, placeholder: &str, focused: bool, p: Palette) -> El {
    let empty = value.is_empty();
    let shown = if empty { placeholder } else { value };
    let fg = if empty { p.text_faint } else { p.text };
    let stroke = if focused { p.accent } else { p.line_strong };

    row()
        .key(key)
        .role("textbox")
        .label(placeholder)
        .focusable(true)
        .center_y()
        .h(28.0)
        .px(space::S4)
        .w(160.0)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(stroke))
        .child(text(shown).font(body_style()).color(c(fg)))
}

/// A small status or metadata pill.
#[must_use]
pub fn chip(key: &str, label: &str, tone: Color, p: Palette) -> El {
    row()
        .key(key)
        .center()
        .h(18.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(p.well))
        .child(text(label).font(label_style()).color(c(tone)))
}

/// An on/off switch. The knob sits at one end or the other; Rune springs it.
#[must_use]
pub fn toggle(key: &str, on: bool, label: &str, p: Palette) -> El {
    let track = if on { c(p.accent) } else { c(p.line_strong) };
    let knob = el()
        .key("knob")
        .size(14.0, 14.0)
        .radius(7.0)
        // **`KNOB`, not `on_accent`.** The knob also sits on the OFF track
        // (`line_strong`), where the dark theme's on-accent — emerald-950 —
        // would be a dark disc on a dark bar. A switch knob is a physical
        // object, not text on an accent.
        .fill(c(fixed::KNOB))
        // **The knob reads by its edge, not by its luminance.** White on an
        // emerald ON track is 1.9:1, which is what every platform switch ships
        // — and every one of them casts a shadow to give the disc a boundary.
        // Without it the knob dissolves into the track at the one moment it is
        // meant to be reporting state.
        .box_shadows_slice(&[rune::Shadow::core_animation(
            0.0,
            1.0,
            1.5,
            rune::Color::srgba_u8(0, 0, 0, 64),
        )])
        .absolute(if on { 17.0 } else { 3.0 }, 3.0);

    el().key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(34.0, 20.0)
        .radius(radius::PILL)
        .fill(track)
        .child(knob)
}

/// A labelled section inside a panel. The inspector is made of these.
#[must_use]
pub fn section(key: &str, title: &str, p: Palette, body: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(space::S4)
        .padding(space::S5)
        .child(text(title).font(label_style()).color(c(p.text_faint)))
        .child(body)
}

/// What a layer is, for the one purpose of drawing it differently.
///
/// Mirrors `client::tree::Kind` rather than importing it: `client` depends on
/// `ui`, so the arrow cannot point back. Three variants is a small price for
/// keeping the dependency acyclic, and the mapping is one `match` in the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerKind {
    #[default]
    Frame,
    Text,
    /// An instance of a component. Drawn in the accent colour and its own
    /// diamond glyph, which is how D-16's artboard tells an instance from a
    /// frame at a glance.
    Instance,
}

/// One row in the layer tree. `depth` indents; `selected` is the caller's state.
///
/// Every layer draws as a frame. Use [`layer_row`] where the kind is known —
/// this stays because most panels list pages and files rather than layers, and
/// giving them a kind they do not have would be noise.
#[must_use]
pub fn tree_row(key: &str, label: &str, depth: u8, selected: bool, p: Palette) -> El {
    layer_row(
        key,
        &Layer {
            label,
            depth,
            selected,
            ..Layer::default()
        },
        p,
    )
}

/// One row in the layer tree, drawn as what it is.
#[must_use]
/// One row of the layers tree, from D-16's `LayerTree`.
///
/// A struct rather than seven positional arguments: `depth` and the two
/// booleans beside it are the kind of parameter list where a transposition
/// compiles and the render still looks like a tree.
#[derive(Debug, Default)]
pub struct Layer<'a> {
    pub label: &'a str,
    pub depth: u8,
    pub kind: LayerKind,
    pub selected: bool,
    /// Whether the disclosure triangle points down, or `None` for a layer with
    /// no children. **`None` still reserves the triangle's width**, because a
    /// tree whose childless rows sit 9px to the left of their siblings reads
    /// as a broken indent rather than as a leaf.
    pub open: Option<bool>,
    /// What an instance repeats, as the artboard writes it: `×3`.
    pub count: Option<&'a str>,
}

#[must_use]
pub fn layer_row(key: &str, layer: &Layer<'_>, p: Palette) -> El {
    layer_row_with(key, layer, None, p)
}

/// A layer row whose disclosure triangle carries a handler.
#[must_use]
pub fn layer_row_with(key: &str, layer: &Layer<'_>, fold: Option<El>, p: Palette) -> El {
    layer_row_named(key, layer, fold, None, p)
}

/// [`layer_row_with`], with the name replaced by an element of the caller's.
///
/// **For renaming in place.** The row is the only place a layer's name is
/// written, so a rename that opened a dialog was a rename that happened
/// somewhere other than where the name is. `crates/ui` cannot know what a
/// text field is bound to, so the caller hands one in and this keeps the row's
/// geometry identical: the same indent, the same glyph lane, the same height.
/// A row that changed shape when it entered edit mode would jump under the
/// pointer that started the edit.
#[must_use]
pub fn layer_row_named(
    key: &str,
    layer: &Layer<'_>,
    fold: Option<El>,
    name: Option<El>,
    p: Palette,
) -> El {
    // An instance keeps its colour whether or not it is selected, so the one
    // row you are looking at is not the one row that stops telling you what it
    // is. **Since D-090 the accent is ink, so this is no longer a hue
    // difference**: an instance reads as full-strength text where a frame is
    // `text_dim`, and the diamond glyph carries the rest. That is weaker than a
    // colour and it is deliberate, because the one reserved hue we had belongs
    // to the agent and nothing else (D-021).
    let fg = match (layer.kind, layer.selected) {
        // The artboard writes `--color-accent-bright` here and `--color-accent`
        // on the glyph. In the dark palette those are #FFFFFF and #ECEDEE, a
        // difference of seven units that nobody can see, and in the light
        // palette there is no `-bright` token at all. So both take the accent:
        // inventing a light counterpart for an invisible distinction would put
        // a colour in the palette that no artboard asked for.
        (LayerKind::Instance, _) => p.accent,
        (_, true) => p.text,
        (_, false) => p.text_dim,
    };
    // The glyph is a step dimmer than the label it sits beside, which is what
    // stops a column of icons from competing with the names.
    let glyph = match layer.kind {
        LayerKind::Instance => p.accent,
        _ => p.text_faint,
    };
    // `well`, not `raised`: in the light palette `raised` is #FFFFFF, the same
    // as `bg`, so a selected row would be invisible. Caught by rendering both.
    let fill = if layer.selected { c(p.well) } else { clear() };
    let icon = match layer.kind {
        LayerKind::Frame => &crate::icon::FRAME,
        // `TYPE`, the serif T, not `TEXT_LAYER`, which is a stacked-layers
        // glyph. The artboard draws a T and the two are easy to confuse by
        // name alone — caught by putting the render beside the artboard.
        LayerKind::Text => &crate::icon::TYPE,
        LayerKind::Instance => &crate::icon::INSTANCE,
    };

    // **Its own element, so it can carry its own handler.** Drawn inside the
    // row's press area a click on the triangle selected the layer instead of
    // folding it, which is why the triangle did nothing for as long as it
    // existed. The caller attaches the fold.
    let disclosure = match layer.open {
        Some(open) => row()
            .key("fold")
            .center()
            .size(DISCLOSURE + 6.0, DISCLOSURE + 6.0)
            .child(
                rune::icon(
                    if open {
                        &crate::icon::CHEVRON
                    } else {
                        &crate::icon::CHEVRON_RIGHT
                    },
                    DISCLOSURE,
                )
                .color(c(p.text_faint)),
            ),
        None => el().key("leaf").size(DISCLOSURE + 6.0, 1.0),
    };

    let mut r = row()
        .key(key)
        .role("treeitem")
        .label(layer.label)
        .focusable(true)
        .center_y()
        .w_full()
        .h(24.0)
        .gap(space::S3)
        // The indent is padding, not a spacer element, so the row's fill still
        // runs the full width of the panel when it is selected. A spacer put
        // the highlight's left edge under the deepest child's glyph.
        .pl(LAYER_PAD + f32::from(layer.depth) * LAYER_INDENT)
        .pr(space::S4)
        .radius(radius::CONTROL)
        .fill(fill)
        .child(match (fold, layer.open) {
            (Some(fold), Some(_)) => fold,
            _ => disclosure,
        })
        .child(rune::icon(icon, GLYPH).color(c(glyph)))
        .child(name.unwrap_or_else(|| text(layer.label).font(body_style()).color(c(fg)).grow(1.0)));
    if let Some(count) = layer.count {
        r = r.child(text(count).font(micro_mono_style()).color(c(p.text_faint)));
    }
    r
}

/// The disclosure triangle's box, the layer glyph's box, and the tree's indent
/// step: the artboard's numbers.
const DISCLOSURE: f32 = 9.0;
const GLYPH: f32 = 12.0;
const LAYER_PAD: f32 = 6.0;
const LAYER_INDENT: f32 = 12.0;

/// What a numeric field shows to the left of its value.
///
/// A letter or a glyph, never both: the artboard's `NumField` ignores `lead`
/// when `leadIcon` is set, and a field carrying `W` *and* a width mark says the
/// same thing twice in a 24px box.
#[derive(Debug, Clone, Copy)]
pub enum Lead {
    /// A short prefix letter, Figma style: `X`, `Y`, `W`, `H`.
    Letter(&'static str),
    /// A glyph that names the measurement.
    Glyph(&'static rune::Icon),
    /// Nothing: the value fills the field.
    None,
}

/// A numeric field, from D-16's `NumField`. The inspector's workhorse.
///
/// **`Mixed` is a state, not a string.** A multi-selection whose nodes disagree
/// shows the word in `text_faint` rather than a value, and making that a
/// variant rather than a caller-supplied `"Mixed"` is what stops one panel
/// rendering it in the value colour while another greys it.
#[derive(Debug)]
pub struct NumField<'a> {
    pub lead: Lead,
    pub value: &'a str,
    /// The nodes disagree. Shows "Mixed", dimmed, whatever `value` says.
    pub mixed: bool,
    /// Not editable here: a position inside an auto-layout parent is the
    /// parent's to decide, so the field reports it rather than taking it.
    pub disabled: bool,
    /// Draw a trailing caret, for a field that is really a select.
    pub dropdown: bool,
    /// A fixed width, or `None` to fill the space available.
    pub width: Option<f32>,
    /// The keyboard is on this field. Drawn as a ring rather than a fill, so a
    /// focused field and a selected row stay distinguishable.
    pub focused: bool,
}

impl Default for NumField<'_> {
    fn default() -> Self {
        Self {
            lead: Lead::None,
            value: "",
            mixed: false,
            disabled: false,
            dropdown: false,
            width: None,
            focused: false,
        }
    }
}

#[must_use]
pub fn num_field(key: &str, field: &NumField<'_>, p: Palette) -> El {
    let dim = |color: Color| {
        if field.disabled {
            fade(color, crate::tokens::opacity::DISABLED)
        } else {
            color
        }
    };
    let mut f = row()
        .key(key)
        .center_y()
        .gap(5.0)
        .h(24.0)
        .pl(space::S3)
        .pr(if field.dropdown { space::S2 } else { space::S3 })
        .radius(radius::CONTROL)
        .fill(c(dim(p.well)));
    if field.focused {
        f = f.border(1.0, c(p.accent));
    }
    f = match field.lead {
        Lead::Letter(letter) => {
            f.child(text(letter).font(body_style()).color(c(dim(p.text_faint))))
        }
        Lead::Glyph(icon) => f.child(rune::icon(icon, 11.0).color(c(dim(p.text_faint)))),
        Lead::None => f,
    };
    f = f.child(
        text(if field.mixed { "Mixed" } else { field.value })
            .font(body_style())
            .color(c(dim(if field.mixed { p.text_faint } else { p.text })))
            .grow(1.0),
    );
    if field.dropdown {
        f = f.child(rune::icon(&crate::icon::CHEVRON, 8.0).color(c(dim(p.text_faint))));
    }
    match field.width {
        Some(w) => f.w(w),
        None => f.grow(1.0),
    }
}

/// A 24px square that holds one 13px glyph: the inspector's icon button.
///
/// Everything in the align row, the flip pair and the section-header add
/// controls is one of these, which is why it is a function rather than six
/// copies of the same four builder calls.
#[must_use]
pub fn icon_cell(key: &str, icon: &'static rune::Icon, on: bool, p: Palette) -> El {
    row()
        .key(key)
        .center()
        .size(24.0, 24.0)
        .radius(radius::CONTROL)
        .fill(if on { c(p.well) } else { clear() })
        .child(rune::icon(icon, 13.0).color(c(if on { p.text } else { p.text_dim })))
}

/// One row of the pages list, from D-16's `PagesList`.
///
/// The tick is the whole point of the row: a page list with only a highlight
/// tells you which row is hovered, not which page you are on, and those are
/// different questions the moment the pointer moves.
#[must_use]
pub fn page_row(key: &str, label: &str, active: bool, p: Palette) -> El {
    let mut r = row()
        .key(key)
        .role("treeitem")
        .label(label)
        .focusable(true)
        .center_y()
        .w_full()
        .h(24.0)
        .gap(7.0)
        .pl(9.0)
        .pr(space::S4)
        .radius(radius::CONTROL)
        .fill(if active { c(p.well) } else { clear() })
        .child(rune::icon(&crate::icon::PAGE, GLYPH).color(c(if active {
            p.text_dim
        } else {
            p.text_faint
        })))
        .child(
            text(label)
                .font(body_style())
                .color(c(if active { p.text } else { p.text_dim }))
                .grow(1.0),
        );
    if active {
        r = r.child(rune::icon(&crate::icon::CONFIRM, 10.0).color(c(p.accent)));
    }
    r
}
