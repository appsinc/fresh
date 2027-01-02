//! Prototype inspector panel (Phase G, `docs/specs/0004-document-format.md`).
//!
//! Pure view over `doc::proto` interaction metadata using neutral chrome from
//! `ui::control` and `ui::tokens` (D-022, D-090). Takes plain data so Stage 2
//! can wire callbacks onto `State` with no extra view coupling.

use doc::proto::{Action, Interaction, OverlayPos, Transition, Trigger};
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    body_style, caps_style, chip, icon_cell, label_style, mono_label_style, toggle, ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Calm, honest note for v1 prototype scope limits.
pub(crate) const V2_PLANNED_NOTE: &str =
    "Smart Animate, conditionals, and prototype variables are planned for v2.";

/// Human label for a [`Trigger`].
#[cfg_attr(not(test), allow(dead_code))]
#[must_use]
pub(crate) fn trigger_label(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Click => "Click",
        Trigger::Hover => "Hover",
        Trigger::Press => "Press",
        Trigger::Key(_) => "Key",
    }
}

/// Human label for an [`Action`].
#[cfg_attr(not(test), allow(dead_code))]
#[must_use]
pub(crate) fn action_label(action: &Action) -> &'static str {
    match action {
        Action::Navigate(_) => "Navigate",
        Action::Overlay(_) => "Overlay",
        Action::Close => "Close",
        Action::Back => "Back",
        Action::Url(_) => "Open URL",
    }
}

/// Human label for a [`Transition`].
#[cfg_attr(not(test), allow(dead_code))]
#[must_use]
pub(crate) fn transition_label(transition: Transition) -> &'static str {
    match transition {
        Transition::None => "None",
        Transition::Dissolve => "Dissolve",
        Transition::Slide => "Slide",
    }
}

/// Human label for an [`OverlayPos`].
#[must_use]
pub(crate) fn overlay_pos_label(pos: OverlayPos) -> &'static str {
    match pos {
        OverlayPos::Center => "Center",
        OverlayPos::Top => "Top",
        OverlayPos::Bottom => "Bottom",
        OverlayPos::Left => "Left",
        OverlayPos::Right => "Right",
    }
}

/// Resolve a target frame id to its display name, or a readable fallback.
#[must_use]
pub(crate) fn target_name(id: u64, frames: &[(u64, String)]) -> String {
    frames
        .iter()
        .find(|(fid, _)| *fid == id)
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| format!("Frame {id}"))
}

/// Compact one-line summary for an interaction card header.
#[must_use]
pub(crate) fn interaction_summary(interaction: &Interaction, frames: &[(u64, String)]) -> String {
    let trig = match &interaction.trigger {
        Trigger::Click => "On click".to_owned(),
        Trigger::Hover => "On hover".to_owned(),
        Trigger::Press => "On press".to_owned(),
        Trigger::Key(key) => format!("Key {key}"),
    };
    let act = match &interaction.action {
        Action::Navigate(id) => format!("Navigate to {}", target_name(*id, frames)),
        Action::Overlay(id) => format!("Open {} overlay", target_name(*id, frames)),
        Action::Close => "Close overlay".to_owned(),
        Action::Back => "Go back".to_owned(),
        Action::Url(url) => format!("Open {url}"),
    };
    format!("{trig} -> {act}")
}

/// Prototype inspector tab view for the currently selected node.
///
/// Stage 2 attaches mutation callbacks to the element keys emitted here:
/// - `proto-add` to append a default interaction
/// - `proto-del-{i}` to remove interaction `i`
/// - `proto-trig-{i}-{kind}` to switch trigger (`click`, `hover`, `press`, `key`)
/// - `proto-act-{i}-{kind}` to switch action (`navigate`, `overlay`, `close`, `back`, `url`)
/// - `proto-target-{i}` to pick the destination frame or edit URL
/// - `proto-trans-{i}-{kind}` to switch transition (`none`, `dissolve`, `slide`)
/// - `proto-dur-{i}` to edit or scrub transition duration in milliseconds
/// - `proto-pos-{i}-{pos}` to change overlay anchor position
/// - `proto-scrim-{i}` / `proto-outside-{i}` to toggle overlay scrim and outside dismissal
/// - `proto-fixed` to toggle `prop:fixed` presentation pinning
#[cfg_attr(not(test), allow(dead_code))]
#[must_use]
pub(crate) fn view(
    selected_name: &str,
    interactions: &[Interaction],
    fixed: bool,
    frames: &[(u64, String)],
    p: Palette,
) -> El {
    build_view(None, selected_name, interactions, fixed, frames, p)
}

/// Interactive prototype inspector tab backed by `State` and `client::proto`.
#[must_use]
pub(crate) fn view_live(s: &crate::State, node: crdt::NodeId, p: Palette) -> El {
    let selected_name = s
        .doc
        .editor
        .document()
        .get(node, client::tree::NAME)
        .unwrap_or("Layer")
        .to_owned();
    let interactions = client::proto::interactions_of(&s.doc.editor, node);
    let fixed = client::proto::is_fixed(&s.doc.editor, node);
    let frames = s.proto_frames();
    build_view(Some(node), &selected_name, &interactions, fixed, &frames, p)
}

fn build_view(
    node: Option<crdt::NodeId>,
    selected_name: &str,
    interactions: &[Interaction],
    fixed: bool,
    frames: &[(u64, String)],
    p: Palette,
) -> El {
    let mut root = col()
        .key("proto-panel")
        .w_full()
        .gap(space::S4)
        .px(10.0)
        .py(space::S4)
        .child(header(node, selected_name, interactions.len(), p));

    if interactions.is_empty() {
        root = root.child(empty_state(p));
    } else {
        let mut list = col().key("proto-list").w_full().gap(space::S3);
        for (i, interaction) in interactions.iter().enumerate() {
            list = list.child(interaction_card(node, i, interaction, frames, p));
        }
        root = root.child(list);
    }

    root = root
        .child(el().key("proto-rule-1").w_full().h(1.0).fill(c(p.line)))
        .child(scroll_section(node, fixed, p))
        .child(el().key("proto-rule-2").w_full().h(1.0).fill(c(p.line)))
        .child(roadmap_note(p));

    root
}

fn header(node: Option<crdt::NodeId>, selected_name: &str, count: usize, p: Palette) -> El {
    let mut add = icon_cell("proto-add", &ui::icon::ADD, false, p);
    if let Some(id) = node {
        add = add.on_press(move |st: &mut crate::State| st.proto_add(id));
    }
    row()
        .key("proto-head")
        .w_full()
        .h(26.0)
        .center_y()
        .gap(space::S3)
        .child(
            text("INTERACTIONS")
                .font(caps_style())
                .color(c(p.text_faint)),
        )
        .child(chip("proto-count", &count.to_string(), p.text_dim, p))
        .child(row().key("proto-head-sp").grow(1.0))
        .child(
            text(selected_name.to_owned())
                .font(label_style())
                .color(c(p.text_dim)),
        )
        .child(add)
}

fn empty_state(p: Palette) -> El {
    col()
        .key("proto-empty")
        .w_full()
        .gap(space::S2)
        .px(space::S4)
        .py(space::S5)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            text("No interactions yet")
                .font(body_style())
                .color(c(p.text_dim)),
        )
        .child(
            text("Click + to add a navigate, overlay, close, back, or URL interaction.")
                .font(label_style())
                .color(c(p.text_faint))
                .wrap(),
        )
}

fn interaction_card(
    node: Option<crdt::NodeId>,
    i: usize,
    interaction: &Interaction,
    frames: &[(u64, String)],
    p: Palette,
) -> El {
    let mut del = icon_cell(&format!("proto-del-{i}"), &ui::icon::REMOVE, false, p);
    if let Some(id) = node {
        del = del.on_press(move |st: &mut crate::State| st.proto_remove(id, i));
    }
    let mut card = col()
        .key(format!("proto-card-{i}"))
        .w_full()
        .gap(space::S3)
        .padding(space::S4)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .child(
            row()
                .key(format!("proto-card-head-{i}"))
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    text(interaction_summary(interaction, frames))
                        .font(label_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(del),
        )
        .child(trigger_row(node, i, &interaction.trigger, p))
        .child(action_row(node, i, &interaction.action, p));

    match &interaction.action {
        Action::Navigate(id) | Action::Overlay(id) => {
            card = card.child(target_row(node, i, *id, frames, p));
        }
        Action::Url(url) => {
            card = card.child(url_row(i, url, p));
        }
        Action::Close | Action::Back => {}
    }

    card = card.child(transition_row(
        node,
        i,
        interaction.transition,
        interaction.duration_ms,
        p,
    ));

    if matches!(interaction.action, Action::Overlay(_)) {
        card = card.child(overlay_options(node, i, interaction, p));
    }

    card
}

fn trigger_row(node: Option<crdt::NodeId>, i: usize, trigger: &Trigger, p: Palette) -> El {
    let is_click = matches!(trigger, Trigger::Click);
    let is_hover = matches!(trigger, Trigger::Hover);
    let is_press = matches!(trigger, Trigger::Press);
    let is_key = matches!(trigger, Trigger::Key(_));

    let btn = |suffix: &str, label: &str, active: bool, next: Trigger| {
        let mut el = pill(&format!("proto-trig-{i}-{suffix}"), label, active, p);
        if let Some(id) = node {
            el = el.on_press(move |st: &mut crate::State| {
                let trig = next.clone();
                st.proto_mutate(id, i, |item, _| item.trigger = trig);
            });
        }
        el
    };

    let mut group = col()
        .key(format!("proto-trig-grp-{i}"))
        .w_full()
        .gap(space::S2)
        .child(section_label("Trigger", p))
        .child(
            row()
                .key(format!("proto-trig-row-{i}"))
                .w_full()
                .gap(space::S2)
                .child(btn("click", "Click", is_click, Trigger::Click))
                .child(btn("hover", "Hover", is_hover, Trigger::Hover))
                .child(btn("press", "Press", is_press, Trigger::Press))
                .child(btn("key", "Key", is_key, Trigger::Key("Enter".to_owned()))),
        );

    if let Trigger::Key(key) = trigger {
        group = group.child(value_row(&format!("proto-key-{i}"), "Key", key, true, p));
    }

    group
}

fn action_row(node: Option<crdt::NodeId>, i: usize, action: &Action, p: Palette) -> El {
    let is_nav = matches!(action, Action::Navigate(_));
    let is_ov = matches!(action, Action::Overlay(_));
    let is_close = matches!(action, Action::Close);
    let is_back = matches!(action, Action::Back);
    let is_url = matches!(action, Action::Url(_));

    let btn = |suffix: &str, label: &str, active: bool, kind: u8| {
        let mut el = pill(&format!("proto-act-{i}-{suffix}"), label, active, p);
        if let Some(id) = node {
            el = el.on_press(move |st: &mut crate::State| {
                st.proto_mutate(id, i, |item, frames| {
                    let fallback = item
                        .target()
                        .or_else(|| {
                            frames
                                .iter()
                                .find(|(fid, _)| *fid != id)
                                .map(|(fid, _)| *fid)
                        })
                        .or_else(|| frames.first().map(|(fid, _)| *fid))
                        .unwrap_or(id);
                    item.action = match kind {
                        0 => Action::Navigate(fallback),
                        1 => Action::Overlay(fallback),
                        2 => Action::Close,
                        3 => Action::Back,
                        _ => Action::Url("https://freshdesign.ai".to_owned()),
                    };
                });
            });
        }
        el
    };

    col()
        .key(format!("proto-act-grp-{i}"))
        .w_full()
        .gap(space::S2)
        .child(section_label("Action", p))
        .child(
            row()
                .key(format!("proto-act-row-a-{i}"))
                .w_full()
                .gap(space::S2)
                .child(btn("navigate", "Navigate", is_nav, 0))
                .child(btn("overlay", "Overlay", is_ov, 1))
                .child(btn("close", "Close", is_close, 2)),
        )
        .child(
            row()
                .key(format!("proto-act-row-b-{i}"))
                .w_full()
                .gap(space::S2)
                .child(btn("back", "Back", is_back, 3))
                .child(btn("url", "Open URL", is_url, 4)),
        )
}

fn target_row(
    node: Option<crdt::NodeId>,
    i: usize,
    target_id: u64,
    frames: &[(u64, String)],
    p: Palette,
) -> El {
    let name = target_name(target_id, frames);
    let key = format!("proto-target-{i}");
    let mut r = row()
        .key(key.clone())
        .role("button")
        .label(format!("Destination frame {name}"))
        .focusable(true)
        .w_full()
        .h(26.0)
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(rune::icon(&ui::icon::FRAME, 11.0).color(c(p.text_faint)))
        .child(text(name).font(ui_style()).color(c(p.text)).grow(1.0))
        .child(rune::icon(&ui::icon::CHEVRON, 10.0).color(c(p.text_faint)));
    if let Some(id) = node {
        let choices: Vec<(String, String)> = frames
            .iter()
            .map(|(fid, fname)| (fid.to_string(), fname.clone()))
            .collect();
        let current = target_id.to_string();
        r = r.on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let mut menu = rune::PopupMenu::new();
            for (fid, fname) in &choices {
                let mut item = rune::PopupItem::new(fid, fname);
                if fid == &current {
                    item = item.checked(true);
                }
                menu = menu.item(item);
            }
            tx.popup_menu(
                menu,
                key.clone(),
                move |st: &mut crate::State, picked, _| {
                    if let Some(fid) = picked.and_then(|raw| raw.parse::<u64>().ok()) {
                        st.proto_mutate(id, i, |item, _| {
                            item.action = match item.action {
                                Action::Overlay(_) => Action::Overlay(fid),
                                _ => Action::Navigate(fid),
                            };
                        });
                    }
                },
            );
        });
    }
    r
}

fn url_row(i: usize, url: &str, p: Palette) -> El {
    value_row(&format!("proto-url-{i}"), "URL", url, true, p)
}

fn transition_row(
    node: Option<crdt::NodeId>,
    i: usize,
    transition: Transition,
    duration_ms: u16,
    p: Palette,
) -> El {
    let btn = |suffix: &str, label: &str, active: bool, next: Transition| {
        let mut el = pill(&format!("proto-trans-{i}-{suffix}"), label, active, p);
        if let Some(id) = node {
            el = el.on_press(move |st: &mut crate::State| {
                st.proto_mutate(id, i, |item, _| item.transition = next);
            });
        }
        el
    };

    let mut group = col()
        .key(format!("proto-trans-grp-{i}"))
        .w_full()
        .gap(space::S2)
        .child(section_label("Transition", p))
        .child(
            row()
                .key(format!("proto-trans-row-{i}"))
                .w_full()
                .gap(space::S2)
                .child(btn(
                    "none",
                    "None",
                    transition == Transition::None,
                    Transition::None,
                ))
                .child(btn(
                    "dissolve",
                    "Dissolve",
                    transition == Transition::Dissolve,
                    Transition::Dissolve,
                ))
                .child(btn(
                    "slide",
                    "Slide",
                    transition == Transition::Slide,
                    Transition::Slide,
                )),
        );

    if transition != Transition::None {
        let mut dur = value_row(
            &format!("proto-dur-{i}"),
            "Duration",
            &format!("{duration_ms}ms"),
            true,
            p,
        );
        if let Some(id) = node {
            dur = dur.on_press(move |st: &mut crate::State| {
                st.proto_mutate(id, i, |item, _| {
                    item.duration_ms = match item.duration_ms {
                        0..=149 => 200,
                        150..=249 => 300,
                        250..=399 => 500,
                        _ => 100,
                    };
                });
            });
        }
        group = group.child(dur);
    }

    group
}

fn overlay_options(
    node: Option<crdt::NodeId>,
    i: usize,
    interaction: &Interaction,
    p: Palette,
) -> El {
    let pos_button = |pos: OverlayPos, key_suffix: &str| {
        let mut el = pill(
            &format!("proto-pos-{i}-{key_suffix}"),
            overlay_pos_label(pos),
            interaction.pos == pos,
            p,
        );
        if let Some(id) = node {
            el = el.on_press(move |st: &mut crate::State| {
                st.proto_mutate(id, i, |item, _| item.pos = pos);
            });
        }
        el
    };

    let mut scrim = toggle_row(
        &format!("proto-scrim-{i}"),
        "Background scrim",
        interaction.scrim,
        p,
    );
    let mut outside = toggle_row(
        &format!("proto-outside-{i}"),
        "Close on outside click",
        interaction.close_outside,
        p,
    );
    if let Some(id) = node {
        scrim = scrim.on_press(move |st: &mut crate::State| {
            st.proto_mutate(id, i, |item, _| item.scrim = !item.scrim);
        });
        outside = outside.on_press(move |st: &mut crate::State| {
            st.proto_mutate(id, i, |item, _| item.close_outside = !item.close_outside);
        });
    }

    col()
        .key(format!("proto-ov-{i}"))
        .w_full()
        .gap(space::S2)
        .pt(space::S2)
        .child(
            el().key(format!("proto-ov-rule-{i}"))
                .w_full()
                .h(1.0)
                .fill(c(p.line)),
        )
        .child(section_label("Overlay position", p))
        .child(
            row()
                .key(format!("proto-pos-row-a-{i}"))
                .w_full()
                .gap(space::S2)
                .child(pos_button(OverlayPos::Center, "center"))
                .child(pos_button(OverlayPos::Top, "top"))
                .child(pos_button(OverlayPos::Bottom, "bottom")),
        )
        .child(
            row()
                .key(format!("proto-pos-row-b-{i}"))
                .w_full()
                .gap(space::S2)
                .child(pos_button(OverlayPos::Left, "left"))
                .child(pos_button(OverlayPos::Right, "right")),
        )
        .child(scrim)
        .child(outside)
}

fn scroll_section(node: Option<crdt::NodeId>, fixed: bool, p: Palette) -> El {
    let mut fixed_row = toggle_row("proto-fixed", "Fixed position", fixed, p);
    if let Some(id) = node {
        fixed_row = fixed_row.on_press(move |st: &mut crate::State| st.proto_toggle_fixed(id));
    }
    col()
        .key("proto-scroll")
        .w_full()
        .gap(space::S2)
        .child(
            text("SCROLL BEHAVIOR")
                .font(caps_style())
                .color(c(p.text_faint)),
        )
        .child(fixed_row)
}

fn roadmap_note(p: Palette) -> El {
    col()
        .key("proto-v2-note")
        .w_full()
        .px(space::S3)
        .py(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .child(
            text(V2_PLANNED_NOTE)
                .font(label_style())
                .color(c(p.text_faint))
                .w_full()
                .wrap(),
        )
}

fn section_label(label: &str, p: Palette) -> El {
    text(label.to_owned())
        .font(label_style())
        .color(c(p.text_faint))
}

fn pill(key: &str, label: &str, active: bool, p: Palette) -> El {
    let fg = if active { p.on_accent } else { p.text_dim };
    let bg = if active { p.accent } else { p.well };
    let stroke = if active { p.accent } else { p.line };
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .grow(1.0)
        .h(22.0)
        .center()
        .px(space::S2)
        .radius(radius::CONTROL)
        .fill(c(bg))
        .border(1.0, c(stroke))
        .child(text(label.to_owned()).font(label_style()).color(c(fg)))
}

fn value_row(key: &str, label: &str, value: &str, mono: bool, p: Palette) -> El {
    let style = if mono { mono_label_style() } else { ui_style() };
    row()
        .key(key)
        .w_full()
        .h(24.0)
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            text(label.to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(row().key("sp").grow(1.0))
        .child(text(value.to_owned()).font(style).color(c(p.text)))
}

fn toggle_row(key: &str, label: &str, on: bool, p: Palette) -> El {
    row()
        .key(format!("{key}-row"))
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .child(
            text(label.to_owned())
                .font(body_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(toggle(key, on, label, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_frames() -> Vec<(u64, String)> {
        vec![
            (10, "Home".to_owned()),
            (20, "Checkout".to_owned()),
            (30, "Confirm modal".to_owned()),
        ]
    }

    #[test]
    fn labels_and_target_resolution_are_readable() {
        let frames = sample_frames();
        assert_eq!(trigger_label(&Trigger::Click), "Click");
        assert_eq!(trigger_label(&Trigger::Hover), "Hover");
        assert_eq!(trigger_label(&Trigger::Press), "Press");
        assert_eq!(trigger_label(&Trigger::Key("Enter".to_owned())), "Key");

        assert_eq!(action_label(&Action::Navigate(20)), "Navigate");
        assert_eq!(action_label(&Action::Overlay(30)), "Overlay");
        assert_eq!(action_label(&Action::Close), "Close");
        assert_eq!(action_label(&Action::Back), "Back");
        assert_eq!(
            action_label(&Action::Url("https://freshdesign.ai".to_owned())),
            "Open URL"
        );

        assert_eq!(transition_label(Transition::None), "None");
        assert_eq!(transition_label(Transition::Dissolve), "Dissolve");
        assert_eq!(transition_label(Transition::Slide), "Slide");

        assert_eq!(overlay_pos_label(OverlayPos::Center), "Center");
        assert_eq!(overlay_pos_label(OverlayPos::Top), "Top");
        assert_eq!(overlay_pos_label(OverlayPos::Bottom), "Bottom");
        assert_eq!(overlay_pos_label(OverlayPos::Left), "Left");
        assert_eq!(overlay_pos_label(OverlayPos::Right), "Right");

        assert_eq!(target_name(20, &frames), "Checkout");
        assert_eq!(target_name(999, &frames), "Frame 999");
    }

    #[test]
    fn interaction_summary_formats_every_action_kind() {
        let frames = sample_frames();
        let nav = Interaction::new(Trigger::Click, Action::Navigate(20));
        assert_eq!(
            interaction_summary(&nav, &frames),
            "On click -> Navigate to Checkout"
        );

        let ov = Interaction::new(Trigger::Hover, Action::Overlay(30));
        assert_eq!(
            interaction_summary(&ov, &frames),
            "On hover -> Open Confirm modal overlay"
        );

        let close = Interaction::new(Trigger::Key("Escape".to_owned()), Action::Close);
        assert_eq!(
            interaction_summary(&close, &frames),
            "Key Escape -> Close overlay"
        );

        let back = Interaction::new(Trigger::Press, Action::Back);
        assert_eq!(interaction_summary(&back, &frames), "On press -> Go back");

        let url = Interaction::new(
            Trigger::Click,
            Action::Url("https://freshdesign.ai".to_owned()),
        );
        assert_eq!(
            interaction_summary(&url, &frames),
            "On click -> Open https://freshdesign.ai"
        );
    }

    #[test]
    fn view_builds_empty_and_populated_in_both_themes() {
        let frames = sample_frames();
        let mut overlay = Interaction::new(Trigger::Click, Action::Overlay(30));
        overlay.transition = Transition::Slide;
        overlay.duration_ms = 250;
        overlay.pos = OverlayPos::Bottom;
        overlay.scrim = true;
        overlay.close_outside = false;

        let mut nav = Interaction::new(Trigger::Key("Enter".to_owned()), Action::Navigate(20));
        nav.transition = Transition::Dissolve;
        nav.duration_ms = 200;

        let url = Interaction::new(
            Trigger::Press,
            Action::Url("https://freshdesign.ai".to_owned()),
        );
        let list = [nav, overlay, url];

        for dark in [true, false] {
            let p = Palette::new(dark);
            let _empty = view("Button", &[], false, &frames, p);
            let _full = view("Pay button", &list, true, &frames, p);
        }
    }
}
