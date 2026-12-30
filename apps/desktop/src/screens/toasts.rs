//! D-59 — the toast stack, copied from the Paper artboard.
//!
//! Bottom-right, above the status strip, newest at the bottom: 360-wide
//! cards with the tone's glyph, a title, the detail, an action link when
//! the event has a next step, a close glyph, and a 2px countdown bar that
//! drains as the toast ages.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{ui_style};
use ui::tokens::{Palette, leading, radius, space, text as size};

use crate::toast::Tone;

/// The card's width, from the artboard.
const WIDTH: f32 = 360.0;

/// The stack, or nothing while no toast is up.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if s.toasts.is_empty() {
        return None;
    }
    let mut stack = col().key("toasts").gap(space::S5);
    for (index, toast) in s.toasts.iter().enumerate() {
        let (tone, glyph) = match toast.tone {
            Tone::Accept => (p.accept, &ui::icon::CIRCLE_CONFIRM),
            Tone::Accent => (p.accent, &ui::icon::CIRCLE_CONFIRM),
            Tone::Caution => (p.caution, &ui::icon::WARNING),
            Tone::Reject => (
                ui::tokens::fixed::REJECT_BRIGHT,
                &ui::icon::CIRCLE_REJECT,
            ),
        };

        let mut body = col().key("t").gap(space::S2).grow(1.0).child(
            text(toast.title.clone()).font(ui_style()).color(c(p.text)),
        );
        if !toast.body.is_empty() {
            body = body.child(
                text(toast.body.clone())
                    .font(detail_style())
                    .color(c(p.text_dim)),
            );
        }
        if let Some((label, action)) = &toast.action {
            let run = action.clone();
            body = body.child(
                text(label.clone())
                    .font(link_style())
                    .color(c(tone))
                    .mt(2.0)
                    .on_press(move |st: &mut crate::State, tx: &mut Tx| {
                        st.run_toast_action(&run, tx);
                    }),
            );
        }

        // What is left of the toast's six seconds, as the artboard's 2px bar.
        let remaining = 1.0
            - ((s.clock - toast.at) / crate::toast::SHOWN_FOR).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation)]
        let bar = (WIDTH - 2.0) * remaining as f32;

        stack = stack.child(
            col()
                .key(format!("t{index}"))
                .w(WIDTH)
                .radius(radius::CARD)
                .fill(c(p.raised))
                .border(1.0, c(p.line_strong))
                .clip_rounded(radius::CARD)
                .box_shadows_slice(&[rune::Shadow::core_animation(
                    0.0,
                    12.0,
                    32.0,
                    rune::Color::srgba_u8(0, 0, 0, 128),
                )])
                .child(
                    row()
                        .key("content")
                        .w_full()
                        .pl(13.0)
                        .pr(11.0)
                        .py(space::S5)
                        .gap(10.0)
                        .child(icon(glyph, 14.0).color(c(tone)).mt(1.0))
                        .child(body)
                        .child(
                            row()
                                .key("x")
                                .role("button")
                                .label("Dismiss")
                                .focusable(true)
                                .center()
                                .size(16.0, 16.0)
                                .mt(1.0)
                                .on_press(move |st: &mut crate::State| st.dismiss_toast(index))
                                .child(icon(&ui::icon::CLOSE, 11.0).color(c(p.text_faint))),
                        ),
                )
                .child(
                    row()
                        .key("track")
                        .w_full()
                        .h(2.0)
                        .fill(c(p.well))
                        .child(el().key("left").w(bar).h(2.0).fill(c(tone))),
                ),
        );
    }
    Some(stack.pin(None, None, Some(36.0), Some(36.0)))
}

/// The detail line: body size, regular, the artboard's 15px leading.
fn detail_style() -> rune::TextStyle {
    rune::TextStyle::new(size::BODY, 400.0).lh(leading::UI)
}

/// The action link: body size, medium, in the tone's colour.
fn link_style() -> rune::TextStyle {
    rune::TextStyle::new(size::BODY, 500.0).lh(leading::UI)
}
