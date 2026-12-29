//! D-47 … D-53 — multiplayer, comments and sharing: the screens
//! that only exist because someone else is in the file.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{TabKind, section_header, tab, tab_bar};
use ui::control::{
    Emphasis, body_style, button, chip, field_static, label_style, toggle, ui_style,
};
use ui::tokens::{Color, Palette, radius, space};

use super::editor::{canvas, status_bar};
use super::rail::left_rail;
use super::shell::{editor_with, modal};

/// The presence palette (batch 6). Literal on purpose: a collaborator's colour
/// is their identity, not chrome, so it does not flip with the theme.
const MIRA: Color = Color::rgba(0xFF, 0x8A, 0x3D, 255);
const THEO: Color = Color::rgba(0x00, 0xC2, 0xD1, 255);
const PIN: Color = Color::rgba(0xFF, 0xC5, 0x3D, 255);
const INK: Color = Color::rgba(0x1A, 0x12, 0x08, 255);
/// The other half of the pair above. Literal for the same reason: it is paper
/// against a collaborator's identity colour, not text on our accent — which is
/// what it borrowed before `on_accent` became a value that differs per theme
/// and would have turned these initials emerald-950 in the dark editor.
const PAPER: Color = Color::rgba(0xFF, 0xFF, 0xFF, 255);

fn avatar(k: &'static str, init: &'static str, fill: Color, dark_text: bool) -> El {
    row()
        .key(k)
        .center()
        .size(24.0, 24.0)
        .radius(12.0)
        .fill(c(fill))
        .child(
            text(init)
                .font(ui::control::label_style())
                .color(c(if dark_text { INK } else { PAPER })),
        )
}

fn cursor(k: &'static str, name: &'static str, col_: Color) -> El {
    col()
        .key(k)
        .gap(1.0)
        .child(rune::icon(&ui::icon::SELECT, 16.0).color(c(col_)))
        .child(
            row()
                .key("tag")
                .center()
                .h(16.0)
                .px(space::S3)
                .radius(4.0)
                .fill(c(col_))
                .child(text(name).font(label_style()).color(c(INK))),
        )
}

/// **D-47** — live cursors.
pub(super) fn live_cursors(p: Palette) -> El {
    let stack = row()
        .key("pres")
        .gap(space::S2)
        .child(avatar("a1", "TH", THEO, true))
        .child(avatar("a2", "MI", MIRA, true))
        .child(avatar("a3", "PD", p.accent, false));
    let overlay = row()
        .key("ov")
        .w_full()
        .gap(space::S9)
        .padding(space::S8)
        .child(cursor("cu1", "Mira", MIRA))
        .child(cursor("cu2", "Theo", THEO))
        .child(row().key("sp").grow(1.0))
        .child(stack);
    editor_with(p, "d47", Some(overlay), "3 editing")
}

/// **D-48** — follow mode. Unmistakable that the viewport is not yours.
pub(super) fn follow_mode(p: Palette) -> El {
    let pill = row()
        .key("pill")
        .center()
        .gap(space::S4)
        .h(30.0)
        .px(space::S4)
        .radius(radius::PILL)
        .fill(c(MIRA))
        .child(avatar("fa", "MI", INK, false))
        .child(text("Following Mira").font(ui_style()).color(c(INK)))
        .child(chip("exit", "Exit", INK, p));
    editor_with(
        p,
        "d48",
        Some(row().key("fw").w_full().center().child(pill)),
        "Following Mira",
    )
}

/// **D-49** — a pinned comment thread, with an agent reply attributed via MCP.
pub(super) fn comment_thread(p: Palette) -> El {
    let msg = |k: &'static str, who: &'static str, body: &'static str, agent: bool| {
        col()
            .key(k)
            .w_full()
            .gap(space::S2)
            .child(
                row()
                    .key("hd")
                    .center_y()
                    .gap(space::S3)
                    .child(text(who).font(ui_style()).color(c(p.text)))
                    .child(if agent {
                        chip("via", "via MCP", p.agent, p)
                    } else {
                        el().key("n")
                    }),
            )
            .child(text(body).font(body_style()).color(c(p.text_dim)))
    };
    let thread = col()
        .key("th")
        .w(280.0)
        .gap(space::S5)
        .padding(space::S6)
        .radius(radius::PANEL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            row()
                .key("t")
                .center_y()
                .gap(space::S3)
                .child(text("Thread 1").font(ui_style()).color(c(p.text)))
                .child(chip("open", "Open", p.caution, p)),
        )
        .child(msg(
            "m1",
            "Mira",
            "The pay button should be full width on mobile.",
            false,
        ))
        .child(msg(
            "m2",
            "Puru",
            "@Mira good catch, w-full below sm.",
            false,
        ))
        .child(msg(
            "m3",
            "Agent",
            "Set Pay button to w-full at sm. One class changed.",
            true,
        ))
        .child(button("resolve", "Resolve", Emphasis::Secondary, p));
    let pin = row()
        .key("pin")
        .center()
        .size(24.0, 24.0)
        .radius(12.0)
        .fill(c(PIN))
        .child(text("1").font(label_style()).color(c(INK)));
    editor_with(
        p,
        "d49",
        Some(
            row()
                .key("cw")
                .w_full()
                .center()
                .gap(space::S5)
                .child(pin)
                .child(thread),
        ),
        "1 open thread",
    )
}

/// **D-50** — the comments sidebar; the inspector becomes a thread list.
pub(super) fn comments_sidebar(p: Palette) -> El {
    let card = |k: &'static str, n: &'static str, b: &'static str, r: &'static str, hot: bool| {
        col()
            .key(k)
            .w_full()
            .gap(space::S2)
            .padding(space::S4)
            .radius(radius::CARD)
            .fill(c(p.panel))
            .border(1.0, c(if hot { PIN } else { p.line }))
            .child(text(n).font(ui_style()).color(c(p.text)))
            .child(text(b).font(label_style()).color(c(p.text_dim)))
            .child(text(r).font(label_style()).color(c(p.text_faint)))
    };
    let side = col()
        .key("cs")
        .w(264.0)
        .h_full()
        .fill(c(p.panel))
        .child(section_header("h", "COMMENTS", p))
        .child(
            row()
                .key("tabs")
                .px(space::S4)
                .gap(space::S3)
                .child(chip("o", "Open", p.text, p))
                .child(chip("r", "Resolved", p.text_faint, p)),
        )
        .child(
            col()
                .key("list")
                .w_full()
                .gap(space::S3)
                .padding(space::S4)
                .child(card(
                    "k1",
                    "Mira",
                    "Pay button should be full width.",
                    "3 replies",
                    true,
                ))
                .child(card(
                    "k2",
                    "Theo",
                    "Nav spacing is off the 8pt grid.",
                    "1 reply",
                    false,
                ))
                .child(card(
                    "k3",
                    "Puru",
                    "Trust badges above or below?",
                    "4 replies",
                    false,
                )),
        );
    col()
        .key("d50")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t", "Checkout flow", TabKind::File, true, p)],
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
                .child(canvas(p, true))
                .child(side),
        )
        .child(status_bar(p, "4 threads"))
}

/// **D-51** — share modal. Public links render as a real web page.
pub(super) fn share_modal(p: Palette) -> El {
    modal(
        p,
        "d51",
        "Share Checkout flow",
        vec![
            row()
                .key("inv")
                .w_full()
                .gap(space::S3)
                .center_y()
                .child(field_static("e", "", "Email address", false, p))
                .child(button("i", "Invite", Emphasis::Primary, p)),
            section_header("lh", "LINK ACCESS", p),
            row()
                .key("la")
                .w_full()
                .gap(space::S3)
                .child(field_static("l1", "Only invited people", "", false, p))
                .child(field_static("l2", "Can view", "", false, p)),
            row()
                .key("cp")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    text("view.fresh.new/f/checkout-flow/9MKQ2XV7NPR4ST8WY1ZB3CJNHD")
                        .font(label_style())
                        .color(c(p.text_dim)),
                )
                .child(button("c", "Copy link", Emphasis::Secondary, p)),
            text("Public links render as a real web page.")
                .font(label_style())
                .color(c(p.text_faint)),
        ],
    )
}

/// **D-52** — public link settings, including the generated preview card.
pub(super) fn public_link(p: Palette) -> El {
    let opt = |k: &'static str, l: &'static str, on: bool| {
        row()
            .key(k)
            .w_full()
            .h(32.0)
            .center_y()
            .child(text(l).font(body_style()).color(c(p.text)))
            .child(row().key("s").grow(1.0))
            .child(toggle(k, on, l, p))
    };
    modal(
        p,
        "d52",
        "Share Checkout flow",
        vec![
            section_header("lh", "LINK ACCESS", p),
            field_static("l1", "Anyone with the link", "", true, p),
            opt("pw", "Require password", true),
            opt("cp", "Allow copying", false),
            opt("cm", "Show comments", true),
            section_header("ph", "LINK PREVIEW", p),
            row()
                .key("og")
                .w_full()
                .gap(space::S4)
                .padding(space::S4)
                .radius(radius::CARD)
                .fill(c(p.panel))
                .border(1.0, c(p.line))
                .child(ui::chrome::artwork_plate("im", p).size(80.0, 46.0))
                .child(
                    col()
                        .key("tx")
                        .gap(1.0)
                        .child(
                            text("view.fresh.new")
                                .font(label_style())
                                .color(c(p.text_faint)),
                        )
                        .child(
                            text("Checkout flow, Northbound")
                                .font(body_style())
                                .color(c(p.text)),
                        ),
                ),
        ],
    )
}

/// **D-53** — the four sync states. Offline must read as normal operation.
pub(super) fn sync_states(p: Palette) -> El {
    let state = |k: &'static str, dot: Color, t: &'static str, b: &'static str| {
        col()
            .key(k)
            .w(240.0)
            .gap(space::S3)
            .padding(space::S5)
            .radius(radius::PANEL)
            .fill(c(p.raised))
            .border(1.0, c(p.line_strong))
            .child(
                row()
                    .key("h")
                    .center_y()
                    .gap(space::S3)
                    .child(el().key("d").size(8.0, 8.0).radius(4.0).fill(c(dot)))
                    .child(text(t).font(ui_style()).color(c(p.text))),
            )
            .child(text(b).font(label_style()).color(c(p.text_faint)))
    };
    col()
        .key("d53")
        .w_full()
        .h_full()
        .center()
        .gap(space::S6)
        .fill(c(p.canvas))
        .child(
            row()
                .key("r1")
                .gap(space::S6)
                .child(state(
                    "s1",
                    p.accept,
                    "All changes saved",
                    "Everything matches the cloud. 48 changes today.",
                ))
                .child(state(
                    "s2",
                    p.accent,
                    "Syncing 4 changes…",
                    "Your work is already safe locally.",
                )),
        )
        .child(
            row()
                .key("r2")
                .gap(space::S6)
                .child(state(
                    "s3",
                    p.caution,
                    "Working offline",
                    "Everything keeps working. Changes sync when you reconnect.",
                ))
                .child(state(
                    "s4",
                    p.reject,
                    "2 conflicts to resolve",
                    "Mira saved changes while you were offline.",
                )),
        )
}
