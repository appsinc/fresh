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

/// **D-02** — create an account. GitHub is prominent: we are git-native.
pub(super) fn create_account(p: Palette) -> El {
    let oauth = |k: &'static str, l: &'static str| {
        row()
            .key(k)
            .center()
            .w(260.0)
            .h(36.0)
            .gap(space::S3)
            .radius(radius::CONTROL)
            .border(1.0, c(p.line_strong))
            .child(text(l).font(body_style()).color(c(p.text)))
    };
    col()
        .key("d02")
        .w_full()
        .h_full()
        .center()
        .gap(space::S5)
        .fill(c(p.bg))
        .child(
            text("Create an account")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("Free forever on this Mac. Pay only when your team joins.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(ui::control::field("em", "", "Email address", false, p))
        .child(button("cont", "Continue", Emphasis::Primary, p))
        .child(oauth("gh", "Continue with GitHub"))
        .child(oauth("go", "Continue with Google"))
}

/// **D-03** — first-run welcome. Three steps, never a carousel of six.
pub(super) fn welcome(p: Palette) -> El {
    let step = |k: &'static str, l: &'static str, on: bool| {
        col()
            .key(k)
            .w(140.0)
            .gap(space::S3)
            .child(el().key("b").size(140.0, 3.0).radius(2.0).fill(c(if on {
                p.accent
            } else {
                p.line_strong
            })))
            .child(
                text(l)
                    .font(label_style())
                    .color(c(if on { p.text } else { p.text_faint })),
            )
    };
    let card = col().key("card").w(520.0).gap(space::S6).padding(space::S8)
        .radius(radius::MODAL).fill(c(p.raised)).border(1.0, c(p.line_strong))
        .child(row().key("steps").gap(space::S4)
            .child(step("s1", "Design is code", true))
            .child(step("s2", "Your agent is a teammate", false))
            .child(step("s3", "Everything is versioned", false)))
        .child(row().key("ill").gap(space::S4).center()
            .child(ui::chrome::artwork_plate("i1", p).size(180.0, 110.0))
            .child(ui::chrome::artwork_plate("i2", p).size(180.0, 110.0)))
        .child(text("Your design file is JSX").font(title_style()).color(c(p.text)))
        .child(text("What you draw is real components and real Tailwind classes. There is nothing to hand off.")
            .font(body_style()).color(c(p.text_faint)))
        .child(row().key("ft").w_full().center_y()
            .child(text("Skip").font(body_style()).color(c(p.text_faint)))
            .child(row().key("sp").grow(1.0))
            .child(button("next", "Continue", Emphasis::Primary, p)));
    col()
        .key("d03")
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}

/// **D-04b** — connected. A live tool-call log, because "connected" should
/// prove itself rather than assert it.
pub(super) fn agent_connected(p: Palette) -> El {
    let call = |k: &'static str, tool: &'static str, arg: &'static str, ms: &'static str| {
        row()
            .key(k)
            .w_full()
            .h(26.0)
            .center_y()
            .gap(space::S4)
            .child(rune::icon(&ui::icon::CONFIRM, 13.0).color(c(p.accept)))
            .child(text(tool).font(label_style()).color(c(p.text)))
            .child(text(arg).font(label_style()).color(c(p.text_faint)))
            .child(row().key("sp").grow(1.0))
            .child(text(ms).font(label_style()).color(c(p.text_faint)))
    };
    let card = col()
        .key("card")
        .w(520.0)
        .gap(space::S5)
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
            row()
                .key("hd")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(text("Claude Code").font(body_style()).color(c(p.text)))
                .child(
                    text("local · 127.0.0.1:7421")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(row().key("sp").grow(1.0))
                .child(ui::control::chip("ok", "Connected", p.accept, p)),
        )
        .child(call("c1", "list_frames", "file: Checkout flow", "4ms"))
        .child(call("c2", "get_node", "frame: Checkout", "2ms"))
        .child(call(
            "c3",
            "set_styles",
            "node: Pay button · 2 props",
            "6ms",
        ))
        .child(
            text("Unlimited on local — no quota, no account needed.")
                .font(label_style())
                .color(c(p.text_faint)),
        );
    col()
        .key("d04b")
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}

/// **D-05** — where designs live. `Local only` is a real, unpenalised option.
pub(super) fn connect_repo(p: Palette) -> El {
    let opt = |k: &'static str, t: &'static str, b: &'static str, on: bool| {
        row()
            .key(k)
            .w(420.0)
            .gap(space::S4)
            .padding(space::S5)
            .radius(radius::CARD)
            .fill(if on { c(p.well) } else { c(p.panel) })
            .border(
                if on { 1.5 } else { 1.0 },
                c(if on { p.accent } else { p.line_strong }),
            )
            .child(el().key("r").size(14.0, 14.0).radius(7.0).border(
                if on { 4.0 } else { 1.5 },
                c(if on { p.accent } else { p.line_strong }),
            ))
            .child(
                col()
                    .key("t")
                    .gap(1.0)
                    .child(text(t).font(body_style()).color(c(p.text)))
                    .child(text(b).font(label_style()).color(c(p.text_faint))),
            )
    };
    let card = col()
        .key("card")
        .w(500.0)
        .gap(space::S5)
        .padding(space::S8)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text("Where should your designs live?")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(opt(
            "o1",
            "Create a new repo",
            "We'll make a private repo and keep it in sync.",
            true,
        ))
        .child(opt(
            "o2",
            "Connect an existing repo",
            "Point at a repo you already have.",
            false,
        ))
        .child(opt(
            "o3",
            "Local only",
            "No sync. You can connect a repo later.",
            false,
        ))
        .child(
            text("Every change you make is versioned automatically, so nothing is ever lost.")
                .font(label_style())
                .color(c(p.text_faint)),
        );
    col()
        .key("d05")
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}
