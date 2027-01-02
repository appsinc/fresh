//! Presentation-mode viewport and overlay view builders for the web shell (0048).

use doc::proto::OverlayPos;
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    Emphasis, body_style, button, button_icon, chip, fade, label_style, title_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::present::{DEVICES, Hotspot, Presentation, frame_size_of, hotspots_in, node_label};

/// Maximum viewport box fitted inside the browser stage.
const MAX_VIEWPORT: (f32, f32) = (1100.0, 620.0);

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

/// View descriptor for one stacked overlay sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OverlayView {
    pub title: String,
    pub pos: OverlayPos,
    pub scrim: bool,
    pub close_outside: bool,
    pub hotspots: Vec<Hotspot>,
}

/// Snapshot rendered by [`build_overlay`].
#[derive(Debug, Clone)]
pub(crate) struct OverlayModel<'a> {
    pub interactive: bool,
    pub frame_title: &'a str,
    pub frame_size: (f32, f32),
    pub device_label: &'a str,
    pub can_go_back: bool,
    pub hotspots: &'a [Hotspot],
    pub last_url: Option<&'a str>,
    pub overlays: &'a [OverlayView],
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

/// Interactive presentation-mode overlay wired directly to [`State`].
#[must_use]
pub(crate) fn overlay_live(s: &State, pres: &Presentation, p: Palette) -> El {
    let (device_name, dw, dh) = DEVICES[pres.device.min(DEVICES.len() - 1)];
    let editor = &s.live.editor;
    let current = pres.session.current();
    let frame_title = current.map_or_else(|| "Frame".to_owned(), |id| node_label(editor, id));
    let frame_size = current.map_or((dw, dh), |id| frame_size_of(editor, id, (dw, dh)));
    let can_go_back = !pres.session.back_stack().is_empty() || !pres.session.overlays().is_empty();
    let hotspots = current
        .map(|id| hotspots_in(editor, pres.session.graph(), id))
        .unwrap_or_default();
    let overlays: Vec<OverlayView> = pres
        .session
        .overlays()
        .iter()
        .map(|entry| OverlayView {
            title: node_label(editor, entry.node),
            pos: entry.pos,
            scrim: entry.scrim,
            close_outside: entry.close_outside,
            hotspots: hotspots_in(editor, pres.session.graph(), entry.node),
        })
        .collect();
    let device_label = format!(
        "{device_name} {}x{}",
        frame_size.0.round() as i32,
        frame_size.1.round() as i32
    );

    build_overlay(
        &OverlayModel {
            interactive: true,
            frame_title: &frame_title,
            frame_size,
            device_label: &device_label,
            can_go_back,
            hotspots: &hotspots,
            last_url: pres.last_url.as_deref(),
            overlays: &overlays,
        },
        p,
    )
}

/// Build the full presentation-mode overlay tree from an [`OverlayModel`].
#[must_use]
pub(crate) fn build_overlay(model: &OverlayModel<'_>, p: Palette) -> El {
    let (vw, vh) = fitted_frame_size(model.frame_size, MAX_VIEWPORT);

    let mut body = col()
        .key("pres-frame-body")
        .w_full()
        .h_full()
        .center()
        .gap(space::S4)
        .px(space::S6)
        .child(
            text(model.frame_title.to_owned())
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text(format!(
                "{}x{}",
                model.frame_size.0.round() as i32,
                model.frame_size.1.round() as i32
            ))
            .font(label_style())
            .color(c(p.text_faint)),
        );

    if model.hotspots.is_empty() {
        body = body.child(
            text("No click interactions on this frame")
                .font(label_style())
                .color(c(p.text_faint)),
        );
    } else {
        body = body.child(hotspot_group(
            "pres-hotspots",
            "pres-hotspot",
            model.interactive,
            model.hotspots,
            p,
        ));
    }

    if let Some(url) = model.last_url {
        body = body.child(
            row()
                .key("pres-url-banner")
                .center_y()
                .gap(space::S2)
                .px(space::S4)
                .py(space::S2)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line_strong))
                .child(rune::icon(&ui::icon::LINK, 12.0).color(c(p.accent)))
                .child(
                    text(format!("External link: {url}"))
                        .font(label_style())
                        .color(c(p.text_dim)),
                ),
        );
    }

    let mut viewport = col()
        .key("pres-viewport")
        .w(vw)
        .h(vh)
        .radius(radius::CARD)
        .fill(c(p.bg))
        .border(1.0, c(p.line_strong))
        .shadow(20.0, 56.0, c(p.shadow))
        .clip_rounded(radius::CARD)
        .child(body);

    let last = model.overlays.len().saturating_sub(1);
    for (i, ov) in model.overlays.iter().enumerate() {
        let dismissable = model.interactive && i == last && ov.close_outside;
        viewport = viewport.child(overlay_layer(
            i,
            ov,
            model.interactive,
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
            model.interactive,
            model.frame_title,
            model.device_label,
            model.can_go_back,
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
                    text("Left arrow back \u{b7} R restarts \u{b7} Esc exits")
                        .font(label_style())
                        .color(c(p.text_faint)),
                ),
        )
}

fn hotspot_group(
    group_key: &str,
    prefix: &str,
    interactive: bool,
    hotspots: &[Hotspot],
    p: Palette,
) -> El {
    let mut list = row()
        .key(group_key)
        .flex_wrap()
        .center()
        .gap(space::S3)
        .px(space::S4);
    for h in hotspots {
        let glyph = if h.is_url {
            &ui::icon::LINK
        } else {
            &ui::icon::FORWARD
        };
        let mut card = row()
            .key(format!("{prefix}-{}", h.node))
            .role("button")
            .label(h.label.clone())
            .focusable(true)
            .center_y()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            .radius(radius::CONTROL)
            .fill(c(p.panel))
            .border(1.0, c(p.line_strong))
            .child(rune::icon(glyph, 13.0).color(c(p.accent)))
            .child(
                col()
                    .key(format!("{prefix}-meta-{}", h.node))
                    .gap(space::S1)
                    .child(text(h.label.clone()).font(ui_style()).color(c(p.text)))
                    .child(
                        text(h.summary.clone())
                            .font(label_style())
                            .color(c(p.text_dim)),
                    ),
            );
        if h.fixed {
            card = card.child(chip(
                &format!("{prefix}-fixed-{}", h.node),
                "fixed",
                p.text_dim,
                p,
            ));
        }
        if interactive {
            let node = h.node;
            card = card.on_press(move |st: &mut State| {
                st.click_hotspot(node);
            });
        }
        list = list.child(card);
    }
    list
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
    let mut device = chip("pres-device", device_label, p.text_dim, p);

    if interactive {
        if can_go_back {
            back = back.on_press(|st: &mut State| {
                st.back_presentation();
            });
        }
        restart = restart.on_press(|st: &mut State| {
            st.restart_presentation();
        });
        exit = exit.on_press(|st: &mut State| {
            st.exit_presentation();
        });
        device = device.on_press(|st: &mut State| {
            st.cycle_presentation_device();
        });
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
        .child(device)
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
    ov: &OverlayView,
    interactive: bool,
    dismissable: bool,
    viewport_size: (f32, f32),
    p: Palette,
) -> El {
    let place = placement_for(ov.pos);
    let sheet_w = if place.fill_width {
        viewport_size.0
    } else {
        (viewport_size.0 * 0.62).clamp(180.0, 360.0)
    };
    let sheet_h = if place.fill_height {
        viewport_size.1
    } else {
        (viewport_size.1 * 0.38).clamp(112.0, 260.0)
    };

    let hint = if ov.close_outside {
        "Click outside or press Escape to dismiss."
    } else {
        "Press Escape to dismiss."
    };

    let mut sheet = col()
        .key(format!("pres-ov-sheet-{i}"))
        .w(sheet_w)
        .h(sheet_h)
        .center()
        .gap(space::S3)
        .padding(space::S5)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(16.0, 40.0, c(p.shadow))
        .child(text(ov.title.clone()).font(ui_style()).color(c(p.text)))
        .child(text(hint).font(label_style()).color(c(p.text_faint)));

    if !ov.hotspots.is_empty() {
        sheet = sheet.child(hotspot_group(
            &format!("pres-ov-hotspots-{i}"),
            &format!("pres-ov-hotspot-{i}"),
            interactive,
            &ov.hotspots,
            p,
        ));
    }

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
    if ov.scrim {
        scrim_bg = scrim_bg.fill(c(fade(p.canvas, 0.55)));
    }
    if dismissable {
        scrim_bg = scrim_bg.on_press(|st: &mut State| {
            st.outside_click_overlay();
        });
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
