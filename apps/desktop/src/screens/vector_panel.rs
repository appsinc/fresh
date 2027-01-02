//! Vector Mode right inspector panel: tool switcher, quick GPU-tessellated
//! Bezier shapes, constructive Booleans, outline stroke, anchor editing, and
//! stroke style controls.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{
    Emphasis, button, chip_style, label_style, micro_mono_style, mono_label_style, status_style,
    ui_style,
};
use ui::tokens::{Palette, radius, space};
use vector::{Arrowhead, BoolOp, HandleMode, LineCap, LineJoin, StrokeStyle, VectorPath};

use crate::vector_motion_state::VectorTool;

/// Render the live Vector Mode inspector panel.
#[must_use]
pub(crate) fn view(s: &crate::State, p: Palette) -> El {
    let selected = s.doc.editor.selection().key();
    let path = selected.and_then(|node| client::vector_motion::read_path(&s.doc.editor, node));
    let stroke = selected
        .map(|node| client::vector_motion::read_stroke_style(&s.doc.editor, node))
        .unwrap_or_default();
    let active_anchor = path.as_ref().and_then(|vp| s.resolved_active_anchor(vp));

    let mut sections = vec![
        header(s.vm.vector_tool, p),
        el().key("vec-rule-top").w_full().h(1.0).fill(c(p.line)),
        tool_switcher(s.vm.vector_tool, s.vm.pen_node.is_some(), p),
        el().key("vec-rule-shapes").w_full().h(1.0).fill(c(p.line)),
        prop_header("vec-shapes-h", "Quick Shapes", None, p),
        quick_shapes_grid(p),
        el().key("vec-rule-bool").w_full().h(1.0).fill(c(p.line)),
        prop_header("vec-bool-h", "Booleans", None, p),
        booleans_section(p),
        el().key("vec-rule-path").w_full().h(1.0).fill(c(p.line)),
        prop_header("vec-path-h", "Path & Anchor", None, p),
        path_and_anchor_section(path.as_ref(), active_anchor, p),
    ];

    if path.is_some() {
        sections.push(el().key("vec-rule-stroke").w_full().h(1.0).fill(c(p.line)));
        sections.push(prop_header("vec-stroke-h", "Stroke Style", None, p));
        sections.push(stroke_style_section(&stroke, p));
    }

    sections.push(el().key("vec-foot-pad").w_full().h(space::S6));
    inspector(p, sections)
}

fn header(tool: VectorTool, p: Palette) -> El {
    row()
        .key("vec-top")
        .w_full()
        .h(40.0)
        .center_y()
        .px(space::S5)
        .gap(space::S2)
        .child(text("Vector").font(ui_style()).color(c(p.text)).grow(1.0))
        .child(
            row()
                .key("vec-tool-badge")
                .center()
                .h(18.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.accent))
                .child(
                    text(tool.label().to_ascii_uppercase())
                        .font(chip_style())
                        .color(c(p.accent)),
                ),
        )
}

fn tool_switcher(active: VectorTool, pen_open: bool, p: Palette) -> El {
    let tools = [VectorTool::Select, VectorTool::Pen, VectorTool::NodeEdit];
    let mut strip = row()
        .key("vec-tools")
        .w_full()
        .px(space::S5)
        .py(space::S3)
        .gap(space::S2);

    for tool in tools {
        let on = tool == active;
        strip = strip.child(
            row()
                .key(format!("vec-tool-{}", tool.label()))
                .role("button")
                .label(format!("{} tool", tool.label()))
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .h(26.0)
                .center()
                .radius(radius::CONTROL)
                .fill(c(if on { p.accent } else { p.well }))
                .border(1.0, c(if on { p.accent } else { p.line }))
                .child(text(tool.label()).font(label_style()).color(c(if on {
                    p.on_accent
                } else {
                    p.text_dim
                })))
                .on_press(move |st: &mut crate::State| st.set_vector_tool(tool)),
        );
    }

    if active == VectorTool::Pen || pen_open {
        strip = strip.child(
            row()
                .key("vec-pen-close")
                .role("button")
                .label("Close Pen Path")
                .focusable(true)
                .h(26.0)
                .px(space::S3)
                .center()
                .radius(radius::CONTROL)
                .fill(c(p.raised))
                .border(1.0, c(p.accent))
                .child(text("Close").font(label_style()).color(c(p.accent)))
                .on_press(|st: &mut crate::State| st.pen_close_path()),
        );
    }
    strip
}

fn quick_shapes_grid(p: Palette) -> El {
    let shapes: &[(&str, &str)] = &[
        ("star", "Star"),
        ("heart", "Heart"),
        ("polygon", "Polygon"),
        ("wave", "Wave"),
        ("ellipse", "Ellipse"),
        ("rect", "Rect"),
    ];
    let mut grid = col()
        .key("vec-shapes-grid")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, chunk) in shapes.chunks(3).enumerate() {
        let mut r = row()
            .key(format!("vec-srow-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for &(kind, label) in chunk {
            r = r.child(
                row()
                    .key(format!("vec-shape-{kind}"))
                    .role("button")
                    .label(format!("Insert {label}"))
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(26.0)
                    .center()
                    .radius(radius::CONTROL)
                    .fill(c(p.well))
                    .border(1.0, c(p.line))
                    .child(text(label).font(label_style()).color(c(p.text)))
                    .on_press(move |st: &mut crate::State| {
                        st.insert_vector_shape(kind);
                    }),
            );
        }
        grid = grid.child(r);
    }
    grid
}

fn booleans_section(p: Palette) -> El {
    let ops: &[(BoolOp, &str)] = &[
        (BoolOp::Union, "Union"),
        (BoolOp::Subtract, "Subtract"),
        (BoolOp::Intersect, "Intersect"),
        (BoolOp::Exclude, "Exclude"),
    ];
    let mut block = col()
        .key("vec-bool-block")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, chunk) in ops.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("vec-brow-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for &(op, label) in chunk {
            r = r.child(
                row()
                    .key(format!("vec-bool-{label}"))
                    .role("button")
                    .label(format!("Boolean {label}"))
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(26.0)
                    .center()
                    .radius(radius::CONTROL)
                    .fill(c(p.well))
                    .border(1.0, c(p.line))
                    .child(text(label).font(label_style()).color(c(p.text)))
                    .on_press(move |st: &mut crate::State| st.apply_vector_boolean(op)),
            );
        }
        block = block.child(r);
    }

    block.child(
        row().key("vec-outline-row").w_full().pt(space::S1).child(
            button("vec-outline", "Outline Stroke", Emphasis::Secondary, p)
                .on_press(|st: &mut crate::State| st.outline_selected_stroke()),
        ),
    )
}

fn path_and_anchor_section(
    path: Option<&VectorPath>,
    active: Option<(usize, usize)>,
    p: Palette,
) -> El {
    let Some(path) = path else {
        return col()
            .key("vec-no-path")
            .w_full()
            .min_w(0.0)
            .px(space::S5)
            .pb(space::S4)
            .child(
                text("Insert a quick shape above or pick the Pen tool (P) to draw a Bezier path.")
                    .font(status_style())
                    .color(c(p.text_faint))
                    .w_full()
                    .wrap(),
            );
    };

    let subpath_count = path.subpaths.len();
    let total_anchors: usize = path.subpaths.iter().map(|sp| sp.anchors.len()).sum();
    let svg_d = vector::to_svg_d(path);
    let preview = if svg_d.len() > 140 {
        format!("{}...", &svg_d[..137])
    } else {
        svg_d
    };

    let (anchor_label, mode_label, ax, ay) = active
        .and_then(|(si, ai)| {
            let a = path.subpaths.get(si)?.anchors.get(ai)?;
            let mode = match a.mode {
                HandleMode::Corner => "Corner",
                HandleMode::Mirrored => "Smooth",
                HandleMode::Asymmetric => "Asymmetric",
                HandleMode::Disconnected => "Broken",
            };
            Some((format!("#{ai}"), mode, a.pos[0], a.pos[1]))
        })
        .unwrap_or_else(|| ("#0".to_owned(), "Corner", 0.0, 0.0));

    col()
        .key("vec-path-info")
        .w_full()
        .min_w(0.0)
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3)
        .child(
            row().key("vec-counts").w_full().center_y().child(
                text(format!(
                    "{subpath_count} subpath(s) / {total_anchors} anchors"
                ))
                .font(status_style())
                .color(c(p.text_dim))
                .grow(1.0),
            ),
        )
        .child(
            row()
                .key("vec-svg-wrap")
                .w_full()
                .padding(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(
                    col().key("vec-svg-col").grow(1.0).min_w(0.0).child(
                        text(preview)
                            .font(micro_mono_style())
                            .color(c(p.text_dim))
                            .w_full()
                            .wrap(),
                    ),
                ),
        )
        .child(
            row()
                .key("vec-anchor-nav")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    small_btn("vec-anchor-prev", "Prev", false, p)
                        .on_press(|st: &mut crate::State| st.cycle_active_anchor(-1)),
                )
                .child(
                    row()
                        .key("vec-anchor-idx")
                        .grow(1.0)
                        .h(22.0)
                        .center()
                        .radius(radius::CONTROL)
                        .fill(c(p.well))
                        .border(1.0, c(p.line))
                        .child(text(anchor_label).font(mono_label_style()).color(c(p.text))),
                )
                .child(
                    small_btn("vec-anchor-next", "Next", false, p)
                        .on_press(|st: &mut crate::State| st.cycle_active_anchor(1)),
                )
                .child(
                    small_btn("vec-anchor-smooth", mode_label, mode_label != "Corner", p)
                        .on_press(|st: &mut crate::State| st.toggle_active_anchor_smooth()),
                ),
        )
        .child(nudge_row(
            "vec-ax",
            "Anchor X",
            format!("{ax:.1}"),
            |st| st.nudge_active_anchor(-4.0, 0.0),
            |st| st.nudge_active_anchor(4.0, 0.0),
            p,
        ))
        .child(nudge_row(
            "vec-ay",
            "Anchor Y",
            format!("{ay:.1}"),
            |st| st.nudge_active_anchor(0.0, -4.0),
            |st| st.nudge_active_anchor(0.0, 4.0),
            p,
        ))
}

fn stroke_style_section(style: &StrokeStyle, p: Palette) -> El {
    let cap_label = match style.cap {
        LineCap::Butt => "Butt",
        LineCap::Round => "Round",
        LineCap::Square => "Square",
    };
    let join_label = match style.join {
        LineJoin::Miter => "Miter",
        LineJoin::Round => "Round",
        LineJoin::Bevel => "Bevel",
    };
    let arrow_label = match style.end_arrow {
        Arrowhead::None => "None",
        Arrowhead::Triangle => "Triangle",
        Arrowhead::Open => "Open",
        Arrowhead::Circle => "Circle",
        Arrowhead::Diamond => "Diamond",
    };
    let dashed = !style.dash.is_empty();

    col()
        .key("vec-stroke-sec")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2)
        .child(nudge_row(
            "vec-sw",
            "Width",
            format!("{:.1} px", style.width),
            |st| st.nudge_vector_stroke_width(-1.0),
            |st| st.nudge_vector_stroke_width(1.0),
            p,
        ))
        .child(
            row()
                .key("vec-cap-join")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    small_btn("vec-cap", &format!("Cap: {cap_label}"), false, p)
                        .grow(1.0)
                        .on_press(|st: &mut crate::State| st.cycle_vector_cap()),
                )
                .child(
                    small_btn("vec-join", &format!("Join: {join_label}"), false, p)
                        .grow(1.0)
                        .on_press(|st: &mut crate::State| st.cycle_vector_join()),
                ),
        )
        .child(
            row()
                .key("vec-dash-arrow")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    small_btn(
                        "vec-dash",
                        if dashed { "Dashed" } else { "Solid" },
                        dashed,
                        p,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut crate::State| st.toggle_vector_dash()),
                )
                .child(
                    small_btn(
                        "vec-arrow",
                        &format!("Arrow: {arrow_label}"),
                        style.end_arrow != Arrowhead::None,
                        p,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut crate::State| st.cycle_vector_arrow()),
                ),
        )
}

fn nudge_row(
    key: &'static str,
    label: &'static str,
    value: String,
    on_dec: fn(&mut crate::State),
    on_inc: fn(&mut crate::State),
    p: Palette,
) -> El {
    row()
        .key(key)
        .w_full()
        .h(24.0)
        .center_y()
        .gap(space::S2)
        .child(
            text(label)
                .font(status_style())
                .color(c(p.text_dim))
                .grow(1.0),
        )
        .child(
            step_btn(format!("{key}-dec"), "-", p)
                .on_press(move |st: &mut crate::State| on_dec(st)),
        )
        .child(
            row()
                .key(format!("{key}-val"))
                .w(54.0)
                .h(20.0)
                .center()
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(text(value).font(micro_mono_style()).color(c(p.text))),
        )
        .child(
            step_btn(format!("{key}-inc"), "+", p)
                .on_press(move |st: &mut crate::State| on_inc(st)),
        )
}

fn step_btn(key: String, glyph: &'static str, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(glyph)
        .focusable(true)
        .center()
        .size(20.0, 20.0)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(text(glyph).font(mono_label_style()).color(c(p.text_dim)))
}

fn small_btn(key: &str, label: &str, active: bool, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(22.0)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(if active { p.accent } else { p.well }))
        .border(1.0, c(if active { p.accent } else { p.line_strong }))
        .child(
            text(label)
                .font(status_style())
                .color(c(if active { p.on_accent } else { p.text })),
        )
}
