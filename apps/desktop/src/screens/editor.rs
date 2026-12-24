//! The editor screens. All three are the same shell with one difference each,
//! which is exactly how `0013-v1-screens.md` describes them.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{
    artwork_frame, field_row, inspector, rail, section_header, tab, tab_bar, toolbar,
};
use ui::control::{Emphasis, body_style, button, tree_row, ui_style};
use ui::tokens::{Palette, space};

/// The fixture layer tree. Deleted when `crates/doc` can supply a real one.
const LAYERS: &[(&str, u8, bool)] = &[
    ("Checkout page", 0, false),
    ("Header", 1, false),
    ("Logo", 2, false),
    ("Nav", 2, false),
    ("Order summary", 1, true),
    ("Heading", 2, false),
    ("LineItem", 2, false),
    ("Totals", 2, false),
    ("Trust badges", 1, false),
];

pub(super) fn left_rail(p: Palette) -> El {
    let mut layers = col().key("layers").w_full().gap(1.0).px(space::S3);
    for (i, (label, depth, sel)) in LAYERS.iter().enumerate() {
        layers = layers.child(tree_row(
            Box::leak(format!("l{i}").into_boxed_str()),
            label,
            *depth,
            *sel,
            p,
        ));
    }

    rail(
        p,
        vec![
            row()
                .key("file")
                .w_full()
                .h(32.0)
                .center_y()
                .px(space::S5)
                .child(text("Checkout flow").font(ui_style()).color(c(p.text))),
            section_header("pages-h", "PAGES", p),
            col()
                .key("pages")
                .w_full()
                .px(space::S3)
                .child(tree_row("pg0", "Desktop", 0, true, p))
                .child(tree_row("pg1", "Mobile", 0, false, p))
                .child(tree_row("pg2", "Components", 0, false, p)),
            el().key("rule").w_full().h(1.0).fill(c(p.line)),
            section_header("layers-h", "LAYERS", p),
            layers,
        ],
    )
}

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

pub(super) fn status_bar(p: Palette, text_left: &str) -> El {
    row()
        .key("status")
        .w_full()
        .h(26.0)
        .center_y()
        .gap(space::S5)
        .px(space::S5)
        .fill(c(p.bg))
        .child(el().key("dot").size(7.0, 7.0).radius(4.0).fill(c(p.accept)))
        .child(text(text_left).font(body_style()).color(c(p.text_faint)))
        .child(row().key("spacer").grow(1.0))
        .child(text("MCP connected").font(body_style()).color(c(p.accent)))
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
                tab("t0", "Dashboard", false, p),
                tab("t1", "Checkout flow", true, p),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(p))
                .child(canvas(p, true))
                .child(right_inspector(p, Some("Button · Primary"))),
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
        .child(tab_bar(p, vec![tab("t1", "Checkout flow", true, p)]))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(p))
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
        .child(tab_bar(p, vec![tab("t1", "Checkout flow", true, p)]))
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
        .child(rail_override.unwrap_or_else(|| left_rail(p)))
        .child(canvas(p, true))
        .child(inspector_override.unwrap_or_else(|| right_inspector(p, Some("Button · Primary"))));

    let mut stack = col()
        .key(key)
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(p, vec![tab("t1", "Checkout flow", true, p)]))
        .child(body)
        .child(status_bar(p, status));

    if let Some(o) = overlay {
        stack = stack.child(o);
    }
    stack
}
