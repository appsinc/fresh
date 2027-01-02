//! Top-bar mode switcher (`Design | Vector | Photo | Shaders | Motion | Code`)
//! and honest Wave 2 preview panels for `Vector` and `Motion` modes.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{
    Emphasis, body_style, button, chip_style, label_style, status_style, tab_label_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

use crate::creative_state::EditorMode;

/// Compact segmented pill strip mounted in the live editor's top bar.
#[must_use]
pub(crate) fn mode_bar(active: EditorMode, p: Palette) -> El {
    let mut strip = row()
        .key("editor-mode-bar")
        .center_y()
        .h(26.0)
        .px(2.0)
        .gap(2.0)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line));

    for &mode in EditorMode::all() {
        let on = mode == active;
        let mut pill = row()
            .key(mode.key())
            .role("button")
            .label(mode.label())
            .focusable(true)
            .center()
            .h(22.0)
            .px(space::S3)
            .radius(radius::CONTROL)
            .child(
                text(mode.label())
                    .font(if on {
                        tab_label_style()
                    } else {
                        status_style()
                    })
                    .color(c(if on { p.text } else { p.text_dim })),
            )
            .on_press(move |st: &mut crate::State| st.set_editor_mode(mode));
        if on {
            pill = pill.fill(c(p.panel)).border(1.0, c(p.line_strong));
        }
        strip = strip.child(pill);
    }
    strip
}

/// Clean inspector view for Vector mode (scheduled for Wave 2).
#[must_use]
pub(crate) fn vector_wave2_panel(p: Palette) -> El {
    wave2_panel(
        "vector",
        "Vector",
        "Precision Bezier illustration and boolean path tools arrive in Wave 2.",
        &[
            (
                "Pen & Node Editing",
                "Cubic Bezier paths, corner smoothing, and direct handle editing.",
            ),
            (
                "Boolean Operations",
                "Non-destructive Union, Subtract, Intersect, and Exclude groups.",
            ),
            (
                "Vector Networks",
                "Multi-branch vertices and shared edge fills in one vector object.",
            ),
            (
                "Variable Strokes",
                "Tapered width profiles, arrowheads, and outline-to-path export.",
            ),
        ],
        p,
    )
}

/// Clean inspector view for Motion mode (scheduled for Wave 2).
#[must_use]
pub(crate) fn motion_wave2_panel(p: Palette) -> El {
    wave2_panel(
        "motion",
        "Motion",
        "GPU-native keyframe animation and interactive state timelines arrive in Wave 2.",
        &[
            (
                "Keyframe Timeline",
                "Multi-track property lanes for transform, opacity, shaders, and grade.",
            ),
            (
                "Spring & Bezier Curves",
                "Physical spring solvers and editable cubic-bezier easing graphs.",
            ),
            (
                "State Machines",
                "Interactive hover, press, and custom trigger transitions on canvas.",
            ),
            (
                "Code & Video Export",
                "Export to CSS keyframes, Motion/React, Lottie JSON, and MP4/GIF.",
            ),
        ],
        p,
    )
}

fn wave2_panel(
    id: &'static str,
    title: &'static str,
    summary: &'static str,
    items: &[(&'static str, &'static str)],
    p: Palette,
) -> El {
    let mut sections = vec![
        row()
            .key(format!("{id}-top"))
            .w_full()
            .h(40.0)
            .center_y()
            .px(space::S5)
            .gap(space::S3)
            .child(text(title).font(ui_style()).color(c(p.text)).grow(1.0))
            .child(
                row()
                    .key(format!("{id}-badge"))
                    .center()
                    .h(18.0)
                    .px(space::S3)
                    .radius(radius::CONTROL)
                    .fill(c(p.well))
                    .border(1.0, c(p.line_strong))
                    .child(text("WAVE 2").font(chip_style()).color(c(p.text_dim))),
            ),
        el().key(format!("{id}-rule"))
            .w_full()
            .h(1.0)
            .fill(c(p.line)),
        col()
            .key(format!("{id}-intro"))
            .w_full()
            .min_w(0.0)
            .px(space::S5)
            .py(space::S4)
            .gap(space::S3)
            .child(
                text(summary)
                    .font(body_style())
                    .color(c(p.text_dim))
                    .w_full()
                    .wrap(),
            ),
        prop_header(format!("{id}-plan-h").as_str(), "Planned tools", None, p),
    ];

    let mut cards = col()
        .key(format!("{id}-cards"))
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3);
    for (idx, (name, desc)) in items.iter().enumerate() {
        cards = cards.child(
            col()
                .key(format!("{id}-card-{idx}"))
                .w_full()
                .min_w(0.0)
                .padding(space::S4)
                .gap(space::S1)
                .radius(radius::CARD)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(text(*name).font(label_style()).color(c(p.text)))
                .child(
                    text(*desc)
                        .font(status_style())
                        .color(c(p.text_dim))
                        .w_full()
                        .wrap(),
                ),
        );
    }
    sections.push(cards);
    sections.push(
        row()
            .key(format!("{id}-foot"))
            .w_full()
            .px(space::S5)
            .pb(space::S5)
            .child(
                button(
                    format!("{id}-back").as_str(),
                    "Return to Design",
                    Emphasis::Secondary,
                    p,
                )
                .on_press(|st: &mut crate::State| st.set_editor_mode(EditorMode::Design)),
            ),
    );
    inspector(p, sections)
}
