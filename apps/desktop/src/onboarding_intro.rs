//! `D-02` Create account and `D-03` First-run welcome views (Paper `Pa4`).
#![cfg_attr(not(test), allow(dead_code))]

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    Emphasis, button, fade, field_static, heading_style, label_style, mono_label_style,
    title_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

use super::{CreateAccountProps, WelcomeProps, WelcomeStep};

#[must_use]
pub(crate) fn create_account(props: CreateAccountProps<'_>, p: Palette) -> El {
    const COL_W: f32 = 320.0;
    let cta = if props.busy {
        "Continuing..."
    } else {
        "Continue"
    };
    let mut form = col()
        .key("d02-form")
        .w(COL_W)
        .gap(10.0)
        .child(
            field_static(
                "d02-email",
                props.email,
                "Email address",
                props.email_focused,
                p,
            )
            .w(COL_W)
            .h(40.0),
        )
        .child(
            button("d02-continue", cta, Emphasis::Primary, p)
                .w(COL_W)
                .h(40.0),
        );
    if let Some(err) = props.error {
        form = form.child(
            text(err.to_owned())
                .font(label_style())
                .color(c(p.reject))
                .wrap(),
        );
    }

    let oauth = |key: &str, label: &str, icon: &'static rune::Icon| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .w(COL_W)
            .h(38.0)
            .center()
            .gap(9.0)
            .radius(radius::CONTROL)
            .border(1.0, c(p.line_strong))
            .child(rune::icon(icon, 16.0).color(c(p.text)))
            .child(text(label.to_owned()).font(ui_style()).color(c(p.text)))
    };

    col()
        .key("d02-live")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(
            row()
                .key("d02-mark")
                .w_full()
                .pl(space::S8)
                .pt(space::S8)
                .child(rune::icon(&crate::brand::FRESH, 28.0)),
        )
        .child(
            col()
                .key("d02-center")
                .w_full()
                .grow(1.0)
                .center()
                .gap(26.0)
                .child(
                    col()
                        .key("d02-head")
                        .w(COL_W)
                        .center()
                        .gap(space::S5)
                        .child(
                            text("Create an account")
                                .font(title_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text("Free forever on this Mac. Pay only when your team joins.")
                                .font(ui_style())
                                .color(c(p.text_faint))
                                .wrap(),
                        ),
                )
                .child(form)
                .child(
                    row()
                        .key("d02-or")
                        .w(COL_W)
                        .center_y()
                        .gap(space::S5)
                        .child(el().key("d02-or-l").grow(1.0).h(1.0).fill(c(p.line)))
                        .child(text("or").font(label_style()).color(c(p.text_faint)))
                        .child(el().key("d02-or-r").grow(1.0).h(1.0).fill(c(p.line))),
                )
                .child(
                    col()
                        .key("d02-oauth")
                        .w(COL_W)
                        .gap(9.0)
                        .child(oauth(
                            "d02-github",
                            "Continue with GitHub",
                            ui::brand_marks::GITHUB.icon,
                        ))
                        .child(oauth(
                            "d02-google",
                            "Continue with Google",
                            &crate::brand::GOOGLE,
                        )),
                ),
        )
        .child(
            row().key("d02-foot").w_full().center().pb(40.0).child(
                text("By continuing you agree to the Terms of Service and Privacy Policy.")
                    .font(label_style())
                    .color(c(p.text_faint)),
            ),
        )
}

/// **D-03** First-run welcome modal.
/// Stage 2 wires `d03-skip`, `d03-next`, and `d03-step-{0..2}`.
#[must_use]
pub(crate) fn welcome(props: WelcomeProps, p: Palette) -> El {
    let mut progress = row()
        .key("d03-steps")
        .w_full()
        .gap(space::S5)
        .px(36.0)
        .pt(30.0);
    for (idx, step) in WelcomeStep::ALL.iter().copied().enumerate() {
        let active = step as usize <= props.step as usize;
        let current = step == props.step;
        progress = progress.child(
            col()
                .key(format!("d03-step-{idx}"))
                .role("button")
                .label(step.segment_label())
                .focusable(true)
                .grow(1.0)
                .gap(9.0)
                .child(
                    el().key(format!("d03-bar-{idx}"))
                        .w_full()
                        .h(3.0)
                        .radius(2.0)
                        .fill(c(if active { p.accent } else { p.line_strong })),
                )
                .child(
                    text(step.segment_label())
                        .font(label_style())
                        .color(c(if current { p.text } else { p.text_faint })),
                ),
        );
    }

    let modal = col()
        .key("d03-modal")
        .w(720.0)
        .h(520.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(28.0, 70.0, c(p.shadow))
        .clip_rounded(radius::MODAL)
        .child(progress)
        .child(
            col()
                .key("d03-body")
                .w_full()
                .grow(1.0)
                .center()
                .gap(26.0)
                .px(60.0)
                .child(welcome_artwork(props.step, p))
                .child(
                    col()
                        .key("d03-copy")
                        .w(440.0)
                        .center()
                        .gap(10.0)
                        .child(
                            text(props.step.heading())
                                .font(heading_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text(props.step.body())
                                .font(ui_style())
                                .color(c(p.text_faint))
                                .wrap(),
                        ),
                ),
        )
        .child(
            row()
                .key("d03-foot")
                .w_full()
                .center_y()
                .px(36.0)
                .pt(18.0)
                .pb(22.0)
                .child(button("d03-skip", "Skip", Emphasis::Ghost, p))
                .child(row().key("d03-sp").grow(1.0))
                .child(
                    button("d03-next", props.step.next_label(), Emphasis::Primary, p)
                        .h(36.0)
                        .px(space::S7),
                ),
        );

    col()
        .key("d03-live")
        .w_full()
        .h_full()
        .center()
        .fill(c(fade(p.canvas, 0.9)))
        .child(modal)
}

fn welcome_artwork(step: WelcomeStep, p: Palette) -> El {
    let preview_card = col()
        .key("d03-art-left")
        .grow(1.0)
        .h(182.0)
        .gap(9.0)
        .padding(18.0)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line))
        .child(
            el().key("d03-sk-1")
                .w(112.0)
                .h(11.0)
                .radius(3.0)
                .fill(c(p.raised)),
        )
        .child(
            el().key("d03-sk-2")
                .w(74.0)
                .h(7.0)
                .radius(3.0)
                .fill(c(p.well)),
        )
        .child(
            el().key("d03-sk-3")
                .w_full()
                .grow(1.0)
                .mt(space::S2)
                .radius(5.0)
                .fill(c(fade(ui::tokens::fixed::SELECT, 0.25))),
        );

    let right_lines: &[&str] = match step {
        WelcomeStep::DesignIsCode => &[
            "<section",
            "  className=\"flex gap-4\"",
            ">",
            "  <Summary />",
            "</section>",
        ],
        WelcomeStep::AgentIsTeammate => &[
            "list_frames()",
            "get_node(id)",
            "set_styles(id, ...)",
            "export_jsx()",
        ],
        WelcomeStep::EverythingIsVersioned => &[
            "main · local",
            "saved locally",
            "sync connected",
            "0 conflicts",
        ],
    };

    let mut code_card = col()
        .key("d03-art-right")
        .grow(1.0)
        .h(182.0)
        .gap(7.0)
        .padding(18.0)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line));
    for (idx, line) in right_lines.iter().enumerate() {
        let tone = if idx == 0 { p.text } else { p.text_dim };
        code_card = code_card.child(
            text((*line).to_owned())
                .font(mono_label_style())
                .color(c(tone)),
        );
    }

    row()
        .key("d03-artwork")
        .w(420.0)
        .h(182.0)
        .gap(space::S5)
        .child(preview_card)
        .child(code_card)
}
