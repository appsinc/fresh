//! D-08 … D-14. The dashboard rail plus a different content column each time.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::section_header;
use ui::control::{
    Emphasis, body_style, button, chip, field_static, label_style, title_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

use super::dashboard::{card, frame, header};

fn content(p: Palette, title: &'static str, body: El) -> El {
    col()
        .key("content")
        .grow(1.0)
        .child(header(p, title))
        .child(body)
}

fn folder(key: &'static str, name: &'static str, count: &'static str, p: Palette) -> El {
    row()
        .key(key)
        .w(184.0)
        .h(56.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line))
        .child(rune::icon(&ui::icon::ARTBOARD, 18.0).color(c(p.text_dim)))
        .child(
            col()
                .key("t")
                .gap(1.0)
                .child(text(name).font(ui_style()).color(c(p.text)))
                .child(text(count).font(label_style()).color(c(p.text_faint))),
        )
}

fn grid(p: Palette, names: &[(&'static str, &'static str)]) -> El {
    let mut g = row()
        .key("g")
        .w(620.0)
        .gap(space::S6)
        .flex_wrap()
        .padding(space::S8);
    for (i, (n, m)) in names.iter().enumerate() {
        g = g.child(card(format!("gc{i}"), n, m, i % 3 == 0, p));
    }
    g
}

/// **D-08** — folders above, files below.
pub(super) fn files_and_folders(p: Palette) -> El {
    let body = col()
        .key("b")
        .w_full()
        .child(section_header("fh", "FOLDERS", p))
        .child(
            row()
                .key("fg")
                .w(620.0)
                .gap(space::S5)
                .flex_wrap()
                .px(space::S8)
                .child(folder("f1", "Design system", "14 files", p))
                .child(folder("f2", "Marketing", "8 files", p))
                .child(folder("f3", "Product", "23 files", p)),
        )
        .child(section_header("filh", "FILES", p))
        .child(grid(
            p,
            &[
                ("Checkout flow", "2 hours ago"),
                ("Pricing page", "22 days ago"),
            ],
        ));
    frame(p, content(p, "Files", body), "Files")
}

/// **D-09** — inside a folder: breadcrumb, members, Share.
pub(super) fn inside_folder(p: Palette) -> El {
    let crumb = row()
        .key("cr")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .px(space::S8)
        .child(text("Files").font(body_style()).color(c(p.text_faint)))
        .child(rune::icon(&ui::icon::FORWARD, 11.0).color(c(p.text_faint)))
        .child(
            text("Design system")
                .font(body_style())
                .color(c(p.text_dim)),
        );
    let head = row()
        .key("hd")
        .w_full()
        .h(44.0)
        .center_y()
        .gap(space::S5)
        .px(space::S8)
        .child(text("Design system").font(title_style()).color(c(p.text)))
        .child(row().key("sp").grow(1.0))
        .child(button("share", "Share", Emphasis::Secondary, p));
    let body = col().key("b").w_full().child(crumb).child(head).child(grid(
        p,
        &[
            ("Tokens", "2 hours ago"),
            ("Buttons", "5 hours ago"),
            ("Inputs", "yesterday"),
        ],
    ));
    frame(p, col().key("content").grow(1.0).child(body), "Files")
}

/// **D-10** — search results, grouped. We search *inside* files, not just names.
pub(super) fn search_results(p: Palette) -> El {
    let hit = |k: &'static str, n: &'static str, s: &'static str| {
        row()
            .key(k)
            .w_full()
            .h(36.0)
            .center_y()
            .gap(space::S4)
            .px(space::S8)
            .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
            .child(text(n).font(body_style()).color(c(p.text)))
            .child(text(s).font(label_style()).color(c(p.text_faint)))
    };
    let body = col()
        .key("b")
        .w_full()
        .child(
            col()
                .key("sw")
                .w(260.0)
                .padding(space::S6)
                .child(field_static("sq", "checkout", "Search", true, p)),
        )
        .child(section_header("g1", "FILES · 3", p))
        .child(hit("r1", "Checkout flow", "Product"))
        .child(hit("r2", "Checkout — mobile", "Product"))
        .child(section_header("g2", "FRAMES · 11", p))
        .child(grid(
            p,
            &[("Checkout", "Checkout flow"), ("Receipt", "Checkout flow")],
        ))
        .child(section_header("g3", "COMPONENTS · 4", p))
        .child(
            row()
                .key("cc")
                .px(space::S8)
                .gap(space::S3)
                // **`accent`, not `agent`.** These name components, and D-021
                // reserves purple for agent activity alone so that purple on a
                // screen always means *something else is editing this*. A search
                // hit is the user's own doing. Same defect as the INSTANCE row in
                // `editor_depth.rs`, found the same way.
                .child(chip("k1", "CheckoutSummary", p.accent, p))
                .child(chip("k2", "CheckoutField", p.accent, p)),
        );
    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Results for \u{201c}checkout\u{201d}"))
            .child(body),
        "Recents",
    )
}

/// **D-11** — shared with me: tabs, owner, permission chip.
pub(super) fn shared_with_me(p: Palette) -> El {
    let tab = |k: &'static str, l: &'static str, on: bool| {
        col()
            .key(k)
            .gap(space::S2)
            .child(
                text(l)
                    .font(body_style())
                    .color(c(if on { p.text } else { p.text_faint })),
            )
            .child(
                el().key("u")
                    .size(if on { 80.0 } else { 0.0 }, 2.0)
                    .radius(1.0)
                    .fill(c(p.text)),
            )
    };
    let body = col()
        .key("b")
        .w_full()
        .child(
            row()
                .key("tabs")
                .w_full()
                .gap(space::S7)
                .px(space::S8)
                .h(32.0)
                .child(tab("t1", "Recently viewed", false))
                .child(tab("t2", "Shared files", true))
                .child(tab("t3", "Shared folders", false)),
        )
        .child(grid(
            p,
            &[
                ("Billing revamp", "Maya · Can edit"),
                ("Help centre", "Jonas · Can view"),
            ],
        ));
    frame(p, content(p, "Shared with me", body), "Recents")
}

/// **D-12** — archive. Muted, with a retention banner.
pub(super) fn archive(p: Palette) -> El {
    let banner = row()
        .key("bn")
        .w(620.0)
        .h(44.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(rune::icon(&ui::icon::WARNING, 14.0).color(c(p.text_faint)))
        .child(
            text("Items here are deleted after 30 days.")
                .font(body_style())
                .color(c(p.text_dim)),
        )
        .child(row().key("sp").grow(1.0))
        .child(text("Empty trash").font(body_style()).color(c(p.reject)));
    let body = col()
        .key("b")
        .w_full()
        .gap(space::S5)
        .padding(space::S8)
        .child(banner)
        .child(grid(
            p,
            &[
                ("Old pricing page", "28 days left"),
                ("Nav experiments", "25 days left"),
            ],
        ));
    frame(p, content(p, "Archive", body), "Archive")
}

/// **D-14** — the invite modal over the dashboard.
pub(super) fn invite(p: Palette) -> El {
    let member = |k: &'static str, init: &'static str, name: &'static str, role: &'static str| {
        row()
            .key(k)
            .w_full()
            .h(40.0)
            .center_y()
            .gap(space::S4)
            .child(
                row()
                    .key("a")
                    .center()
                    .size(26.0, 26.0)
                    .radius(13.0)
                    .fill(c(p.accent))
                    .child(text(init).font(label_style()).color(c(p.on_accent))),
            )
            .child(text(name).font(body_style()).color(c(p.text)))
            .child(row().key("sp").grow(1.0))
            .child(text(role).font(body_style()).color(c(p.text_faint)))
    };
    let modal = col()
        .key("modal")
        .w(420.0)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text("Invite to Puru's Team")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            row()
                .key("inv")
                .w_full()
                .gap(space::S3)
                .center_y()
                .child(field_static("em", "", "Email address", false, p))
                .child(button("sendinv", "Invite", Emphasis::Primary, p)),
        )
        .child(section_header("mh", "MEMBERS", p))
        .child(member("m1", "PD", "Puru Dahal", "Owner"))
        .child(member("m2", "MK", "Maya Krishnan", "Can edit"))
        .child(member("m3", "JL", "Jonas Lind", "Can view"))
        .child(
            row()
                .key("ft")
                .w_full()
                .center_y()
                .child(
                    text("3 of 5 seats · Pro")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(row().key("sp").grow(1.0))
                .child(text("Manage plan").font(label_style()).color(c(p.accent))),
        );

    col()
        .key("d14")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .center()
        .child(modal)
}
