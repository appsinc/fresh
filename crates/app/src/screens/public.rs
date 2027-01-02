//! D-64 … D-66 — what someone who is not a user sees: the public
//! share views and the password gate.

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{Emphasis, button, field_static, label_style, title_style, ui_style};
use ui::tokens::{Palette, space};

fn share_chrome(p: Palette, key: &'static str, body: El) -> El {
    // Share chrome flips with the theme; the artwork inside never does.
    col()
        .key(key)
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(
            row()
                .key("bar")
                .w_full()
                .h(44.0)
                .center_y()
                .gap(space::S4)
                .px(space::S6)
                .fill(c(p.panel))
                .child(rune::icon(&ui::icon::FRAME, 16.0).color(c(p.text)))
                .child(text("Checkout flow").font(ui_style()).color(c(p.text)))
                .child(
                    text("Shared by Puru Dahal")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(row().key("sp").grow(1.0))
                .child(button("open", "Open in app", Emphasis::Secondary, p))
                .child(button("su", "Sign up free", Emphasis::Primary, p)),
        )
        .child(body)
}

fn artwork(w: f32, h: f32, p: Palette) -> El {
    let ink = |r: u8, g: u8, b: u8| rune::Color::srgba_u8(r, g, b, 255);
    ui::chrome::artwork_plate("art", p)
        .w(w)
        .h(h)
        .gap(space::S5)
        .padding(space::S7)
        .child(
            el().key("a")
                .size(w * 0.3, 16.0)
                .radius(4.0)
                .fill(ink(0x2E, 0x2E, 0x33)),
        )
        .child(
            el().key("b")
                .size(w * 0.7, 10.0)
                .radius(3.0)
                .fill(ink(0x23, 0x23, 0x27)),
        )
        .child(
            el().key("c")
                .size(w * 0.55, 10.0)
                .radius(3.0)
                .fill(ink(0x23, 0x23, 0x27)),
        )
        .child(
            el().key("d")
                .size(w * 0.4, 32.0)
                .radius(6.0)
                .fill(ink(0x1C, 0x3A, 0x66)),
        )
}

/// **D-64** — the public desktop view. It reads as a real website.
pub(super) fn public_desktop(p: Palette) -> El {
    share_chrome(
        p,
        "d64",
        col()
            .key("b")
            .w_full()
            .grow(1.0)
            .center()
            .child(artwork(560.0, 360.0, p)),
    )
}

/// **D-65** — the public mobile view.
pub(super) fn public_mobile(p: Palette) -> El {
    share_chrome(
        p,
        "d65",
        col()
            .key("b")
            .w_full()
            .grow(1.0)
            .center()
            .child(artwork(280.0, 420.0, p)),
    )
}

/// **D-66** — the password gate. All chrome, so it flips entirely.
pub(super) fn password_gate(p: Palette) -> El {
    col()
        .key("d66")
        .w_full()
        .h_full()
        .center()
        .gap(space::S6)
        .fill(c(p.bg))
        .child(rune::icon(&ui::icon::LOCK, 28.0).color(c(p.text_faint)))
        .child(
            text("This link needs a password")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(field_static("pw", "", "Password", true, p))
        .child(button("unlock", "Unlock", Emphasis::Primary, p))
}
