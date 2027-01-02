//! F-1 … F-5 — the foundation boards. Not product screens: the
//! inventory the screens are built from, rendered so a drift shows up.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::section_header;
use ui::control::{Emphasis, button, chip, field_static, label_style, title_style, toggle};
use ui::tokens::{Color, Palette, leading, radius, space, text as size, weight};

/// **F-1** — the colour tokens, both themes side by side.
pub(super) fn f1_colours(p: Palette) -> El {
    let sw = |k: &'static str, col_: Color, n: &'static str| {
        col()
            .key(k)
            .w(84.0)
            .gap(space::S2)
            .child(
                el().key("s")
                    .size(84.0, 44.0)
                    .radius(radius::CARD)
                    .fill(c(col_))
                    .border(1.0, c(p.line)),
            )
            .child(text(n).font(label_style()).color(c(p.text_faint)))
    };
    col()
        .key("f1")
        .w_full()
        .h_full()
        .gap(space::S6)
        .padding(space::S8)
        .fill(c(p.bg))
        .child(
            text("F-1 · Colour tokens")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            row()
                .key("g")
                .w(620.0)
                .gap(space::S5)
                .flex_wrap()
                .child(sw("s1", p.canvas, "canvas"))
                .child(sw("s2", p.bg, "bg"))
                .child(sw("s3", p.panel, "panel"))
                .child(sw("s4", p.well, "well"))
                .child(sw("s5", p.raised, "raised"))
                .child(sw("s6", p.accent, "accent"))
                .child(sw("s7", p.accept, "accept"))
                .child(sw("s8", p.reject, "reject"))
                .child(sw("s9", p.caution, "caution"))
                .child(sw("s10", p.agent, "agent")),
        )
}

/// **F-2** — the type scale, at its real sizes.
pub(super) fn f2_type(p: Palette) -> El {
    let line = |k: &'static str, s: f32, lh: f32, n: &'static str| {
        row()
            .key(k)
            .w_full()
            .center_y()
            .gap(space::S6)
            .child(text(n).font(label_style()).color(c(p.text_faint)).w(80.0))
            .child(
                text("The quick brown fox")
                    .font(rune::TextStyle::new(s, f32::from(weight::REGULAR)).lh(lh))
                    .color(c(p.text)),
            )
    };
    col()
        .key("f2")
        .w_full()
        .h_full()
        .gap(space::S4)
        .padding(space::S8)
        .fill(c(p.bg))
        .child(
            text("F-2 · Type scale")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(line("l1", size::DISPLAY, leading::DISPLAY, "display 24"))
        .child(line("l2", size::TITLE, leading::TITLE, "title 16"))
        .child(line("l3", size::HEADING, leading::HEADING, "heading 13"))
        .child(line("l4", size::UI, leading::UI, "ui 11"))
        .child(line("l5", size::BODY, leading::UI, "body 10"))
        .child(line("l6", size::LABEL, leading::LABEL, "label 9"))
        .child(line("l7", size::MICRO, leading::MICRO, "micro 8"))
}

/// **F-3** — the icon registry, every glyph the system owns.
pub(super) fn f3_icons(p: Palette) -> El {
    // 96px, not 68: `align-objects-middle` is 20 characters and at 68 the
    // labels of neighbouring cells ran into each other. `wrap()` on the label
    // is text wrapping — the real thing, unlike `wrap()` on a row, which is
    // why the grid above needs `flex_wrap()`.
    let mut grid = row().key("g").w(1040.0).gap(space::S5).flex_wrap();
    for (i, ic) in ui::icon::ALL.iter().enumerate() {
        grid = grid.child(
            col()
                .key(Box::leak(format!("ic{i}").into_boxed_str()))
                .w(96.0)
                .h(52.0)
                .center()
                .gap(space::S2)
                .child(rune::icon(*ic, 18.0).color(c(p.text)))
                .child(
                    text(ic.name)
                        .font(label_style())
                        .color(c(p.text_faint))
                        .wrap()
                        .center(),
                ),
        );
    }
    col()
        .key("f3")
        .w_full()
        .h_full()
        .gap(space::S6)
        .padding(space::S8)
        .fill(c(p.bg))
        .child(text("F-3 · Icons").font(title_style()).color(c(p.text)))
        .child(grid)
}

/// **F-4** — every base component in one place.
pub(super) fn f4_components(p: Palette) -> El {
    col()
        .key("f4")
        .w_full()
        .h_full()
        .gap(space::S6)
        .padding(space::S8)
        .fill(c(p.bg))
        .child(
            text("F-4 · Base components")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            row()
                .key("b")
                .gap(space::S4)
                .center_y()
                .child(button("b1", "Primary", Emphasis::Primary, p))
                .child(button("b2", "Secondary", Emphasis::Secondary, p))
                .child(button("b3", "Ghost", Emphasis::Ghost, p)),
        )
        .child(
            row()
                .key("f")
                .gap(space::S4)
                .center_y()
                .child(field_static("f1", "", "Placeholder", false, p))
                .child(field_static("f2", "Focused", "", true, p)),
        )
        .child(
            row()
                .key("c")
                .gap(space::S4)
                .center_y()
                .child(chip("c1", "Pro", p.accent, p))
                .child(chip("c2", "Open", p.caution, p))
                .child(toggle("t1", true, "On", p))
                .child(toggle("t2", false, "Off", p)),
        )
}

/// **F-5** — panel chrome.
pub(super) fn f5_panels(p: Palette) -> El {
    col()
        .key("f5")
        .w_full()
        .h_full()
        .gap(space::S6)
        .padding(space::S8)
        .fill(c(p.bg))
        .child(
            text("F-5 · Panel chrome")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            row()
                .key("p")
                .gap(space::S6)
                .child(
                    col()
                        .key("pa")
                        .w(240.0)
                        .h(260.0)
                        .fill(c(p.panel))
                        .radius(radius::CARD)
                        .child(section_header("h1", "PAGES", p))
                        .child(section_header("h2", "LAYERS", p)),
                )
                .child(
                    col()
                        .key("pb")
                        .w(264.0)
                        .h(260.0)
                        .fill(c(p.panel))
                        .radius(radius::CARD)
                        .child(section_header("h3", "POSITION", p))
                        .child(section_header("h4", "AUTO LAYOUT", p))
                        .child(section_header("h5", "APPEARANCE", p)),
                ),
        )
}
