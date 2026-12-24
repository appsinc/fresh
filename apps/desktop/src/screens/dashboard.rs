//! Dashboard screens. All of them are the rail plus a content column, which is
//! why `0013-v1-screens.md` describes them as differences from D-06.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{rail, section_header, tab, tab_bar};
use ui::control::{Emphasis, body_style, button, label_style, title_style, tree_row, ui_style};
use ui::tokens::{Palette, radius, space};

const FILES: &[(&str, &str)] = &[
    ("Checkout flow", "Edited 2 hours ago"),
    ("Design system", "Edited 5 hours ago"),
    ("Marketing site", "Edited yesterday"),
    ("Mobile onboarding", "Edited 3 days ago"),
    ("Admin dashboard", "Edited 12 days ago"),
    ("Pricing page", "Edited 22 days ago"),
];

pub(super) fn side(p: Palette, active: &str) -> El {
    let item = |k: &'static str, label: &'static str| tree_row(k, label, 0, label == active, p);
    rail(
        p,
        vec![
            row()
                .key("acct")
                .w_full()
                .h(36.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(
                    row()
                        .key("av")
                        .center()
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .fill(c(p.accent))
                        .child(
                            text("PD")
                                .font(label_style())
                                .color(c(ui::tokens::fixed::ON_ACCENT)),
                        ),
                )
                .child(text("Puru Dahal").font(body_style()).color(c(p.text))),
            col()
                .key("nav")
                .w_full()
                .px(space::S3)
                .gap(1.0)
                .child(item("n0", "Recents"))
                .child(item("n1", "Learn")),
            el().key("rule").w_full().h(1.0).fill(c(p.line)),
            section_header("team-h", "PURU'S TEAM", p),
            col()
                .key("nav2")
                .w_full()
                .px(space::S3)
                .gap(1.0)
                .child(item("n2", "Files"))
                .child(item("n3", "Archive"))
                .child(item("n4", "Settings")),
        ],
    )
}

pub(super) fn header(p: Palette, title: &str) -> El {
    row()
        .key("hdr")
        .w_full()
        .h(56.0)
        .center_y()
        .gap(space::S5)
        .px(space::S8)
        .child(text(title).font(title_style()).color(c(p.text)))
        .child(row().key("sp").grow(1.0))
        .child(button("new", "New file", Emphasis::Primary, p))
}

pub(super) fn card(
    key: &'static str,
    name: &'static str,
    meta: &'static str,
    accent: bool,
    p: Palette,
) -> El {
    // Artwork does not follow the app theme — a thumbnail is the user's design.
    let ink = |r: u8, g: u8, b: u8| rune::Color::srgba_u8(r, g, b, 255);
    let thumb = ui::chrome::artwork_plate("th", p)
        .w_full()
        .h(104.0)
        .gap(space::S3)
        .padding(space::S5)
        .child(
            el().key("b1")
                .size(70.0, 8.0)
                .radius(3.0)
                .fill(ink(0x2A, 0x2A, 0x2E)),
        )
        .child(
            el().key("b2")
                .size(44.0, 6.0)
                .radius(3.0)
                .fill(ink(0x23, 0x23, 0x27)),
        )
        .child(el().key("b3").size(96.0, 36.0).radius(4.0).fill(if accent {
            ink(0x1C, 0x3A, 0x66)
        } else {
            ink(0x1E, 0x1E, 0x21)
        }));

    col()
        .key(key)
        .w(184.0)
        .gap(space::S3)
        .padding(space::S4)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line))
        .child(thumb)
        .child(text(name).font(ui_style()).color(c(p.text)))
        .child(text(meta).font(label_style()).color(c(p.text_faint)))
}

pub(super) fn frame(p: Palette, content: El, active: &str) -> El {
    col()
        .key("dash")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(p, vec![tab("t0", "Dashboard", true, p)]))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(side(p, active))
                .child(content),
        )
}

/// **D-06** — the card grid.
pub(super) fn recents(p: Palette) -> El {
    // Width-capped so `wrap` has something to wrap against; without a bound the
    // row runs off the edge and the last card is clipped.
    let mut grid = row()
        .key("grid")
        .w(620.0)
        .gap(space::S6)
        .flex_wrap()
        .padding(space::S8);
    for (i, (name, meta)) in FILES.iter().enumerate() {
        grid = grid.child(card(
            Box::leak(format!("c{i}").into_boxed_str()),
            name,
            meta,
            i % 3 == 0,
            p,
        ));
    }
    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Recents"))
            .child(grid),
        "Recents",
    )
}

/// **D-07** — the same data as a table.
pub(super) fn list_view(p: Palette) -> El {
    let head = row()
        .key("th")
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S6)
        .px(space::S8)
        .child(
            text("Name")
                .font(label_style())
                .color(c(p.text_faint))
                .w(240.0),
        )
        .child(text("Edited").font(label_style()).color(c(p.text_faint)));

    let mut rows = col().key("rows").w_full();
    for (i, (name, meta)) in FILES.iter().enumerate() {
        rows = rows.child(
            row()
                .key(Box::leak(format!("r{i}").into_boxed_str()))
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S6)
                .px(space::S8)
                .fill(if i % 2 == 1 { c(p.panel) } else { ui::clear() })
                .child(
                    row()
                        .key("n")
                        .center_y()
                        .gap(space::S4)
                        .w(240.0)
                        .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
                        .child(text(*name).font(body_style()).color(c(p.text))),
                )
                .child(text(*meta).font(body_style()).color(c(p.text_faint))),
        );
    }

    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Recents"))
            .child(head)
            .child(rows),
        "Recents",
    )
}

/// **D-13** — empty. No import affordance: D-037 dropped it.
pub(super) fn empty(p: Palette) -> El {
    let body = col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::S5)
        .child(
            row()
                .key("ic")
                .center()
                .size(56.0, 56.0)
                .radius(radius::PANEL)
                .fill(c(p.well))
                .child(rune::icon(&ui::icon::FRAME, 26.0).color(c(p.text_faint))),
        )
        .child(
            text("Nothing here yet")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("Start a new file. Everything you make is saved as JSX on this Mac.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(button("new2", "New file", Emphasis::Primary, p));

    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Files"))
            .child(body),
        "Files",
    )
}
