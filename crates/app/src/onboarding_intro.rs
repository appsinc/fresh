//! `D-02` Create account and `D-03` First-run welcome views (Paper `Pa4`).

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    Emphasis, button, fade, field_shell, heading_style, input, label_style, mono_label_style,
    title_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

#[cfg(test)]
use super::CreateAccountProps;
use super::{OnboardingStep, WelcomeProps, WelcomeStep};

const COL_W: f32 = 320.0;

/// **D-02** Create account, wired to live `State` (`TextEdit`, real OAuth, back to sign in).
#[must_use]
pub(crate) fn create_account_live(s: &crate::State, p: Palette) -> El {
    let busy = matches!(s.auth, crate::signin::SignIn::Waiting);
    let error = s.onboarding_email_error.as_deref().or(match &s.auth {
        crate::signin::SignIn::Failed(why) => Some(why.as_str()),
        _ => None,
    });
    let email_field = field_shell(
        "d02-email",
        p,
        input(&s.onboarding_email, "Email address", p)
            .label("Email address")
            .on_edit(|st: &mut crate::State| &mut st.onboarding_email)
            .on_submit(|st: &mut crate::State, _| st.submit_create_account()),
    )
    .w(COL_W)
    .h(40.0);
    build_create_account(true, email_field, busy, error, p)
}

/// **D-02** Create account (pure builder for unit tests).
#[cfg(test)]
#[must_use]
pub(crate) fn create_account(props: CreateAccountProps<'_>, p: Palette) -> El {
    let email_field = ui::control::field_static(
        "d02-email",
        props.email,
        "Email address",
        props.email_focused,
        p,
    )
    .w(COL_W)
    .h(40.0);
    build_create_account(false, email_field, props.busy, props.error, p)
}

fn build_create_account(
    interactive: bool,
    email_field: El,
    busy: bool,
    error: Option<&str>,
    p: Palette,
) -> El {
    let cta = if busy { "Continuing..." } else { "Continue" };
    let mut submit = button("d02-continue", cta, Emphasis::Primary, p)
        .w(COL_W)
        .h(40.0);
    if interactive {
        submit = submit.on_press(|st: &mut crate::State| st.submit_create_account());
    }

    let mut form = col()
        .key("d02-form")
        .w(COL_W)
        .gap(10.0)
        .child(email_field)
        .child(submit);
    if let Some(err) = error {
        form = form.child(
            text(err.to_owned())
                .font(label_style())
                .color(c(p.reject))
                .wrap(),
        );
    }

    let oauth =
        |key: &str, label: &str, icon: &'static rune::Icon, provider: crate::signin::Provider| {
            let mut btn = row()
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
                .child(text(label.to_owned()).font(ui_style()).color(c(p.text)));
            if interactive {
                btn = btn.on_press(move |st: &mut crate::State| st.start_sign_in(provider));
            }
            btn
        };

    let mut back_link = text("Sign in")
        .key("d02-back")
        .role("link")
        .label("Sign in")
        .focusable(true)
        .font(label_style())
        .color(c(p.text_dim));
    if interactive {
        back_link = back_link.on_press(|st: &mut crate::State| st.skip_onboarding());
    }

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
                            crate::signin::Provider::GitHub,
                        ))
                        .child(oauth(
                            "d02-google",
                            "Continue with Google",
                            &crate::brand::GOOGLE,
                            crate::signin::Provider::Google,
                        )),
                )
                .child(
                    row()
                        .key("d02-login-row")
                        .center()
                        .gap(space::S2)
                        .child(
                            text("Already have an account?")
                                .font(label_style())
                                .color(c(p.text_faint)),
                        )
                        .child(back_link),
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

/// **D-03** First-run welcome modal, wired to live `State`.
#[must_use]
pub(crate) fn welcome_live(step: WelcomeStep, p: Palette) -> El {
    build_welcome(true, WelcomeProps { step }, p)
}

/// **D-03** First-run welcome modal (pure builder for unit tests).
#[cfg(test)]
#[must_use]
pub(crate) fn welcome(props: WelcomeProps, p: Palette) -> El {
    build_welcome(false, props, p)
}

fn build_welcome(interactive: bool, props: WelcomeProps, p: Palette) -> El {
    let mut progress = row()
        .key("d03-steps")
        .w_full()
        .gap(space::S5)
        .px(36.0)
        .pt(30.0);
    for (idx, step) in WelcomeStep::ALL.iter().copied().enumerate() {
        let active = step as usize <= props.step as usize;
        let current = step == props.step;
        let mut seg = col()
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
            );
        if interactive {
            seg = seg.on_press(move |st: &mut crate::State| {
                st.onboarding = OnboardingStep::Welcome(step);
                st.edits += 1;
            });
        }
        progress = progress.child(seg);
    }

    let mut skip = button("d03-skip", "Skip", Emphasis::Ghost, p);
    let mut next = button("d03-next", props.step.next_label(), Emphasis::Primary, p)
        .h(36.0)
        .px(space::S7);
    if interactive {
        skip = skip.on_press(|st: &mut crate::State| st.skip_onboarding());
        next = next.on_press(|st: &mut crate::State| st.advance_welcome());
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
                .child(skip)
                .child(row().key("d03-sp").grow(1.0))
                .child(next),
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
