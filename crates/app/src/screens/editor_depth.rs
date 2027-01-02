//! D-17 … D-37. Every one is the editor shell with one panel or one canvas
//! state swapped, which is how `0013-v1-screens.md` describes them.

use rune::{El, col, el, row, text};
use ui::chrome::{TabKind, field_row, inspector, rail, section_header};
use ui::control::{
    Emphasis, body_style, button, chip, field_static, label_style, toggle, tree_row, ui_style,
};
use ui::tokens::{Palette, radius, space};
use ui::{c, clear};

use super::editor::with_panels;
use super::rail::left_rail;

fn rows(items: &[(&'static str, &'static str)], p: Palette) -> Vec<El> {
    items
        .iter()
        .enumerate()
        .map(|(i, (l, v))| field_row(Box::leak(format!("f{i}").into_boxed_str()), l, v, p))
        .collect()
}

fn panel(p: Palette, key: &'static str, title: &'static str, body: Vec<El>) -> El {
    inspector(
        p,
        vec![
            section_header("h", title, p),
            col()
                .key(key)
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(body),
        ],
    )
}

/// **D-17** — multi-select. The inspector shows `Mixed` where values differ.
pub(super) fn multi_select(p: Palette) -> El {
    let ins = panel(
        p,
        "multi",
        "3 LAYERS SELECTED",
        rows(
            &[
                ("X", "Mixed"),
                ("Y", "Mixed"),
                ("W", "240"),
                ("H", "Mixed"),
                ("Opacity", "100%"),
                ("Radius", "Mixed"),
            ],
            p,
        ),
    );
    with_panels(p, "d17", None, Some(ins), "3 selected", None)
}

/// **D-18** — editing text in place on the canvas.
pub(super) fn text_editing(p: Palette) -> El {
    let ins = panel(
        p,
        "type",
        "TYPOGRAPHY",
        rows(
            &[
                ("Font", "Inter"),
                ("Weight", "Semibold"),
                ("Size", "16"),
                ("Line", "22"),
                ("Letter", "-0.01em"),
            ],
            p,
        ),
    );
    with_panels(p, "d18", None, Some(ins), "Editing text", None)
}

/// **D-19** — a component instance selected: overrides, and a reset.
pub(super) fn component_instance(p: Palette) -> El {
    let ins = inspector(
        p,
        vec![
            section_header("h", "INSTANCE", p),
            row()
                .key("name")
                .w_full()
                .h(28.0)
                .center_y()
                .gap(space::S3)
                .px(space::S5)
                // **`accent`, not `agent`.** D-021 reserves agent purple for
                // agent activity and nothing else, which is the whole reason a
                // purple glyph is readable as "something else is editing this".
                // A component instance is not that, and `editor.rs` — the live
                // version of this same row — has always drawn it in `accent`.
                // The two disagreed for as long as both existed; D-090 made it
                // visible by leaving the purple as the only hue on the screen.
                .child(rune::icon(&ui::icon::INSTANCE, 14.0).color(c(p.accent)))
                .child(text("Button · Primary").font(ui_style()).color(c(p.text))),
            section_header("o", "OVERRIDES", p),
            col()
                .key("ov")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(&[("Label", "Pay $248.00"), ("Fill", "2563EB")], p))
                .child(button("reset", "Reset overrides", Emphasis::Secondary, p)),
        ],
    );
    with_panels(p, "d19", None, Some(ins), "Instance of Button", None)
}

/// **D-20** — the frame tool mid-drag, with a live size readout.
pub(super) fn frame_drawing(p: Palette) -> El {
    let hud = row()
        .key("hud")
        .center()
        .h(22.0)
        .px(space::S4)
        .radius(radius::CONTROL)
        .fill(c(p.accent))
        .child(text("1440 × 900").font(label_style()).color(c(p.on_accent)));
    with_panels(
        p,
        "d20",
        None,
        None,
        "Frame tool",
        Some(row().key("hudwrap").w_full().center().child(hud)),
    )
}

/// **D-21** — an empty canvas in a brand-new file.
pub(super) fn empty_canvas(p: Palette) -> El {
    let empty_rail = rail(
        p,
        vec![
            section_header("ph", "PAGES", p),
            col()
                .key("pg")
                .w_full()
                .px(space::S3)
                .child(tree_row("p0", "Page 1", 0, true, p)),
            section_header("lh", "LAYERS", p),
            col().key("none").w_full().padding(space::S5).child(
                text("Nothing here yet")
                    .font(body_style())
                    .color(c(p.text_faint)),
            ),
        ],
    );
    let ins = inspector(
        p,
        vec![
            section_header("h", "DESIGN", p),
            col().key("n").w_full().padding(space::S5).child(
                text("Press F to draw a frame")
                    .font(body_style())
                    .color(c(p.text_faint)),
            ),
        ],
    );
    with_panels(p, "d21", Some(empty_rail), Some(ins), "New file", None)
}

/// **D-22** — a file still loading. Skeletons, never a spinner on its own.
pub(super) fn loading(p: Palette) -> El {
    let bar = |k: &'static str, w: f32| el().key(k).size(w, 10.0).radius(3.0).fill(c(p.well));
    let skeleton_rail = rail(
        p,
        vec![
            section_header("ph", "PAGES", p),
            col()
                .key("sk")
                .w_full()
                .gap(space::S4)
                .padding(space::S5)
                .child(bar("s1", 120.0))
                .child(bar("s2", 90.0))
                .child(bar("s3", 140.0))
                .child(bar("s4", 70.0))
                .child(bar("s5", 110.0)),
        ],
    );
    let ins = inspector(
        p,
        vec![
            section_header("h", "DESIGN", p),
            col()
                .key("sk2")
                .w_full()
                .gap(space::S4)
                .padding(space::S5)
                .child(bar("i1", 180.0))
                .child(bar("i2", 140.0))
                .child(bar("i3", 160.0)),
        ],
    );
    with_panels(p, "d22", Some(skeleton_rail), Some(ins), "Loading…", None)
}

/// **D-23** — zoomed out across many frames.
pub(super) fn zoomed_out(p: Palette) -> El {
    let mut grid = row()
        .key("mini")
        .w(560.0)
        .gap(space::S5)
        .flex_wrap()
        .padding(space::S8);
    for i in 0..12u8 {
        grid = grid.child(
            ui::chrome::artwork_plate(Box::leak(format!("m{i}").into_boxed_str()), p)
                .size(120.0, 86.0),
        );
    }
    let canvas = col()
        .key("c")
        .grow(1.0)
        .h_full()
        .fill(c(p.canvas))
        .child(grid);
    col()
        .key("d23")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(ui::chrome::tab_bar(
            p,
            vec![ui::chrome::tab(
                "t",
                "Checkout flow",
                TabKind::File,
                true,
                p,
            )],
        ))
        .child(
            row()
                .key("b")
                .w_full()
                .grow(1.0)
                .child(left_rail(
                    p,
                    &client::tree::rows(&crate::document::seeded()),
                    &std::collections::HashSet::new(),
                    &std::collections::HashSet::new(),
                    "Checkout flow",
                ))
                .child(canvas)
                .child(inspector(p, vec![section_header("h", "DESIGN", p)])),
        )
        .child(super::editor::status_bar(p, "12% · 12 frames"))
}

/// **D-24** — the layers panel expanded to its full depth.
pub(super) fn layers_expanded(p: Palette) -> El {
    const DEEP: &[(&str, u8, bool)] = &[
        ("Checkout page", 0, false),
        ("Header", 1, false),
        ("Logo", 2, false),
        ("Nav", 2, false),
        ("Link", 3, false),
        ("Link", 3, false),
        ("Order summary", 1, true),
        ("Heading", 2, false),
        ("LineItem", 2, false),
        ("Thumb", 3, false),
        ("Name", 3, false),
        ("Price", 3, false),
        ("Totals", 2, false),
        ("Trust badges", 1, false),
    ];
    let mut tree = col().key("tree").w_full().gap(1.0).px(space::S3);
    for (i, (l, d, s)) in DEEP.iter().enumerate() {
        tree = tree.child(tree_row(
            Box::leak(format!("d{i}").into_boxed_str()),
            l,
            *d,
            *s,
            p,
        ));
    }
    let r = rail(p, vec![section_header("h", "LAYERS", p), tree]);
    with_panels(p, "d24", Some(r), None, "14 layers", None)
}

/// **D-25** — managing pages.
pub(super) fn pages(p: Palette) -> El {
    let r = rail(
        p,
        vec![
            section_header("h", "PAGES", p),
            col()
                .key("pg")
                .w_full()
                .px(space::S3)
                .gap(1.0)
                .child(tree_row("p0", "Desktop", 0, true, p))
                .child(tree_row("p1", "Mobile", 0, false, p))
                .child(tree_row("p2", "Components", 0, false, p))
                .child(tree_row("p3", "Archive", 0, false, p)),
            col().key("add").w_full().padding(space::S4).child(button(
                "addpg",
                "New page",
                Emphasis::Secondary,
                p,
            )),
        ],
    );
    with_panels(p, "d25", Some(r), None, "4 pages", None)
}

/// **D-26** — the components library.
pub(super) fn components_library(p: Palette) -> El {
    let tile = |k: &'static str, name: &'static str| {
        col()
            .key(k)
            .w(96.0)
            .gap(space::S2)
            .child(ui::chrome::artwork_plate("t", p).size(96.0, 56.0))
            .child(text(name).font(label_style()).color(c(p.text_dim)))
    };
    let r = rail(
        p,
        vec![
            section_header("h", "COMPONENTS", p),
            row()
                .key("grid")
                .w_full()
                .gap(space::S4)
                .flex_wrap()
                .padding(space::S4)
                .child(tile("c1", "Button"))
                .child(tile("c2", "Field"))
                .child(tile("c3", "Card"))
                .child(tile("c4", "Avatar")),
        ],
    );
    with_panels(p, "d26", Some(r), None, "12 components", None)
}

/// **D-27** — the theme and token panel.
pub(super) fn tokens_panel(p: Palette) -> El {
    let swatch = |k: &'static str, col_: ui::tokens::Color, name: &'static str| {
        row()
            .key(k)
            .w_full()
            .center_y()
            .gap(space::S4)
            .h(24.0)
            .child(el().key("s").size(14.0, 14.0).radius(4.0).fill(c(col_)))
            .child(text(name).font(body_style()).color(c(p.text_dim)))
    };
    let ins = inspector(
        p,
        vec![
            section_header("h", "THEME", p),
            col()
                .key("sw")
                .w_full()
                .px(space::S5)
                .gap(space::S1)
                .child(swatch("s1", p.accent, "--color-accent"))
                .child(swatch("s2", p.accept, "--color-accept"))
                .child(swatch("s3", p.reject, "--color-reject"))
                .child(swatch("s4", p.caution, "--color-caution"))
                .child(swatch("s5", p.agent, "--color-agent")),
            section_header("h2", "MODES", p),
            row()
                .key("modes")
                .px(space::S5)
                .gap(space::S3)
                .child(chip("m1", "Dark", p.accent, p))
                .child(chip("m2", "Light", p.text_faint, p)),
        ],
    );
    with_panels(p, "d27", None, Some(ins), "Theme", None)
}

/// **D-28** — search inside the file.
pub(super) fn search_in_file(p: Palette) -> El {
    let hit = |k: &'static str, name: &'static str, path: &'static str| {
        col()
            .key(k)
            .w_full()
            .gap(1.0)
            .px(space::S5)
            .padding(space::S3)
            .child(text(name).font(body_style()).color(c(p.text)))
            .child(text(path).font(label_style()).color(c(p.text_faint)))
    };
    let r = rail(
        p,
        vec![
            col()
                .key("sf")
                .w_full()
                .padding(space::S4)
                .child(field_static("sf", "pay", "Search in file", true, p)),
            section_header("h", "11 RESULTS", p),
            col()
                .key("hits")
                .w_full()
                .child(hit("h1", "Pay button", "Checkout page / Order summary"))
                .child(hit("h2", "Payment", "Checkout page / Header"))
                .child(hit("h3", "Pay $248.00", "Order summary / Totals")),
        ],
    );
    with_panels(p, "d28", Some(r), None, "11 matches", None)
}

/// **D-29** — the layout and auto-layout section in full.
pub(super) fn inspector_layout(p: Palette) -> El {
    let ins = panel(
        p,
        "lay",
        "AUTO LAYOUT",
        rows(
            &[
                ("Direction", "Horizontal"),
                ("Gap", "8"),
                ("Padding", "20"),
                ("Align", "Centre"),
                ("Width", "Fill"),
                ("Height", "Hug"),
            ],
            p,
        ),
    );
    with_panels(p, "d29", None, Some(ins), "Auto layout", None)
}

/// **D-30** — typography.
pub(super) fn inspector_type(p: Palette) -> El {
    let ins = panel(
        p,
        "ty",
        "TYPOGRAPHY",
        rows(
            &[
                ("Family", "Inter"),
                ("Weight", "Semibold"),
                ("Size", "16"),
                ("Line", "22"),
                ("Letter", "-0.01em"),
                ("Align", "Left"),
            ],
            p,
        ),
    );
    with_panels(p, "d30", None, Some(ins), "Text selected", None)
}

/// **D-31** — fill, stroke and effects.
pub(super) fn inspector_paint(p: Palette) -> El {
    let ins = inspector(
        p,
        vec![
            section_header("f", "FILL", p),
            col()
                .key("fl")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(&[("Fill", "2563EB"), ("Opacity", "100%")], p)),
            section_header("s", "STROKE", p),
            col()
                .key("st")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(&[("Colour", "3A3A40"), ("Width", "1")], p)),
            section_header("e", "EFFECTS", p),
            col()
                .key("ef")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(&[("Drop shadow", "0 8 24"), ("Blur", "0")], p)),
        ],
    );
    with_panels(p, "d31", None, Some(ins), "Button · Primary", None)
}

/// **D-32** — every colour used in the selection.
pub(super) fn selection_colours(p: Palette) -> El {
    let sw = |k: &'static str, col_: ui::tokens::Color, hex: &'static str, n: &'static str| {
        row()
            .key(k)
            .w_full()
            .center_y()
            .gap(space::S4)
            .h(26.0)
            .child(el().key("c").size(14.0, 14.0).radius(4.0).fill(c(col_)))
            .child(text(hex).font(body_style()).color(c(p.text)))
            .child(row().key("sp").grow(1.0))
            .child(text(n).font(label_style()).color(c(p.text_faint)))
    };
    let ins = inspector(
        p,
        vec![
            section_header("h", "SELECTION COLOURS", p),
            col()
                .key("sc")
                .w_full()
                .px(space::S5)
                .child(sw("c1", p.accent, "2563EB", "3 layers"))
                .child(sw("c2", p.text, "ECEDEE", "7 layers"))
                .child(sw("c3", p.panel, "1C1C1F", "2 layers")),
        ],
    );
    with_panels(p, "d32", None, Some(ins), "12 layers", None)
}

/// **D-33** — component properties and variants.
pub(super) fn component_properties(p: Palette) -> El {
    let ins = inspector(
        p,
        vec![
            section_header("h", "PROPERTIES", p),
            col()
                .key("pr")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(&[("Label", "Pay $248.00"), ("Size", "Medium")], p))
                .child(
                    row()
                        .key("tg")
                        .w_full()
                        .center_y()
                        .gap(space::S4)
                        .h(26.0)
                        .child(
                            text("Disabled")
                                .font(body_style())
                                .color(c(p.text_faint))
                                .w(52.0),
                        )
                        .child(toggle("dis", false, "Disabled", p)),
                ),
            section_header("v", "VARIANTS", p),
            row()
                .key("vr")
                .px(space::S5)
                .gap(space::S3)
                .flex_wrap()
                .child(chip("v1", "Primary", p.accent, p))
                .child(chip("v2", "Secondary", p.text_dim, p))
                .child(chip("v3", "Ghost", p.text_dim, p)),
        ],
    );
    with_panels(p, "d33", None, Some(ins), "Component", None)
}

/// **D-34** — export settings. Copy as JSX is ours, not Figma's.
pub(super) fn export_settings(p: Palette) -> El {
    let ins = inspector(
        p,
        vec![
            section_header("h", "EXPORT", p),
            col()
                .key("ex")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .children(rows(
                    &[("Scale", "2x"), ("Format", "PNG"), ("Suffix", "@2x")],
                    p,
                ))
                .child(button("exp", "Export Button", Emphasis::Primary, p))
                .child(button("jsx", "Copy as JSX", Emphasis::Secondary, p)),
        ],
    );
    with_panels(p, "d34", None, Some(ins), "1 export", None)
}

/// **D-35** — the breakpoint bar. No branch chrome anywhere (D-024).
pub(super) fn breakpoint_bar(p: Palette) -> El {
    let bp = |k: &'static str, label: &'static str, on: bool| {
        row()
            .key(k)
            .center()
            .h(22.0)
            .px(space::S4)
            .radius(radius::CONTROL)
            .fill(if on { c(p.accent) } else { clear() })
            .child(text(label).font(label_style()).color(c(if on {
                p.on_accent
            } else {
                p.text_faint
            })))
    };
    let bar = row()
        .key("bp")
        .center()
        .gap(space::S2)
        .h(30.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(bp("sm", "sm · 390", false))
        .child(bp("md", "md · 768", false))
        .child(bp("lg", "lg · 1440", true));
    with_panels(
        p,
        "d35",
        None,
        None,
        "lg · 1440",
        Some(row().key("bw").w_full().center().child(bar)),
    )
}

/// **D-36** — switching between interaction states on the canvas.
pub(super) fn state_switcher(p: Palette) -> El {
    let st = |k: &'static str, label: &'static str, on: bool| {
        row()
            .key(k)
            .center()
            .h(22.0)
            .px(space::S4)
            .radius(radius::CONTROL)
            .fill(if on { c(p.accent) } else { clear() })
            .child(text(label).font(label_style()).color(c(if on {
                p.on_accent
            } else {
                p.text_faint
            })))
    };
    let bar = row()
        .key("sw")
        .center()
        .gap(space::S2)
        .h(30.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(st("s1", "Default", true))
        .child(st("s2", "Hover", false))
        .child(st("s3", "Focus", false))
        .child(st("s4", "Disabled", false));
    with_panels(
        p,
        "d36",
        None,
        None,
        "Default state",
        Some(row().key("sww").w_full().center().child(bar)),
    )
}

/// **D-37** — the JSX panel. The file *is* the code, so this is the file.
pub(super) fn jsx_panel(p: Palette) -> El {
    let line = |k: &'static str, s: &'static str, col_: ui::tokens::Color| {
        text(s).font(label_style()).color(c(col_)).key(k)
    };
    let code = col()
        .key("code")
        .w_full()
        .gap(space::S1)
        .padding(space::S5)
        .child(line("l1", "<section", p.accent))
        .child(line(
            "l2",
            "  className=\"flex flex-col gap-4 p-5\"",
            p.text_dim,
        ))
        .child(line("l3", ">", p.accent))
        .child(line("l4", "  <h3 className=\"text-lg\">Total</h3>", p.text))
        .child(line("l5", "  <Button variant=\"primary\">", p.text))
        .child(line("l6", "    Pay $248.00", p.accept))
        .child(line("l7", "  </Button>", p.text))
        .child(line("l8", "</section>", p.accent));
    let ins = inspector(
        p,
        vec![
            section_header("h", "JSX", p),
            code,
            col().key("cp").w_full().padding(space::S5).child(button(
                "copy",
                "Copy as JSX",
                Emphasis::Secondary,
                p,
            )),
        ],
    );
    with_panels(p, "d37", None, Some(ins), "Rendered from JSX", None)
}
