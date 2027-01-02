//! Dockable bottom keyframe timeline mounted over the lower canvas in Motion Mode.

use motion::{MotionClip, Track};
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{chip_style, label_style, micro_mono_style, micro_style, status_style};
use ui::tokens::{Palette, container, radius, space};

/// Render the dockable bottom keyframe timeline for Motion Mode.
///
/// Positioned neatly between the left rail and right inspector above the status
/// bar so it never overlaps any side chrome or status readout.
#[must_use]
pub(crate) fn dock(s: &crate::State, p: Palette) -> El {
    let selected = s.doc.editor.selection().key();
    let clip = selected.and_then(|node| client::vector_motion::read_motion(&s.doc.editor, node));
    let dur_ms = clip
        .as_ref()
        .map_or_else(|| s.active_motion_duration_ms(), |c| c.duration_ms);
    let fps = clip.as_ref().map_or(60, |c| c.fps);
    let looping = clip.as_ref().is_some_and(|c| c.looping);
    let time_ms = s.vm.motion_time_ms.clamp(0.0, dur_ms as f32);
    let frac = if dur_ms > 0 {
        (time_ms / dur_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let left_inset = if s.rail_open {
        container::RAIL + 16.0
    } else {
        16.0
    };
    let right_inset = container::INSPECTOR + 16.0;
    let lane_w = (s.canvas_slot.0 - 148.0).clamp(240.0, 620.0);

    let mut body = col()
        .key("motion-timeline-dock")
        .padding(space::S4)
        .gap(space::S3)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .child(transport_row(
            s.vm.motion_playing,
            looping,
            time_ms,
            dur_ms,
            fps,
            clip.as_ref().map(|c| c.name.as_str()),
            p,
        ))
        .child(scrubber_row(dur_ms, frac, lane_w, p))
        .child(tracks_block(
            clip.as_ref(),
            s.vm.motion_track,
            dur_ms,
            frac,
            lane_w,
            p,
        ));

    body = body.pin(Some(left_inset), None, Some(right_inset), Some(38.0));
    body
}

fn transport_row(
    playing: bool,
    looping: bool,
    time_ms: f32,
    dur_ms: u32,
    fps: u32,
    clip_name: Option<&str>,
    p: Palette,
) -> El {
    let readout = format!(
        "{} ms / {} ms · {} fps",
        time_ms.round() as i64,
        dur_ms,
        fps
    );
    let mut r = row()
        .key("tl-transport")
        .w_full()
        .center_y()
        .gap(space::S2)
        .child(
            tl_btn("tl-start", "|<", false, p)
                .on_press(|st: &mut crate::State| st.scrub_motion_ms(0.0)),
        )
        .child(
            tl_btn(
                "tl-play",
                if playing { "Pause" } else { "Play" },
                playing,
                p,
            )
            .on_press(|st: &mut crate::State| st.toggle_motion_playing()),
        )
        .child(
            tl_btn("tl-back", "-100ms", false, p)
                .on_press(|st: &mut crate::State| st.step_motion_ms(-100.0)),
        )
        .child(
            tl_btn("tl-fwd", "+100ms", false, p)
                .on_press(|st: &mut crate::State| st.step_motion_ms(100.0)),
        )
        .child(
            tl_btn("tl-loop", "Loop", looping, p)
                .on_press(|st: &mut crate::State| st.toggle_motion_loop()),
        )
        .child(el().key("tl-sp").grow(1.0));

    if let Some(name) = clip_name {
        r = r.child(
            row()
                .key("tl-clip-chip")
                .center()
                .h(18.0)
                .px(space::S2)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(
                    text(name.to_owned())
                        .font(chip_style())
                        .color(c(p.text_dim)),
                ),
        );
    }

    r.child(text(readout).font(micro_mono_style()).color(c(p.text_dim)))
}

fn scrubber_row(dur_ms: u32, frac: f32, lane_w: f32, p: Palette) -> El {
    let stops = [0u32, 25, 50, 75, 100];
    let mut stop_row = row()
        .key("tl-stops")
        .w_full()
        .center_y()
        .gap(space::S2)
        .child(
            text("Timeline")
                .font(micro_style())
                .color(c(p.text_faint))
                .w(78.0),
        );

    let playhead_x = (frac * lane_w).round();
    let mut ruler = row()
        .key("tl-ruler")
        .w(lane_w)
        .h(22.0)
        .center_y()
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line));

    for (idx, pct) in stops.iter().enumerate() {
        let target_ms = dur_ms as f32 * (*pct as f32 / 100.0);
        ruler = ruler.child(
            row()
                .key(format!("tl-stop-{idx}"))
                .role("button")
                .label(format!("Scrub to {pct}%"))
                .focusable(true)
                .grow(1.0)
                .h_full()
                .center()
                .child(
                    text(format!("{pct}%"))
                        .font(micro_mono_style())
                        .color(c(p.text_faint)),
                )
                .on_press(move |st: &mut crate::State| st.scrub_motion_ms(target_ms)),
        );
    }

    // Vertical playhead needle rendered cleanly over the ruler bar.
    ruler = ruler.child(el().key("tl-needle").size(2.0, 22.0).fill(c(p.accent)).pin(
        Some(playhead_x.min((lane_w - 2.0).max(0.0))),
        Some(0.0),
        None,
        None,
    ));

    stop_row = stop_row.child(ruler);
    stop_row
}

fn tracks_block(
    clip: Option<&MotionClip>,
    active_prop: motion::TrackProp,
    dur_ms: u32,
    frac: f32,
    lane_w: f32,
    p: Palette,
) -> El {
    let Some(clip) = clip.filter(|c| !c.tracks.is_empty()) else {
        return row()
            .key("tl-empty")
            .w_full()
            .h(26.0)
            .center_y()
            .px(space::S2)
            .radius(radius::CONTROL)
            .fill(c(p.well))
            .border(1.0, c(p.line))
            .child(
                text(
                    "No keyframes yet. Pick a Motion preset or press + Keyframe in the inspector.",
                )
                .font(status_style())
                .color(c(p.text_faint)),
            );
    };

    let mut list = col().key("tl-tracks").w_full().gap(space::S1);
    for (idx, track) in clip.tracks.iter().take(4).enumerate() {
        list = list.child(track_row(
            idx,
            track,
            track.prop == active_prop,
            dur_ms,
            frac,
            lane_w,
            p,
        ));
    }
    list
}

fn track_row(
    idx: usize,
    track: &Track,
    selected: bool,
    dur_ms: u32,
    frac: f32,
    lane_w: f32,
    p: Palette,
) -> El {
    let prop = track.prop;
    let playhead_x = (frac * lane_w).round();

    let mut lane = row()
        .key(format!("tl-lane-{idx}"))
        .w(lane_w)
        .h(22.0)
        .center_y()
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(if selected { p.accent } else { p.line }))
        .child(
            el().key(format!("tl-rail-{idx}"))
                .w_full()
                .h(1.0)
                .fill(c(p.line)),
        )
        .child(
            el().key(format!("tl-line-{idx}"))
                .size(1.5, 22.0)
                .fill(c(p.accent))
                .pin(
                    Some(playhead_x.min((lane_w - 2.0).max(0.0))),
                    Some(0.0),
                    None,
                    None,
                ),
        );

    for (ki, kf) in track.keyframes.iter().enumerate() {
        let kf_frac = if dur_ms > 0 {
            (kf.time_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let x = (kf_frac * (lane_w - 14.0).max(0.0)).round();
        let jump_ms = kf.time_ms as f32;
        lane = lane.child(
            row()
                .key(format!("tl-kf-{idx}-{ki}"))
                .role("button")
                .label(format!("{} keyframe at {}ms", prop.label(), kf.time_ms))
                .focusable(true)
                .size(14.0, 14.0)
                .center()
                .radius(3.0)
                .fill(c(p.accent))
                .border(1.0, c(p.on_accent))
                .child(text("◆").font(micro_style()).color(c(p.on_accent)))
                .pin(Some(x), Some(4.0), None, None)
                .on_press(move |st: &mut crate::State| {
                    st.set_motion_track(prop);
                    st.scrub_motion_ms(jump_ms);
                }),
        );
    }

    row()
        .key(format!("tl-row-{idx}"))
        .w_full()
        .center_y()
        .gap(space::S2)
        .child(
            row()
                .key(format!("tl-lbl-{idx}"))
                .role("button")
                .label(format!("Select {} track", prop.label()))
                .focusable(true)
                .w(78.0)
                .h(22.0)
                .center_y()
                .px(space::S2)
                .radius(radius::CONTROL)
                .fill(c(if selected { p.raised } else { p.well }))
                .border(1.0, c(if selected { p.accent } else { p.line }))
                .child(
                    text(prop.label())
                        .font(label_style())
                        .color(c(if selected { p.text } else { p.text_dim }))
                        .clip_soft(0.0),
                )
                .on_press(move |st: &mut crate::State| st.set_motion_track(prop)),
        )
        .child(lane)
}

fn tl_btn(key: &'static str, label: &'static str, active: bool, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(22.0)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(if active { p.accent } else { p.well }))
        .border(1.0, c(if active { p.accent } else { p.line_strong }))
        .child(
            text(label)
                .font(status_style())
                .color(c(if active { p.on_accent } else { p.text })),
        )
}
