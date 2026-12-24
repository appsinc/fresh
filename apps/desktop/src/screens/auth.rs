//! Entry screens. Centred cards on a plain ground, as `0013-v1-screens.md`
//! describes them — deliberately near-empty.

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{Emphasis, body_style, button, label_style, title_style};
use ui::tokens::{Palette, radius, space};

/// **D-01** — login. The offline path is offered: we are local-first, and
/// sign-in must never be a wall.
pub(super) fn login(p: Palette) -> El {
    col()
        .key("d01")
        .w_full()
        .h_full()
        .center()
        .gap(space::S7)
        .fill(c(p.bg))
        .child(rune::icon(&ui::icon::FRAME, 28.0).color(c(p.text)))
        .child(text("Design is code.").font(title_style()).color(c(p.text)))
        .child(
            text("Log in or create an account")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(button("login", "Log in with browser", Emphasis::Primary, p))
        .child(
            text("Or continue offline — your files stay on this Mac.")
                .font(label_style())
                .color(c(p.text_faint)),
        )
}

/// **D-04** — connect your agent. The MCP setup moment, and one of the most
/// important first impressions the product has.
pub(super) fn connect_agent(p: Palette) -> El {
    let option = |k: &'static str, title: &'static str, body: &'static str, on: bool| {
        col()
            .key(k)
            .w(220.0)
            .gap(space::S3)
            .padding(space::S6)
            .radius(radius::CARD)
            .fill(if on { c(p.well) } else { c(p.panel) })
            .border(
                if on { 1.5 } else { 1.0 },
                c(if on { p.accent } else { p.line_strong }),
            )
            .child(text(title).font(body_style()).color(c(p.text)))
            .child(text(body).font(label_style()).color(c(p.text_faint)))
    };

    let config = col()
        .key("cfg")
        .w(460.0)
        .gap(space::S2)
        .padding(space::S6)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(text("{").font(label_style()).color(c(p.text_faint)))
        .child(
            text("  \"mcpServers\": {")
                .font(label_style())
                .color(c(p.text_dim)),
        )
        .child(
            text("    \"canvas\": { \"command\": \"canvas\", \"args\": [\"mcp\"] }")
                .font(label_style())
                .color(c(p.accent)),
        )
        .child(text("  }").font(label_style()).color(c(p.text_dim)))
        .child(text("}").font(label_style()).color(c(p.text_faint)));

    let card = col()
        .key("card")
        .w(520.0)
        .gap(space::S6)
        .padding(space::S8)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text("Connect your coding agent")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("Unlimited, free, and it works offline.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(
            row()
                .key("opts")
                .gap(space::S5)
                .child(option(
                    "local",
                    "Local",
                    "Runs on this Mac. No network, no limits.",
                    true,
                ))
                .child(option(
                    "remote",
                    "Remote",
                    "For CI and cloud agents.",
                    false,
                )),
        )
        .child(config)
        .child(
            row()
                .key("foot")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    el().key("dot")
                        .size(7.0, 7.0)
                        .radius(4.0)
                        .fill(c(p.text_faint)),
                )
                .child(
                    text("Waiting for your agent to connect…")
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        );

    col()
        .key("d04")
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}
