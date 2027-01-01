//! Pure presentation-mode overlay view helper (Phase G).
//!
//! Draws a device-sized viewport frame with Back, Restart, and Exit controls,
//! an Escape keycap hint, and stacked overlays anchored by `doc::proto::OverlayPos`
//! with optional scrims.

use doc::proto::OverlayPos;
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    Emphasis, body_style, button, button_icon, chip, fade, label_style, title_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Horizontal anchor strategy inside the presentation viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HAlign {
    Start,
    Center,
    End,
}

/// Vertical anchor strategy inside the presentation viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VAlign {
    Start,
    Center,
    End,
}

/// Resolved overlay placement inside the viewport container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OverlayPlacement {
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub fill_width: bool,
    pub fill_height: bool,
}

/// Map a declarative [`OverlayPos`] to viewport alignment and stretching.
#[must_use]
pub(crate) const fn placement_for(pos: OverlayPos) -> OverlayPlacement {
    match pos {
        OverlayPos::Center => OverlayPlacement {
            h_align: HAlign::Center,
            v_align: VAlign::Center,
            fill_width: false,
            fill_height: false,
        },
        OverlayPos::Top => OverlayPlacement {
            h_align: HAlign::Center,
            v_align: VAlign::Start,
            fill_width: true,
            fill_height: false,
        },
        OverlayPos::Bottom => OverlayPlacement {
            h_align: HAlign::Center,
            v_align: VAlign::End,
            fill_width: true,
            fill_height: false,
        },
        OverlayPos::Left => OverlayPlacement {
            h_align: HAlign::Start,
            v_align: VAlign::Center,
            fill_width: false,
            fill_height: true,
        },
        OverlayPos::Right => OverlayPlacement {
            h_align: HAlign::End,
            v_align: VAlign::Center,
            fill_width: false,
            fill_height: true,
        },
    }
}

/// Fit a frame's logical size inside `max_viewport`, preserving aspect ratio.
#[must_use]
pub(crate) fn fitted_frame_size(frame_size: (f32, f32), max_viewport: (f32, f32)) -> (f32, f32) {
    let fw = frame_size.0.max(1.0);
    let fh = frame_size.1.max(1.0);
    let mw = max_viewport.0.max(1.0);
    let mh = max_viewport.1.max(1.0);
    let scale = (mw / fw).min(mh / fh).min(1.0);
    ((fw * scale).round(), (fh * scale).round())
}

/// Build the full presentation-mode overlay tree.
///
/// Stage 2 attaches callbacks to:
/// - `pres-back` (when `can_go_back` is true)
/// - `pres-restart`
/// - `pres-exit`
/// - `pres-scrim-{i}` (when overlay `i` closes on outside click)
#[cfg_attr(not(test), allow(dead_code))]
#[must_use]
pub(crate) fn overlay(
    frame_title: &str,
    frame_size: (f32, f32),
    device_label: &str,
    can_go_back: bool,
    overlays: &[(String, OverlayPos, bool)],
    p: Palette,
) -> El {
    let close_flags: Vec<bool> = overlays.iter().map(|_| false).collect();
    build_overlay(
        false,
        frame_title,
        frame_size,
        device_label,
        can_go_back,
        overlays,
        &close_flags,
        p,
    )
}

/// Interactive presentation-mode overlay wired directly to `State`.
#[must_use]
pub(crate) fn overlay_live(s: &crate::State, session: &client::proto::Session, p: Palette) -> El {
    let (device_name, dw, dh) =
        crate::proto_state::DEVICES[s.proto_device.min(crate::proto_state::DEVICES.len() - 1)];
    let frame_title = session
        .current()
        .and_then(|id| s.doc.editor.document().get(id, client::tree::NAME))
        .unwrap_or("Frame")
        .to_owned();
    let frame_size = session
        .current()
        .and_then(|id| {
            let page = s.active_page()?;
            crate::document_scene::rects(&s.doc.editor, page, s.active())
                .into_iter()
                .find(|r| r.node == id)
                .map(|r| (r.w, r.h))
        })
        .unwrap_or((dw, dh));
    let can_go_back = !session.back_stack().is_empty() || !session.overlays().is_empty();
    let overlays: Vec<(String, OverlayPos, bool)> = session
        .overlays()
        .iter()
        .map(|entry| {
            let title = s
                .doc
                .editor
                .document()
                .get(entry.node, client::tree::NAME)
                .unwrap_or("Overlay")
                .to_owned();
            (title, entry.pos, entry.scrim)
        })
        .collect();
    let close_flags: Vec<bool> = session.overlays().iter().map(|e| e.close_outside).collect();
    let device_label = format!(
        "{device_name} {}x{}",
        frame_size.0.round() as i32,
        frame_size.1.round() as i32
    );
    build_overlay(
        true,
        &frame_title,
        frame_size,
        &device_label,
        can_go_back,
        &overlays,
        &close_flags,
        p,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_overlay(
    interactive: bool,
    frame_title: &str,
    frame_size: (f32, f32),
    device_label: &str,
    can_go_back: bool,
    overlays: &[(String, OverlayPos, bool)],
    close_outside: &[bool],
    p: Palette,
) -> El {
    let (vw, vh) = fitted_frame_size(frame_size, (1280.0, 760.0));

    let mut viewport = col()
        .key("pres-viewport")
        .w(vw)
        .h(vh)
        .radius(radius::CARD)
        .fill(c(p.bg))
        .border(1.0, c(p.line_strong))
        .shadow(20.0, 56.0, c(p.shadow))
        .clip_rounded(radius::CARD)
        .child(
            col()
                .key("pres-frame-body")
                .w_full()
                .h_full()
                .center()
                .gap(space::S3)
                .child(
                    text(frame_title.to_owned())
                        .font(title_style())
                        .color(c(p.text)),
                )
                .child(
                    text(format!(
                        "{}x{}",
                        frame_size.0.round() as i32,
                        frame_size.1.round() as i32
                    ))
                    .font(label_style())
                    .color(c(p.text_faint)),
                ),
        );

    let last = overlays.len().saturating_sub(1);
    for (i, (title, pos, scrim)) in overlays.iter().enumerate() {
        let dismissable =
            interactive && i == last && close_outside.get(i).copied().unwrap_or(false);
        viewport = viewport.child(overlay_layer(
            i,
            title,
            *pos,
            *scrim,
            dismissable,
            (vw, vh),
            p,
        ));
    }

    col()
        .key("pres-root")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(chrome_bar(
            interactive,
            frame_title,
            device_label,
            can_go_back,
            p,
        ))
        .child(
            col()
                .key("pres-stage")
                .w_full()
                .grow(1.0)
                .center()
                .padding(space::S7)
                .child(viewport),
        )
        .child(
            row()
                .key("pres-foot-hint")
                .w_full()
                .center()
                .pb(space::S5)
                .child(
                    text("Arrow keys navigate · R restarts · Esc exits")
                        .font(label_style())
                        .color(c(p.text_faint)),
                ),
        )
}

fn chrome_bar(
    interactive: bool,
    frame_title: &str,
    device_label: &str,
    can_go_back: bool,
    p: Palette,
) -> El {
    let mut back = if can_go_back {
        button("pres-back", "Back", Emphasis::Secondary, p)
    } else {
        row()
            .key("pres-back")
            .role("button")
            .label("Back")
            .center()
            .h(28.0)
            .px(space::S5)
            .radius(radius::CONTROL)
            .fill(c(p.panel))
            .border(1.0, c(p.line))
            .child(text("Back").font(body_style()).color(c(p.text_faint)))
    };
    let mut restart = button_icon(
        "pres-restart",
        "Restart",
        &ui::icon::RESET,
        Emphasis::Ghost,
        p,
    );
    let mut exit = button_icon(
        "pres-exit",
        "Exit",
        &ui::icon::CLOSE,
        Emphasis::Secondary,
        p,
    );
    if interactive {
        if can_go_back {
            back = back.on_press(|st: &mut crate::State| st.back_presentation());
        }
        restart = restart.on_press(|st: &mut crate::State| st.restart_presentation());
        exit = exit.on_press(|st: &mut crate::State| st.exit_presentation());
    }

    row()
        .key("pres-bar")
        .w_full()
        .h(44.0)
        .center_y()
        .gap(space::S4)
        .px(space::S6)
        .fill(c(p.panel))
        .border(1.0, c(p.line))
        .child(back)
        .child(restart)
        .child(row().key("pres-bar-sp-l").grow(1.0))
        .child(
            text(frame_title.to_owned())
                .font(ui_style())
                .color(c(p.text)),
        )
        .child(chip("pres-device", device_label, p.text_dim, p))
        .child(row().key("pres-bar-sp-r").grow(1.0))
        .child(esc_hint(p))
        .child(exit)
}

fn esc_hint(p: Palette) -> El {
    row()
        .key("pres-esc-hint")
        .center_y()
        .gap(space::S2)
        .child(
            row()
                .key("pres-esc-cap")
                .center()
                .min_w(28.0)
                .h(20.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(text("esc").font(label_style()).color(c(p.text_dim))),
        )
        .child(text("to exit").font(label_style()).color(c(p.text_faint)))
}

fn overlay_layer(
    i: usize,
    title: &str,
    pos: OverlayPos,
    scrim: bool,
    dismissable: bool,
    viewport_size: (f32, f32),
    p: Palette,
) -> El {
    let place = placement_for(pos);
    let sheet_w = if place.fill_width {
        viewport_size.0
    } else {
        (viewport_size.0 * 0.62).clamp(180.0, 360.0)
    };
    let sheet_h = if place.fill_height {
        viewport_size.1
    } else {
        (viewport_size.1 * 0.36).clamp(96.0, 260.0)
    };

    let sheet = col()
        .key(format!("pres-ov-sheet-{i}"))
        .w(sheet_w)
        .h(sheet_h)
        .center()
        .gap(space::S2)
        .padding(space::S6)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(16.0, 40.0, c(p.shadow))
        .child(text(title.to_owned()).font(ui_style()).color(c(p.text)))
        .child(
            text("Click outside or press Escape to dismiss.")
                .font(label_style())
                .color(c(p.text_faint)),
        );

    let mut h_band = row().key(format!("pres-ov-h-{i}")).w_full();
    if place.h_align == HAlign::Center || place.h_align == HAlign::End {
        h_band = h_band.child(row().key(format!("pres-ov-hl-{i}")).grow(1.0));
    }
    h_band = h_band.child(sheet);
    if place.h_align == HAlign::Center || place.h_align == HAlign::Start {
        h_band = h_band.child(row().key(format!("pres-ov-hr-{i}")).grow(1.0));
    }

    let mut scrim_bg = el()
        .key(format!("pres-scrim-{i}"))
        .w(viewport_size.0)
        .h(viewport_size.1)
        .absolute(0.0, 0.0);
    if scrim {
        scrim_bg = scrim_bg.fill(c(fade(p.canvas, 0.55)));
    }
    if dismissable {
        scrim_bg = scrim_bg.on_press(|st: &mut crate::State| st.outside_click_overlay());
    }

    let mut layer = col()
        .key(format!("pres-ov-{i}"))
        .w(viewport_size.0)
        .h(viewport_size.1)
        .absolute(0.0, 0.0)
        .child(scrim_bg);
    if place.v_align == VAlign::Center || place.v_align == VAlign::End {
        layer = layer.child(el().key(format!("pres-ov-vt-{i}")).grow(1.0));
    }
    layer = layer.child(h_band);
    if place.v_align == VAlign::Center || place.v_align == VAlign::Start {
        layer = layer.child(el().key(format!("pres-ov-vb-{i}")).grow(1.0));
    }
    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_maps_every_overlay_position() {
        assert_eq!(
            placement_for(OverlayPos::Center),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Top),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::Start,
                fill_width: true,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Bottom),
            OverlayPlacement {
                h_align: HAlign::Center,
                v_align: VAlign::End,
                fill_width: true,
                fill_height: false,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Left),
            OverlayPlacement {
                h_align: HAlign::Start,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: true,
            }
        );
        assert_eq!(
            placement_for(OverlayPos::Right),
            OverlayPlacement {
                h_align: HAlign::End,
                v_align: VAlign::Center,
                fill_width: false,
                fill_height: true,
            }
        );
    }

    #[test]
    fn fitted_frame_size_clamps_preserving_aspect_ratio() {
        assert_eq!(
            fitted_frame_size((390.0, 844.0), (1280.0, 760.0)),
            (351.0, 760.0)
        );
        assert_eq!(
            fitted_frame_size((1440.0, 900.0), (1280.0, 760.0)),
            (1216.0, 760.0)
        );
        assert_eq!(
            fitted_frame_size((400.0, 300.0), (1280.0, 760.0)),
            (400.0, 300.0)
        );
        assert_eq!(fitted_frame_size((0.0, 0.0), (800.0, 600.0)), (1.0, 1.0));
    }

    #[test]
    fn overlay_builds_in_both_themes_with_and_without_overlays() {
        let stack = [
            ("Confirm sheet".to_owned(), OverlayPos::Bottom, true),
            ("Side drawer".to_owned(), OverlayPos::Right, false),
            ("Alert".to_owned(), OverlayPos::Center, true),
        ];
        for dark in [true, false] {
            let p = Palette::new(dark);
            let _base = overlay("Home", (390.0, 844.0), "iPhone 15", false, &[], p);
            let _with_stack = overlay("Checkout", (1440.0, 900.0), "Desktop", true, &stack, p);
        }
    }
}
