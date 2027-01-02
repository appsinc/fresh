//! Appearance: the one preference the app actually has.
//!
//! **Three states, not a switch.** `System` is a real answer and the default
//! — a two-way toggle forces a person to pick a side and then lie to them
//! when the Mac changes at sunset. `theme::Theme` already models it that way
//! because `T` cycles rather than toggles; this is that cycle, drawn.
//!
//! Nothing else is here yet, and the section says so rather than offering
//! canvas preferences that no code reads (D-088).

use rune::{El, col, row, text};
use ui::c;
use ui::control::{label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::settings::{group, heading, note, rule};
use crate::theme::Theme;

pub(crate) fn view(s: &State, p: Palette) -> El {
    col()
        .key("appearance")
        .w_full()
        .gap(space::S7)
        .child(heading("ap-h", "Appearance", p))
        .child(group(
            "ap-theme",
            "Theme",
            p,
            vec![
                picker(s, p),
                note(
                    "ap-note",
                    "Artwork on the canvas does not follow the app's theme. What you drew \
                     stays as you drew it.",
                    p,
                ),
            ],
        ))
        .child(rule("ap-rule", p))
        .child(group(
            "ap-canvas",
            "Canvas",
            p,
            vec![note(
                "ap-soon",
                "Grid, snapping and pixel preview live in the editor's own view menu. \
                 Nothing here yet.",
                p,
            )],
        ))
}

/// Three cells, the current one raised — the shape the dashboard's grid/list
/// toggle uses, so a segmented choice reads the same everywhere.
fn picker(s: &State, p: Palette) -> El {
    let mut strip = row()
        .key("ap-picker")
        .center_y()
        .gap(space::S1)
        .padding(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well));

    for (theme, label) in [
        (Theme::System, "System"),
        (Theme::Light, "Light"),
        (Theme::Dark, "Dark"),
    ] {
        let on = s.theme == theme;
        strip = strip.child(
            row()
                .key(match theme {
                    Theme::System => "ap-system",
                    Theme::Light => "ap-light",
                    Theme::Dark => "ap-dark",
                })
                .role("button")
                .label(label)
                .focusable(true)
                .center()
                .h(26.0)
                .px(space::S5)
                .radius(3.0)
                .fill(if on { c(p.raised) } else { ui::clear() })
                .child(text(label.to_owned()).font(ui_style()).color(c(if on {
                    p.text
                } else {
                    p.text_faint
                })))
                .on_press(move |st: &mut State| st.theme = theme),
        );
    }

    row()
        .key("ap-row")
        .w_full()
        .center_y()
        .gap(space::S5)
        .py(space::S3)
        .child(
            col()
                .key("ap-label")
                .grow(1.0)
                .gap(2.0)
                .child(
                    text("Interface".to_owned())
                        .font(ui_style())
                        .color(c(p.text)),
                )
                // **Says what the setting does, not what the screen is
                // currently doing.** Reporting "· dark" here would need the
                // OS's mode threaded down five layers to tell a person
                // something the window in front of them already shows.
                .child(
                    text(
                        match s.theme {
                            Theme::System => "Follows your Mac",
                            Theme::Light => "Always light, whatever your Mac does",
                            Theme::Dark => "Always dark, whatever your Mac does",
                        }
                        .to_owned(),
                    )
                    .font(label_style())
                    .color(c(p.text_faint)),
                ),
        )
        .child(strip)
}
