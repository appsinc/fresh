//! Top-bar mode switcher (`Design | Vector | Photo | Shaders | Motion | Code`).

use rune::{El, row, text};
use ui::c;
use ui::control::{status_style, tab_label_style};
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
