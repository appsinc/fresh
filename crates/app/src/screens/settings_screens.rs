//! D-61 … D-63 — settings: account, agent and appearance.

use rune::{El, col, el, row, text};
use ui::control::{body_style, label_style, title_style, ui_style};
use ui::tokens::{Color, Palette, radius, space};
use ui::{c, clear};

fn settings(p: Palette, key: &'static str, active: &'static str, body: Vec<El>) -> El {
    let nav = |k: &'static str, l: &'static str| {
        row()
            .key(k)
            .w_full()
            .h(28.0)
            .center_y()
            .px(space::S4)
            .radius(radius::CONTROL)
            .fill(if l == active { c(p.raised) } else { clear() })
            .child(text(l).font(body_style()).color(c(if l == active {
                p.text
            } else {
                p.text_dim
            })))
    };
    let side = col()
        .key("sn")
        .w(200.0)
        .h_full()
        .gap(space::S1)
        .padding(space::S5)
        .fill(c(p.panel))
        .child(text("Settings").font(title_style()).color(c(p.text)))
        .child(nav("n1", "Account"))
        .child(nav("n2", "Team"))
        .child(nav("n3", "Plan & billing"))
        .child(nav("n4", "Agent"))
        .child(nav("n5", "Appearance"))
        .child(nav("n6", "Shortcuts"));
    col().key(key).w_full().h_full().fill(c(p.bg)).child(
        row().key("b").w_full().grow(1.0).child(side).child(
            col()
                .key("c")
                .grow(1.0)
                .gap(space::S5)
                .padding(space::S8)
                .children(body),
        ),
    )
}

/// **D-61** — account settings.
pub(super) fn settings_account(p: Palette) -> El {
    let row_ = |k: &'static str, l: &'static str, v: &'static str| {
        row().key(k).w(460.0).h(40.0).center_y().child(
            col()
                .key("t")
                .gap(1.0)
                .child(text(l).font(label_style()).color(c(p.text_faint)))
                .child(text(v).font(body_style()).color(c(p.text))),
        )
    };
    settings(
        p,
        "d61",
        "Account",
        vec![
            text("Account").font(title_style()).color(c(p.text)),
            row_("r1", "Name", "Puru Dahal"),
            row_("r2", "Email", "puru@dahal.me"),
            row_("r3", "Password", "Last changed 4 months ago"),
            row_("r4", "Two-factor authentication", "Off"),
        ],
    )
}

/// **D-62** — the agent and MCP surface. The only agent surface in v1 (D-024).
pub(super) fn settings_agent(p: Palette) -> El {
    let stat = |k: &'static str, l: &'static str, v: &'static str, tone: Color| {
        col()
            .key(k)
            .w(220.0)
            .gap(space::S2)
            .padding(space::S5)
            .radius(radius::CARD)
            .fill(c(p.panel))
            .border(1.0, c(p.line))
            .child(text(l).font(label_style()).color(c(p.text_faint)))
            .child(text(v).font(title_style()).color(c(tone)))
    };
    settings(
        p,
        "d62",
        "Agent",
        vec![
            text("Agent").font(title_style()).color(c(p.text)),
            row()
                .key("srv")
                .w(460.0)
                .h(52.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .radius(radius::CARD)
                .fill(c(p.panel))
                .border(1.0, c(p.line))
                .child(el().key("d").size(9.0, 9.0).radius(5.0).fill(c(p.accept)))
                .child(
                    col()
                        .key("t")
                        .gap(1.0)
                        .child(
                            text("Local server running")
                                .font(ui_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text("127.0.0.1:7421 · 2 agents connected")
                                .font(label_style())
                                .color(c(p.text_faint)),
                        ),
                ),
            row()
                .key("us")
                .gap(space::S5)
                .child(stat("u1", "Remote calls this month", "8,412", p.text))
                .child(stat("u2", "Local calls this month", "Unlimited", p.accept)),
        ],
    )
}

/// **D-63** — appearance. The System card is a vertical half-and-half.
pub(super) fn settings_appearance(p: Palette) -> El {
    let mini = |k: &'static str, bg: Color, panel: Color| {
        row()
            .key(k)
            .w(80.0)
            .h(56.0)
            .gap(space::S2)
            .padding(space::S3)
            .radius(radius::CARD)
            .fill(c(bg))
            .child(el().key("r").size(16.0, 44.0).radius(3.0).fill(c(panel)))
            .child(el().key("m").grow(1.0).h(44.0).radius(3.0).fill(c(panel)))
    };
    let card = |k: &'static str, label: &'static str, body: El, on: bool| {
        col()
            .key(k)
            .gap(space::S3)
            .child(
                row()
                    .key("f")
                    .padding(2.0)
                    .radius(radius::CARD)
                    .border(
                        if on { 2.0 } else { 1.0 },
                        c(if on { p.accent } else { p.line_strong }),
                    )
                    .child(body),
            )
            .child(text(label).font(body_style()).color(c(p.text)))
    };
    let light_bg = Color::rgba(0xFF, 0xFF, 0xFF, 255);
    let light_pn = Color::rgba(0xF2, 0xF2, 0xF5, 255);
    let dark_bg = Color::rgba(0x14, 0x14, 0x16, 255);
    let dark_pn = Color::rgba(0x1C, 0x1C, 0x1F, 255);

    settings(
        p,
        "d63",
        "Appearance",
        vec![
            text("Appearance").font(title_style()).color(c(p.text)),
            row()
                .key("th")
                .gap(space::S5)
                .child(card("c1", "Light", mini("m1", light_bg, light_pn), false))
                .child(card("c2", "Dark", mini("m2", dark_bg, dark_pn), true))
                // System is ONE tile the same size as the other two, with
                // its window split down the middle: light left, dark right.
                //
                // Two complete minis side by side made System twice as wide as
                // Light and Dark and read as two options rather than one. The
                // obvious fix — two rounded halves overlapping — does not work
                // either: Rune's `radius` is uniform and there is no clip
                // builder, so the dark half's rounded left corners let the
                // light half show through and it reads as a card on a card.
                // Splitting the *window* keeps the seam between two 3px radii,
                // where it is a hairline rather than a notch.
                .child(card(
                    "c3",
                    "System",
                    row()
                        .key("sys")
                        .w(80.0)
                        .h(56.0)
                        .padding(space::S3)
                        .radius(radius::CARD)
                        .fill(c(light_bg))
                        .child(
                            el().key("lh")
                                .grow(1.0)
                                .h(44.0)
                                .radius(3.0)
                                .fill(c(light_pn)),
                        )
                        .child(
                            el().key("rh")
                                .grow(1.0)
                                .h(44.0)
                                .radius(3.0)
                                .fill(c(dark_bg)),
                        ),
                    false,
                )),
        ],
    )
}
