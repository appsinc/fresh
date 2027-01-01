//! The Import modal (Paper | Figma) and its Import Report modal (0047, D-102).
//!
//! Styled after `export_dialog.rs` and `share_modal.rs`: neutral chrome,
//! `ui::control` primitives, `ui::tokens` colours and spacing, and zero
//! Tailwind utility names in the chrome (D-022). No dedicated Paper artboard
//! exists for these surfaces yet.

use rune::{El, col, el, icon, row, text};
use ui::c;
use ui::chrome::{rail_tab, rail_tab_strip, section_header};
use ui::control::{
    Emphasis, body_style, button, field_shell, heading_style, input, label_style, micro_mono_style,
    status_style, toggle, ui_style,
};
use ui::tokens::{Palette, radius, space};

use crate::importer::{self, Tab};

/// The Import dialog overlay, or nothing while it is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.import_open {
        return None;
    }

    let tabs = row().key("imp-tabs-pad").w_full().px(18.0).pt(14.0).child(
        rail_tab_strip(
            "imp-tabs",
            vec![
                rail_tab("Paper", s.import_tab == Tab::Paper, p)
                    .on_press(|st: &mut crate::State| st.select_import_tab(Tab::Paper)),
                rail_tab("Figma", s.import_tab == Tab::Figma, p)
                    .on_press(|st: &mut crate::State| st.select_import_tab(Tab::Figma)),
            ],
            p,
        )
        .grow(1.0),
    );

    let body = match s.import_tab {
        Tab::Paper => paper_body(s, p),
        Tab::Figma => figma_body(s, p),
    };

    let card = col()
        .key("import-card")
        .w(580.0)
        .radius(radius::MODAL)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        // A press on the card does not dismiss the scrim behind it.
        .on_press(|_st: &mut crate::State| {})
        .child(modal_header("imp-head", "Import", "imp-close", p, |st| {
            st.close_import()
        }))
        .child(rule("imp-r1", p))
        .child(tabs)
        .child(body)
        .child(rule("imp-r2", p))
        .child(import_footer(s, p));

    Some(
        col()
            .key("import-overlay")
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgba_u8(0, 0, 0, 153))
            .on_press(|st: &mut crate::State| st.close_import())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

fn paper_body(s: &crate::State, p: Palette) -> El {
    let landing_note = if s.api.is_some() {
        "Creates a new file named by the export. Every class and token change is recorded in the report."
    } else {
        "Offline: adds a new page to the open document and merges tokens without replacing yours."
    };

    let mut content = col()
        .key("imp-paper")
        .w_full()
        .px(18.0)
        .py(18.0)
        .gap(14.0)
        .child(
            text("Paste a Paper JSX export from the clipboard, or choose a file from disk.")
                .font(body_style())
                .color(c(p.text_dim)),
        )
        .child(
            row()
                .key("imp-paper-actions")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    button("imp-paste", "Paste and import", Emphasis::Primary, p)
                        .on_press(|st: &mut crate::State| st.request_import_paste()),
                )
                .child(
                    button("imp-pick", "Choose file\u{2026}", Emphasis::Secondary, p)
                        .on_press(|st: &mut crate::State| st.request_import_pick()),
                ),
        )
        .child(
            col()
                .key("imp-paper-note")
                .w_full()
                .padding(space::S5)
                .radius(radius::CARD)
                .fill(c(p.well))
                .child(
                    text(landing_note)
                        .font(status_style())
                        .color(c(p.text_faint)),
                ),
        );

    if let Some(status) = s.import_status.as_deref() {
        content = content.child(status_line("imp-status", status, p));
    }
    content
}

fn figma_body(s: &crate::State, p: Palette) -> El {
    let token_placeholder = if s.figma_has_token {
        "Saved in keychain (enter a new token to replace)"
    } else {
        "figd_..."
    };

    let mut token_head = row()
        .key("imp-fig-tok-h")
        .w_full()
        .center_y()
        .gap(space::S3)
        .child(
            text("Personal access token")
                .font(status_style())
                .color(c(p.text_dim))
                .grow(1.0),
        );
    if s.figma_has_token {
        token_head = token_head.child(
            row()
                .key("imp-fig-saved")
                .center_y()
                .gap(space::S2)
                .child(icon(&ui::icon::CONFIRM, 10.0).color(c(p.accept)))
                .child(
                    text("Stored in keychain")
                        .font(label_style())
                        .color(c(p.accept)),
                ),
        );
    }

    let mut token_actions = row()
        .key("imp-fig-tok-actions")
        .w_full()
        .center_y()
        .gap(space::S3)
        .child(
            button("imp-fig-save", "Save token", Emphasis::Secondary, p)
                .on_press(|st: &mut crate::State| st.save_figma_token()),
        );
    if s.figma_has_token {
        token_actions = token_actions.child(
            button("imp-fig-clear", "Clear", Emphasis::Ghost, p)
                .on_press(|st: &mut crate::State| st.clear_figma_token()),
        );
    }
    token_actions = token_actions.child(el().key("sp").grow(1.0)).child(
        row()
            .key("imp-fig-lock")
            .center_y()
            .gap(space::S2)
            .child(icon(&ui::icon::LOCK, 10.0).color(c(p.text_faint)))
            .child(
                text("Cleared from input after saving")
                    .font(status_style())
                    .color(c(p.text_faint)),
            ),
    );

    let mut content = col()
        .key("imp-figma")
        .w_full()
        .px(18.0)
        .py(18.0)
        .gap(14.0)
        .child(
            col()
                .key("imp-fig-url-g")
                .w_full()
                .gap(space::S3)
                .child(
                    text("File URL or key")
                        .font(status_style())
                        .color(c(p.text_dim)),
                )
                .child(field_shell(
                    "imp-fig-url-shell",
                    p,
                    input(&s.figma_url, "https://www.figma.com/design/...", p)
                        .key("imp-fig-url")
                        .label("Figma file URL or key")
                        .on_edit(|st: &mut crate::State| &mut st.figma_url)
                        .on_submit(|st: &mut crate::State, _tx| st.start_figma_import()),
                )),
        )
        .child(
            col()
                .key("imp-fig-tok-g")
                .w_full()
                .gap(space::S3)
                .child(token_head)
                .child(field_shell(
                    "imp-fig-tok-shell",
                    p,
                    input(&s.figma_token_input, token_placeholder, p)
                        .key("imp-fig-tok")
                        .label("Figma personal access token")
                        .on_edit(|st: &mut crate::State| &mut st.figma_token_input),
                ))
                .child(token_actions),
        )
        .child(
            row()
                .key("imp-fig-al")
                .w_full()
                .center_y()
                .gap(space::S4)
                .padding(space::S4)
                .radius(radius::CARD)
                .fill(c(p.well))
                .child(
                    col()
                        .key("imp-fig-al-copy")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(space::S1)
                        .child(
                            text("Convert absolute frames to auto layout")
                                .font(body_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text("Frames that pass layout checks become flexible stacks; others stay absolute and are noted in the report.")
                                .font(status_style())
                                .color(c(p.text_faint))
                                .wrap(),
                        ),
                )
                .child(
                    toggle(
                        "imp-fig-al-t",
                        s.figma_convert_auto_layout,
                        "Convert absolute frames to auto layout",
                        p,
                    )
                    .on_press(|st: &mut crate::State| st.toggle_figma_auto_layout()),
                ),
        );

    if let Some(status) = s.import_status.as_deref() {
        content = content.child(status_line("imp-status", status, p));
    }
    content
}

fn import_footer(s: &crate::State, p: Palette) -> El {
    let mut foot = row()
        .key("imp-foot")
        .w_full()
        .h(58.0)
        .center_y()
        .px(18.0)
        .gap(10.0)
        .child(el().key("sp").grow(1.0))
        .child(
            button("imp-cancel", "Cancel", Emphasis::Secondary, p)
                .on_press(|st: &mut crate::State| st.close_import()),
        );
    if s.import_tab == Tab::Figma {
        let label = if s.figma_busy {
            "Importing\u{2026}"
        } else {
            "Import"
        };
        let mut go = button("imp-go", label, Emphasis::Primary, p);
        if s.figma_busy {
            go = ui::chrome::unbuilt(go);
        } else {
            go = go.on_press(|st: &mut crate::State| st.start_figma_import());
        }
        foot = foot.child(go);
    }
    foot
}

/// The Import Report modal, or nothing while it is closed.
#[must_use]
pub(crate) fn report_overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.import_report_open {
        return None;
    }
    let json = s
        .import_report
        .as_ref()
        .map(import::serial::to_json)
        .or_else(|| importer::stored(s))?;
    let counts = &json["counts"];
    let mapped = counts["mapped"].as_u64().unwrap_or(0);
    let normalised = counts["normalised"].as_u64().unwrap_or(0);
    let preserved = counts["inert"].as_u64().unwrap_or(0);
    let dropped = counts["dropped"].as_u64().unwrap_or(0);
    let conflicts = json["tokenConflicts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let entries = json["entries"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let shown_count = json["count"].as_u64().unwrap_or(entries.len() as u64);
    let total_count = json["total"].as_u64().unwrap_or(entries.len() as u64);
    let headline_tone = importer::tone(counts, p);

    let mut tiles = row()
        .key("rep-tiles")
        .w_full()
        .gap(space::S4)
        .child(stat_tile("rep-mapped", "Mapped", mapped, p.accept, p))
        .child(stat_tile("rep-norm", "Normalised", normalised, p.text, p))
        .child(stat_tile(
            "rep-inert",
            "Preserved",
            preserved,
            p.text_dim,
            p,
        ))
        .child(stat_tile(
            "rep-drop",
            "Dropped",
            dropped,
            if dropped > 0 { p.caution } else { p.text_dim },
            p,
        ));
    if !conflicts.is_empty() {
        tiles = tiles.child(stat_tile(
            "rep-conflicts-n",
            "Conflicts",
            conflicts.len() as u64,
            p.caution,
            p,
        ));
    }

    let mut body = col()
        .key("rep-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(18.0)
        .py(18.0)
        .gap(14.0)
        .child(
            row()
                .key("rep-headline")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    el().key("rep-dot")
                        .size(7.0, 7.0)
                        .radius(radius::PILL)
                        .fill(headline_tone),
                )
                .child(
                    text(
                        json["headline"]
                            .as_str()
                            .unwrap_or("Import complete")
                            .to_owned(),
                    )
                    .font(ui_style())
                    .color(c(p.text)),
                ),
        )
        .child(tiles);

    if !conflicts.is_empty() {
        let mut list = col().key("rep-conflicts-list").w_full().gap(space::S2);
        for (idx, conflict) in conflicts.iter().enumerate() {
            let name = conflict["name"].as_str().unwrap_or("?");
            let ours = conflict["ours"].as_str().unwrap_or("?");
            let theirs = conflict["theirs"].as_str().unwrap_or("?");
            let arrived = conflict["arrivedAs"].as_str().unwrap_or("?");
            list = list.child(
                row()
                    .key(format!("rc-{idx}"))
                    .w_full()
                    .center_y()
                    .gap(space::S3)
                    .px(space::S4)
                    .py(space::S3)
                    .radius(radius::CONTROL)
                    .fill(c(p.well))
                    .child(
                        text(name.to_owned())
                            .font(micro_mono_style())
                            .color(c(p.text)),
                    )
                    .child(
                        text(format!("kept {ours} \u{b7} imported {theirs} as {arrived}"))
                            .font(status_style())
                            .color(c(p.text_dim))
                            .grow(1.0)
                            .clip_soft(0.0),
                    ),
            );
        }
        body = body.child(
            col()
                .key("rep-conflicts")
                .w_full()
                .gap(space::S3)
                .child(section_header("rep-ch", "TOKEN CONFLICTS", p))
                .child(list),
        );
    }

    let detail_toggle_label = if s.import_detail {
        "Hide detail"
    } else {
        "Show detail"
    };
    let count_caption = if shown_count < total_count {
        format!("{shown_count} of {total_count} entries (capped)")
    } else {
        format!("{shown_count} of {total_count}")
    };

    let mut detail_group = col()
        .key("rep-detail-g")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::S3)
        .child(
            row()
                .key("rep-detail-h")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    text("DETAIL")
                        .font(ui::control::caps_style())
                        .color(c(p.text_dim)),
                )
                .child(
                    text(count_caption)
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    button("rep-detail-toggle", detail_toggle_label, Emphasis::Ghost, p)
                        .on_press(|st: &mut crate::State| st.toggle_import_detail()),
                ),
        );

    if s.import_detail {
        let mut stack = col().key("rep-entries-stack").w_full().gap(space::S1);
        for (idx, entry) in entries.iter().enumerate() {
            let node = entry["node"].as_str().unwrap_or("?");
            let line = importer::detail_line(entry);
            let tint = match entry["disposition"].as_str() {
                Some("dropped") => p.caution,
                Some("inert") => p.text_dim,
                _ => p.text,
            };
            stack = stack.child(
                row()
                    .key(format!("re-{idx}"))
                    .w_full()
                    .center_y()
                    .gap(space::S4)
                    .px(space::S4)
                    .py(space::S2)
                    .radius(radius::CONTROL)
                    .fill(if idx % 2 == 0 { c(p.well) } else { ui::clear() })
                    .child(
                        text(node.to_owned())
                            .font(micro_mono_style())
                            .color(c(p.text_faint))
                            .w(88.0)
                            .clip_soft(0.0),
                    )
                    .child(
                        text(line)
                            .font(status_style())
                            .color(c(tint))
                            .grow(1.0)
                            .clip_soft(0.0),
                    ),
            );
        }
        detail_group = detail_group.child(
            col()
                .key("rep-entries-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(stack),
        );
    }

    body = body.child(detail_group);

    let card = col()
        .key("import-report-card")
        .w(640.0)
        .h(520.0)
        .radius(radius::MODAL)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        .on_press(|_st: &mut crate::State| {})
        .child(modal_header(
            "rep-head",
            "Import report",
            "rep-close",
            p,
            |st| st.close_import_report(),
        ))
        .child(rule("rep-r1", p))
        .child(body)
        .child(rule("rep-r2", p))
        .child(
            row()
                .key("rep-foot")
                .w_full()
                .h(58.0)
                .center_y()
                .px(18.0)
                .child(el().key("sp").grow(1.0))
                .child(
                    button("rep-done", "Done", Emphasis::Primary, p)
                        .on_press(|st: &mut crate::State| st.close_import_report()),
                ),
        );

    Some(
        col()
            .key("import-report-overlay")
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgba_u8(0, 0, 0, 153))
            .on_press(|st: &mut crate::State| st.close_import_report())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

fn stat_tile(
    key: &'static str,
    label: &'static str,
    value: u64,
    tone: ui::tokens::Color,
    p: Palette,
) -> El {
    col()
        .key(key)
        .grow(1.0)
        .gap(space::S1)
        .padding(space::S4)
        .radius(radius::CARD)
        .fill(c(p.well))
        .child(text(value.to_string()).font(heading_style()).color(c(tone)))
        .child(text(label).font(status_style()).color(c(p.text_faint)))
}

fn status_line(key: &'static str, message: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .px(space::S4)
        .py(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .child(
            text(message.to_owned())
                .font(status_style())
                .color(c(p.text_dim))
                .grow(1.0)
                .clip_soft(0.0),
        )
}

fn modal_header(
    key: &'static str,
    title: &'static str,
    close_key: &'static str,
    p: Palette,
    on_close: fn(&mut crate::State),
) -> El {
    row()
        .key(key)
        .w_full()
        .h(48.0)
        .center_y()
        .px(18.0)
        .child(text(title).font(heading_style()).color(c(p.text)).grow(1.0))
        .child(
            row()
                .key(close_key)
                .role("button")
                .label("Close")
                .focusable(true)
                .center()
                .size(24.0, 24.0)
                .radius(radius::CONTROL)
                .on_press(on_close)
                .child(icon(&ui::icon::CLOSE, 14.0).color(c(p.text_faint))),
        )
}

fn rule(key: &'static str, p: Palette) -> El {
    el().key(key).w_full().h(1.0).fill(c(p.line))
}
