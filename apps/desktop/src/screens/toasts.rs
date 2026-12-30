//! D-59 — the toast stack, drawn from state.
//!
//! Bottom-right, above the status strip, newest at the bottom: the corner
//! the eye already checks for sync state is the corner events land in.

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::toast::Tone;

/// The stack, or nothing while no toast is up.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if s.toasts.is_empty() {
        return None;
    }
    let mut stack = col().key("toasts").gap(space::S4);
    for (index, toast) in s.toasts.iter().enumerate() {
        let dot = match toast.tone {
            Tone::Accept => p.accept,
            Tone::Accent => p.accent,
            Tone::Caution => p.caution,
            Tone::Reject => p.reject,
        };
        stack = stack.child(
            row()
                .key(format!("t{index}"))
                .w(320.0)
                .gap(space::S4)
                .padding(space::S5)
                .radius(radius::CARD)
                .fill(c(p.raised))
                .border(1.0, c(p.line_strong))
                .child(
                    el().key("d")
                        .size(8.0, 8.0)
                        .radius(4.0)
                        .fill(c(dot))
                        .mt(4.0),
                )
                .child(
                    col()
                        .key("t")
                        .gap(1.0)
                        .grow(1.0)
                        .child(text(toast.title.clone()).font(ui_style()).color(c(p.text)))
                        .child(
                            text(toast.body.clone())
                                .font(label_style())
                                .color(c(p.text_faint)),
                        ),
                ),
        );
    }
    Some(stack.pin(None, None, Some(16.0), Some(44.0)))
}
