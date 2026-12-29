//! The editor screens. All three are the same shell with one difference each,
//! which is exactly how `0013-v1-screens.md` describes them.

use client::Editor;
use client::tree::{self, Kind};
use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{
    TabKind, artwork_frame, field_row, inspector, prop_header, rail, rail_header, rail_tabs,
    section_header, section_row, tab, tab_bar, toolbar,
};
use ui::control::{Emphasis, Layer, LayerKind, body_style, button, layer_row, page_row, ui_style};
use ui::tokens::{Palette, space};

/// `client`'s kind, as the one `ui` draws.
///
/// Two enums because `client` depends on `ui` and the arrow cannot point back.
/// One `match` is a cheap price for an acyclic graph.
const fn layer_kind(kind: Kind) -> LayerKind {
    match kind {
        Kind::Frame => LayerKind::Frame,
        Kind::Text => LayerKind::Text,
        Kind::Instance => LayerKind::Instance,
    }
}

pub(super) fn left_rail(p: Palette, editor: &Editor, file: &str) -> El {
    let mut layers = col().key("layers").w_full().px(space::S2);
    for (i, row) in tree::rows(editor).into_iter().enumerate() {
        layers = layers.child(
            layer_row(
                &format!("l{i}"),
                &Layer {
                    label: &row.label,
                    depth: row.depth,
                    kind: layer_kind(row.kind),
                    selected: row.selected,
                    // Every tree is fully walked, so an expandable row is an
                    // open one. Collapsing is D-24's, and a triangle that
                    // pointed right while its children were plainly listed
                    // under it would be a control lying about its own state.
                    open: row.expandable.then_some(true),
                    count: None,
                },
                p,
            )
            // The layers panel is a way to select, not only a way to look.
            // This is the one interaction the shell itself implies.
            .on_press(move |st: &mut crate::State| st.select_nth(i)),
        );
    }

    rail(
        p,
        vec![
            rail_header("file", file, p),
            // The three panels the rail can show. Design is the only one built;
            // the other two are D-26 and D-27 and are not pretended to work.
            rail_tabs(
                "rail-tabs",
                &[("Design", true), ("Components", false), ("Theme", false)],
                p,
            ),
            section_row(
                "pages-h",
                "Pages",
                Some(&ui::icon::PAGE),
                Some(true),
                None,
                p,
            ),
            // **One page, because the document has one.** D-16's artboard
            // lists Desktop, Mobile and Components, which is a file with three
            // of them; ours has a single page and says so. Pages as a real
            // level of the tree are D-25, and three invented rows here would
            // be two controls that select nothing.
            col()
                .key("pages")
                .w_full()
                .px(space::S2)
                .child(page_row("pg0", file, true, p)),
            el().key("rule").w_full().h(1.0).fill(c(p.line)),
            section_row(
                "layers-h",
                "Layers",
                Some(&ui::icon::LAYERS),
                Some(true),
                None,
                p,
            ),
            layers,
        ],
    )
}

/// The inspector, reading the editor's selection.
///
/// It takes the `Editor` rather than a name, because a panel handed a string
/// cannot be wrong in an interesting way and this one was: the fixture printed
/// `"Button · Primary"` while the tree beside it highlighted `Order summary`.
/// Reading the selection makes that disagreement unrepresentable.
pub(super) fn live_inspector(p: Palette, editor: &Editor, field: usize, active: doc::Active) -> El {
    let Some(node) = editor.selection().key() else {
        return right_inspector(p, None);
    };
    let name = editor
        .document()
        .get(node, tree::NAME)
        .unwrap_or("Layer")
        .to_string();
    let node_kind = Kind::from_tag(
        editor
            .document()
            .get(node, client::tree::TAG)
            .unwrap_or_default(),
    );

    // One focus order across the whole panel, so `Tab` walks the inspector
    // rather than one section of it, and the row that draws focused is the row
    // `[` and `]` move. Two lists that agreed by luck is how a drawn row and an
    // edited row drift apart, which they did here once already.
    let offset = crate::inspector::focus_rows(editor)
        .iter()
        .filter(|f| matches!(f, crate::inspector::Focus::Variant(_)))
        .count();

    let props: Vec<(&str, &str, String)> = crate::document::inspector_fields(editor, node);
    let value_of = |label: &str| {
        props
            .iter()
            .find(|(_, l, _)| *l == label)
            .map_or_else(|| crate::document::EMPTY.to_owned(), |(_, _, v)| v.clone())
    };

    let mut sections = vec![
        inspector_top(p),
        node_header(p, &name, node_kind),
        align_row(p),
        prop_header("pos-h", "Position", None, p),
        position_group(p, &value_of("X"), &value_of("Y")),
        inspector_rule("r-pos", p),
        prop_header(
            "al-h",
            "Auto layout",
            Some(ui::control::icon_cell("al-add", &ui::icon::ADD, false, p)),
            p,
        ),
        auto_layout_group(p, editor, node, active, field, offset),
        inspector_rule("r-al", p),
        prop_header("ap-h", "Appearance", None, p),
        appearance_group(p, &value_of("Opacity"), &value_of("Radius")),
        inspector_rule("r-ap", p),
        prop_header("fill-h", "Fill", None, p),
        fill_group(p, editor, node, active),
        inspector_rule("r-fill", p),
        // **Ours, not D-16's.** The artboard puts Stroke, Effects and Export
        // here; none of the three is in the document format yet, and three
        // headers with nothing under them would be furniture. The theme is
        // real, it is what the fills above resolve against, and `V` cycles it.
        prop_header("th-h", "Theme", None, p),
        theme_swatches(p, editor, active),
    ];
    // Variants belong to an instance and nothing else, so the section is absent
    // rather than empty when the selection is a frame.
    if node_kind == Kind::Instance {
        sections.insert(3, variants_panel(p, editor, field));
    }
    inspector(p, sections)
}

/// A 1px rule between property groups.
fn inspector_rule(key: &str, p: Palette) -> El {
    el().key(key).w_full().h(1.0).fill(c(p.line))
}

/// The inspector's top bar: who else is here, the zoom, Share, and the link.
fn inspector_top(p: Palette) -> El {
    row()
        .key("ins-top")
        .w_full()
        .h(40.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .child(
            row()
                .key("zoom")
                .center_y()
                .gap(3.0)
                .grow(1.0)
                // **100% because the canvas is at 100%.** The viewport has no
                // zoom control yet (D-23), so this reports the one scale the
                // canvas draws at rather than offering a figure to change.
                .child(
                    text("100%")
                        .font(ui::control::mono_label_style())
                        .color(c(p.text_dim)),
                ),
        )
        .child(button("share", "Share", Emphasis::Primary, p))
        .child(ui::control::icon_cell("link", &ui::icon::LINK, false, p))
}

/// The selected node's name, with its kind's glyph.
fn node_header(p: Palette, name: &str, kind: Kind) -> El {
    row()
        .key("node")
        .w_full()
        .h(32.0)
        .center_y()
        .gap(space::S3)
        .pl(space::S5)
        .pr(space::S3)
        // The node's own kind, not a hardcoded diamond. The layer rail stopped
        // guessing this once; an inspector header that still called every frame
        // an instance is the same defect one panel along.
        .child(
            rune::icon(kind_icon(kind), 13.0).color(c(if kind == Kind::Instance {
                p.accent
            } else {
                p.text_dim
            })),
        )
        .child(
            text(name.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(rune::icon(&ui::icon::RESET, 14.0).color(c(p.text_faint)))
}

/// Align and distribute, as D-16 draws them: six cells, a gap, then two more.
fn align_row(p: Palette) -> El {
    use ui::control::icon_cell;
    row()
        .key("align")
        .w_full()
        .h(32.0)
        .center_y()
        .gap(space::S1)
        .px(space::S4)
        .child(icon_cell("a-l", &ui::icon::ALIGN_LEFT, false, p))
        .child(icon_cell("a-c", &ui::icon::ALIGN_CENTER, false, p))
        .child(icon_cell("a-r", &ui::icon::ALIGN_RIGHT, false, p))
        .child(el().key("a-sp").w(space::S3).h(1.0))
        .child(icon_cell("a-t", &ui::icon::ALIGN_TOP, false, p))
        .child(icon_cell("a-m", &ui::icon::ALIGN_MIDDLE, false, p))
        .child(icon_cell("a-b", &ui::icon::ALIGN_BOTTOM, false, p))
        .child(row().key("a-grow").grow(1.0))
        .child(icon_cell("a-d", &ui::icon::DISTRIBUTE_V, false, p))
        .child(icon_cell("a-more", &ui::icon::MORE, false, p))
}

/// X and Y, then rotation and the two flips.
///
/// **X and Y are disabled, and that is the document being honest.** Every frame
/// in the subset is auto layout (D-033), so a child's position is its parent's
/// to decide; a field that accepted a number here would be a control whose
/// value the next layout pass silently discards.
fn position_group(p: Palette, x: &str, y: &str) -> El {
    use ui::control::{Lead, NumField, icon_cell, num_field};
    ui::chrome::prop_group(
        "pos",
        vec![
            row()
                .key("xy")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-x",
                    &NumField {
                        lead: Lead::Letter("X"),
                        value: x,
                        disabled: true,
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-y",
                    &NumField {
                        lead: Lead::Letter("Y"),
                        value: y,
                        disabled: true,
                        ..NumField::default()
                    },
                    p,
                )),
            row()
                .key("rot")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(num_field(
                    "f-rot",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::ANGLE),
                        value: "0\u{00B0}",
                        ..NumField::default()
                    },
                    p,
                ))
                .child(
                    row()
                        .key("flips")
                        .center_y()
                        .gap(space::S1)
                        .child(icon_cell("flip-h", &ui::icon::FLIP_H, false, p))
                        .child(icon_cell("flip-v", &ui::icon::FLIP_V, false, p)),
                ),
        ],
    )
}

/// Opacity and corner radius.
fn appearance_group(p: Palette, opacity: &str, radius: &str) -> El {
    use ui::control::{Lead, NumField, num_field};
    ui::chrome::prop_group(
        "ap",
        vec![
            row()
                .key("ap-row")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-op",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::OPACITY),
                        value: opacity,
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-rad",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::RADIUS),
                        value: radius,
                        ..NumField::default()
                    },
                    p,
                )),
        ],
    )
}

/// The node's resolved fill: a swatch, its hex, and its alpha.
///
/// Resolved through the component library and the document's theme, which is
/// the same path the canvas takes — so the swatch and the rectangle on screen
/// cannot disagree.
fn fill_group(p: Palette, editor: &Editor, node: crdt::NodeId, active: doc::Active) -> El {
    let library = client::component::library(editor);
    let theme = crate::document::theme(editor);
    let rgba = client::paint::fill_with(editor, node, active, &library, &theme);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(rgba[0]), byte(rgba[1]), byte(rgba[2]));
    ui::chrome::prop_group(
        "fill",
        vec![
            row()
                .key("fill-row")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    el().key("sw")
                        .size(16.0, 16.0)
                        .radius(3.0)
                        .fill(rune::Color::srgba_u8(r, g, b, 255))
                        .border(1.0, c(p.line)),
                )
                .child(
                    text(format!("{r:02X}{g:02X}{b:02X}"))
                        .font(ui::control::mono_label_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(format!("{}%", (rgba[3] * 100.0).round() as i32))
                        .font(ui::control::mono_label_style())
                        .color(c(p.text_dim)),
                ),
        ],
    )
}

/// Direction, gap, padding, alignment and sizing, read from the class string.
///
/// Every value here is the node's real layout (0034), so the panel cannot
/// disagree with the canvas: both read the same class string.
fn auto_layout_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    field: usize,
    offset: usize,
) -> El {
    use ui::control::{Lead, NumField, num_field};
    let rows = crate::document::layout_fields(editor, node, active);
    let get = |label: &str| {
        rows.iter()
            .find(|(l, _)| *l == label)
            .map_or_else(String::new, |(_, v)| v.clone())
    };
    // A frame that is not auto layout has no direction or gap, and showing
    // zeroes would invent values it does not have.
    if rows.len() == 1 {
        return ui::chrome::prop_group(
            "al",
            vec![num_field(
                "f-none",
                &NumField {
                    value: "None",
                    disabled: true,
                    ..NumField::default()
                },
                p,
            )],
        );
    }
    let focused = |index: usize| index + offset == field;
    ui::chrome::prop_group(
        "al",
        vec![
            row()
                .key("al-dir")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-dir",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::AUTO_LAYOUT),
                        value: &get("Direction"),
                        dropdown: true,
                        focused: focused(0),
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-align",
                    &NumField {
                        value: &get("Align"),
                        dropdown: true,
                        focused: focused(3),
                        ..NumField::default()
                    },
                    p,
                )),
            row()
                .key("al-space")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-gap",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::GAP),
                        value: &get("Gap"),
                        focused: focused(1),
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-pad",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::PADDING),
                        value: &get("Padding"),
                        focused: focused(2),
                        ..NumField::default()
                    },
                    p,
                )),
            row()
                .key("al-size")
                .w_full()
                .gap(space::S3)
                // `W` and `H` as letters, not glyphs. The artboard draws a
                // width mark and a height mark; IconMCP has neither, both are
                // requested, and the design system's own letter prefix is the
                // right stand-in in the meantime. Substituting a similar icon
                // is the thing the icon rule exists to stop.
                .child(num_field(
                    "f-w",
                    &NumField {
                        lead: Lead::Letter("W"),
                        value: &get("Width"),
                        dropdown: true,
                        focused: focused(4),
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-h",
                    &NumField {
                        lead: Lead::Letter("H"),
                        value: &get("Height"),
                        dropdown: true,
                        focused: focused(5),
                        ..NumField::default()
                    },
                    p,
                )),
        ],
    )
}

/// The glyph for a node kind, shared by the rail and the inspector header.
const fn kind_icon(kind: Kind) -> &'static rune::Icon {
    match kind {
        Kind::Frame => &ui::icon::FRAME,
        Kind::Text => &ui::icon::TYPE,
        Kind::Instance => &ui::icon::INSTANCE,
    }
}

/// D-19's variant panel, from the component the instance names.
///
/// `0013-v1-screens.md` D-19 is *"Editor — component instance selected"* with a
/// *"Variant props panel (CVA-backed)"*. The axes, their values and their order
/// all come from the component's own `export const props`, so a component with
/// a third variant grows a third row here without anything being told about it.
///
/// Nothing at all for a node that is not an instance — an empty INSTANCE header
/// over a frame would be a panel describing something that is not there.
fn variants_panel(p: Palette, editor: &Editor, field: usize) -> El {
    use ui::control::{NumField, num_field};
    let library = client::component::library(editor);
    let Some(node) = editor.selection().key() else {
        return col().key("no-inst");
    };
    let Some(tree) = client::component::component_of(editor, node, &library) else {
        return col().key("no-inst");
    };
    let axes = client::component::axes(editor, node, tree);

    // **One header style per panel.** These were `section_header`, which is
    // the rail's 9px uppercase heading, sitting directly above `prop_header`'s
    // 10px title case — two vocabularies in one 264px column, which reads as a
    // panel assembled from two different products.
    let mut list = col()
        .key("vr")
        .w_full()
        .px(space::S5)
        .pb(space::S5)
        .gap(space::S3);
    for (index, axis) in axes.iter().enumerate() {
        list = list.child(
            row()
                .key(VARIANT_KEYS[index.min(VARIANT_KEYS.len() - 1)])
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    text(axis.name.clone())
                        .font(body_style())
                        .color(c(p.text_dim))
                        .w(VARIANT_LABEL),
                )
                .child(num_field(
                    "v",
                    &NumField {
                        value: &axis.selected,
                        dropdown: true,
                        // Variants come first in the one focus order `Tab`
                        // walks, so the index is the number the key handler
                        // reads.
                        focused: index == field,
                        ..NumField::default()
                    },
                    p,
                )),
        );
    }

    col()
        .key("inst")
        .w_full()
        .child(prop_header("inst-h", "Component", None, p))
        .child(
            row()
                .key("inst-name")
                .w_full()
                .h(28.0)
                .center_y()
                .gap(space::S3)
                .px(space::S5)
                .child(rune::icon(&ui::icon::INSTANCE, 13.0).color(c(p.accent)))
                .child(text(tree.name.clone()).font(ui_style()).color(c(p.text))),
        )
        .child(prop_header("vr-h", "Variants", None, p))
        .child(list)
}

/// How wide a variant's name column is.
///
/// Fixed, so every value field in the column starts at the same x. Letting the
/// label size itself put `variant` and `size` on two different lanes, which is
/// the vertical-alignment defect the design guide calls out by name.
const VARIANT_LABEL: f32 = 54.0;

/// Element keys for the variant rows.
const VARIANT_KEYS: &[&str] = &["vr0", "vr1", "vr2", "vr3"];

/// D-27's swatch list, from the **document's** variables.
///
/// `0013-v1-screens.md` D-27 is *"Theme / tokens panel — the `@theme` editor"*.
/// It drew `p.accent` and the rest of the editor's own palette, which is the
/// same defect the layer rail had before #26 one panel along: a panel showing
/// values nothing in the document holds.
///
/// Each swatch paints the value the **mode in force** resolves to, so the panel
/// and the canvas cannot disagree about what a token currently means.
fn theme_swatches(p: Palette, editor: &Editor, active: doc::Active) -> El {
    let theme = crate::document::theme(editor);
    let mut list = col().key("th").w_full().px(space::S5).gap(space::S1);
    for (index, (name, value)) in crate::document::colour_tokens(&theme, active)
        .into_iter()
        .enumerate()
    {
        // `srgb_u8` rather than a float constructor, because it names the
        // colour space — and the document's values are sRGB hex (D-065). The
        // round-trip through f32 is exact for anything that came from a byte.
        let swatch = client::paint::rgba(&value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v * 255.0).round() as u8;
        list = list.child(
            row()
                .key(SWATCH_KEYS[index.min(SWATCH_KEYS.len() - 1)])
                .w_full()
                .center_y()
                .gap(space::S4)
                .h(24.0)
                .child(
                    el().key("s")
                        .size(14.0, 14.0)
                        .radius(4.0)
                        .fill(rune::Color::srgb_u8(
                            byte(swatch[0]),
                            byte(swatch[1]),
                            byte(swatch[2]),
                        ))
                        .border(1.0, c(p.line)),
                )
                .child(text(&name).font(body_style()).color(c(p.text_dim))),
        );
    }
    list
}

/// Element keys for the swatch rows. Same reason as `LAYOUT_KEYS`: Rune wants a
/// `&'static str` and the names come from the document.
const SWATCH_KEYS: &[&str] = &[
    "sw0", "sw1", "sw2", "sw3", "sw4", "sw5", "sw6", "sw7", "sw8", "sw9", "sw10", "sw11",
];

/// Element keys for the AUTO LAYOUT rows.
///
/// Rune wants a `&'static str` key per element and the labels come from the
/// document, so this is a parallel table — short enough to read against
/// `live::Field::ALL` at a glance, which is the only way two tables stay honest.

/// What the 63 static screens pass for focus.
///
/// Out of range on purpose, so no row draws a ring: those screens are captured
/// against artboards that have no focused field, and a focus they never had
/// would read as a design change in every one of them.
pub(super) const NO_FOCUS: usize = usize::MAX;

pub(super) fn right_inspector(p: Palette, node: Option<&str>) -> El {
    let Some(name) = node else {
        return inspector(
            p,
            vec![
                section_header("none-h", "DESIGN", p),
                col().key("none").w_full().padding(space::S5).child(
                    text("Nothing selected")
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
            ],
        );
    };

    inspector(
        p,
        vec![
            row()
                .key("ins-top")
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(text("100%").font(body_style()).color(c(p.text_dim)))
                .child(button("share", "Share", Emphasis::Primary, p)),
            row()
                .key("node")
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S3)
                .px(space::S5)
                .child(rune::icon(&ui::icon::INSTANCE, 14.0).color(c(p.accent)))
                .child(text(name).font(ui_style()).color(c(p.text))),
            row()
                .key("align")
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(rune::icon(&ui::icon::ALIGN_LEFT, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::ALIGN_CENTER, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::ALIGN_RIGHT, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::DISTRIBUTE_H, 16.0).color(c(p.text_dim))),
            section_header("pos-h", "POSITION", p),
            col()
                .key("pos")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("x", "X", "0", p))
                .child(field_row("y", "Y", "0", p)),
            section_header("al-h", "AUTO LAYOUT", p),
            col()
                .key("al")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("gap", "Gap", "8", p))
                .child(field_row("pad", "Padding", "20", p)),
            section_header("ap-h", "APPEARANCE", p),
            col()
                .key("ap")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("op", "Opacity", "100%", p))
                .child(field_row("rad", "Radius", "8", p)),
            section_header("fill-h", "FILL", p),
            col()
                .key("fill")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("f", "Fill", "2563EB", p)),
        ],
    )
}

pub(super) fn canvas(p: Palette, selected: bool) -> El {
    col()
        .key("canvas")
        .grow(1.0)
        .h_full()
        .fill(c(p.canvas))
        .child(
            row()
                .key("art")
                .gap(space::S9)
                .padding(space::S9)
                .child(artwork_frame(
                    "desktop",
                    "Desktop · 1440",
                    300.0,
                    240.0,
                    p,
                    selected,
                ))
                .child(artwork_frame(
                    "mobile",
                    "Mobile · 390",
                    150.0,
                    240.0,
                    p,
                    false,
                )),
        )
        .child(
            row()
                .key("dock-wrap")
                .w_full()
                .grow(1.0)
                .center()
                .child(toolbar(p, 0)),
        )
}

/// The gallery's status bar: D-16's strip with the artboard's own values.
///
/// **One argument, because only one of the six differs between screens.** The
/// sync state, the breakpoint and the size are the same on every editor
/// artboard; what changes is the note in the middle, which is why that is what
/// the caller passes. The structured version is [`ui::chrome::status_bar`],
/// and live mode fills every field from the document.
pub(super) fn status_bar(p: Palette, note: &str) -> El {
    ui::chrome::status_bar(
        p,
        &ui::chrome::Status {
            tone: p.accept,
            sync: "Synced",
            saved: note,
            breakpoint: 2,
            size: "1440 × 900",
            agent: true,
        },
    )
}

/// **D-16** — the screen the product is judged on.
pub(super) fn node_selected(p: Palette) -> El {
    col()
        .key("d16")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![
                tab("t0", "Dashboard", TabKind::Dashboard, false, p),
                tab("t1", "Checkout flow", TabKind::File, true, p),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(p, &crate::document::seeded(), "Checkout flow"))
                .child(canvas(p, true))
                .child(live_inspector(
                    p,
                    &crate::document::seeded(),
                    NO_FOCUS,
                    doc::Active::light(),
                )),
        )
        .child(status_bar(p, "Saved 3 min ago"))
}

/// **D-15** — same shell, nothing selected.
pub(super) fn nothing_selected(p: Palette) -> El {
    col()
        .key("d15")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(
                    p,
                    &crate::document::seeded_unselected(),
                    "Checkout flow",
                ))
                .child(canvas(p, false))
                .child(right_inspector(p, None)),
        )
        .child(status_bar(p, "Saved 3 min ago"))
}

/// **D-16F** — focus mode: both side panels gone, canvas edge to edge.
pub(super) fn focus_mode(p: Palette) -> El {
    col()
        .key("d16f")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(row().key("body").w_full().grow(1.0).child(canvas(p, true)))
        .child(status_bar(p, "Focus mode · ⇧⌘\\ to exit"))
}

/// The editor shell with an arbitrary panel swapped in. Every remaining editor
/// screen in the design file is this plus one difference, which is why the
/// shell is built once rather than per screen.
pub(super) fn with_panels(
    p: Palette,
    key: &'static str,
    rail_override: Option<El>,
    inspector_override: Option<El>,
    status: &str,
    overlay: Option<El>,
) -> El {
    let body = row()
        .key("body")
        .w_full()
        .grow(1.0)
        .child(
            rail_override
                .unwrap_or_else(|| left_rail(p, &crate::document::seeded(), "Checkout flow")),
        )
        .child(canvas(p, true))
        .child(inspector_override.unwrap_or_else(|| {
            live_inspector(
                p,
                &crate::document::seeded(),
                NO_FOCUS,
                doc::Active::light(),
            )
        }));

    let mut stack = col()
        .key(key)
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(body)
        .child(status_bar(p, status));

    if let Some(o) = overlay {
        stack = stack.child(o);
    }
    stack
}

/// **The live screen.** D-16, rendered from a document the `Editor` owns.
///
/// Same shell as [`node_selected`], and that is the point: what changed is
/// where the layer tree and the inspector get their content, not how they look.
/// The status bar says so, because a screenshot of this and a screenshot of the
/// static D-16 are otherwise the same picture.
/// The live canvas: **one Rune element owning a custom GPU draw** (D-005).
///
/// The static screens draw `artwork_frame` placeholders here. This draws the
/// real document, laid out by `rune-layout` and rasterised by `crates/canvas` —
/// so when the inspector changes a gap, what moves on screen is the thing the
/// file describes rather than a picture of it.
pub(super) fn live_canvas(p: Palette) -> El {
    col()
        .key("canvas")
        .grow(1.0)
        .h_full()
        .fill(c(p.canvas))
        .child(
            rune::effect(crate::canvas_host::SLOT)
                .key(crate::canvas_host::KEY)
                .w_full()
                .grow(1.0)
                // **`live_only`, because this runs on every mouse move.**
                // Committing here would rebuild the whole element tree sixty
                // times a second to store two floats nothing draws.
                .on_pointer_move_local(|st: &mut crate::State, e: rune::PointerEvent, tx| {
                    st.pointer = Some((e.x, e.y));
                    tx.live_only();
                })
                .on_press(|st: &mut crate::State| st.select_at_pointer()),
        )
}

/// The editor, on a named file.
///
/// `file` is the name the server gave the document (D-086) rather than a
/// fixture's: the tab is how a person knows which of their files they are
/// looking at, and `Checkout flow` on every one of them is the version of this
/// screen that cannot be used.
pub(crate) fn live(
    p: Palette,
    editor: &Editor,
    field: usize,
    active: doc::Active,
    file: &str,
    status: &ui::chrome::Status<'_>,
) -> El {
    col()
        .key("live")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        // `window_tab_bar`, not `tab_bar`: this is a real window with real
        // traffic lights at (7, 6), and drawing ours too put two sets on
        // screen. The gallery screens above keep theirs, because an artboard
        // depicts a whole window and has no title bar to borrow.
        .child(ui::chrome::window_tab_bar(
            p,
            vec![
                // The way back, and a real one: the dashboard is a destination
                // reached from the editor, not a gate in front of it (D-086).
                tab("t0", "Dashboard", TabKind::Dashboard, false, p)
                    .on_press(|st: &mut crate::State| st.place = crate::Place::Dashboard),
                tab("t1", file, TabKind::File, true, p),
                // D-16 ends its bar with this, and it does the one thing the
                // glyph promises: makes a file and opens it. A `+` that opened
                // nothing would be the dead control this shell exists to stop
                // shipping.
                ui::chrome::tab_add("t-add", p).on_press(|st: &mut crate::State| st.new_file()),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(p, editor, file))
                .child(live_canvas(p))
                .child(live_inspector(p, editor, field, active)),
        )
        .child(ui::chrome::status_bar(p, status))
}
