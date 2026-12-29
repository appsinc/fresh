//! Search in file: D-28's results, in the rail.
//!
//! Replaces the Design panel's pages-and-layers while the field has a term,
//! which is the artboard's behaviour: the search *is* the panel, not a layer
//! over it. The groups are the artboard's three — LAYERS, COMPONENTS, TEXT —
//! each row carrying the matched part highlighted and a breadcrumb saying
//! where the node lives.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{body_style, micro_mono_style};
use ui::tokens::{Palette, radius, space};

use crate::search::Hit;

/// The rows below the search field.
#[must_use]
pub(crate) fn body(s: &crate::State, p: Palette) -> Vec<El> {
    let results = s.file_matches();
    let mut out = vec![scope_switch(s, p)];

    if !results.layers.is_empty() {
        out.push(group_header("sr-layers", "Layers", results.layers.len(), p));
        out.push(hit_list("sr-layer-list", &results.layers, p));
    }
    if !results.components.is_empty() {
        out.push(group_header(
            "sr-components",
            "Components",
            results.components.len(),
            p,
        ));
        let mut list = col().key("sr-cmp-list").w_full().px(space::S2);
        for (index, (name, variants)) in results.components.iter().enumerate() {
            let place = name.clone();
            list = list.child(
                col()
                    .key(format!("src{index}"))
                    .w_full()
                    .py(space::S2)
                    .pl(9.0)
                    .pr(space::S3)
                    .radius(radius::CONTROL)
                    .child(
                        row()
                            .key("n")
                            .w_full()
                            .center_y()
                            .gap(space::S3)
                            .child(rune::icon(&ui::icon::INSTANCE, 12.0).color(c(p.accent)))
                            .child(
                                text(name.clone())
                                    .font(body_style())
                                    .color(c(p.text))
                                    .grow(1.0),
                            ),
                    )
                    .child(
                        text(match variants {
                            0 | 1 => "This file".to_owned(),
                            n => format!("This file \u{00B7} {n} variants"),
                        })
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .ml(23.0),
                    )
                    .on_press(move |st: &mut crate::State| st.place_component(&place)),
            );
        }
        out.push(list);
    }
    if !results.text.is_empty() {
        out.push(group_header("sr-text", "Text", results.text.len(), p));
        out.push(hit_list("sr-text-list", &results.text, p));
    }

    // The footer: what was found, and what Enter does. D-28's own line.
    let total = results.layers.len() + results.text.len() + results.components.len();
    out.push(
        row()
            .key("sr-foot")
            .w_full()
            .center_y()
            .px(space::S3)
            .py(space::S3)
            .child(
                text(match (total, results.pages) {
                    (0, _) => "No results".to_owned(),
                    (n, 0 | 1) => format!("{n} results"),
                    (n, pages) => format!("{n} results in {pages} pages"),
                })
                .font(micro_mono_style())
                .color(c(p.text_faint))
                .grow(1.0),
            )
            .child(
                text("\u{21B5} to select".to_owned())
                    .font(micro_mono_style())
                    .color(c(p.text_faint)),
            ),
    );
    out
}

/// `All pages | This page`, under the field.
fn scope_switch(s: &crate::State, p: Palette) -> El {
    row().key("sr-scope").w_full().child(
        ui::chrome::rail_tab_strip(
            "sr-scope-tabs",
            vec![
                ui::chrome::rail_tab("All pages", s.find_all_pages, p)
                    .on_press(|st: &mut crate::State| st.find_all_pages = true),
                ui::chrome::rail_tab("This page", !s.find_all_pages, p)
                    .on_press(|st: &mut crate::State| st.find_all_pages = false),
            ],
            p,
        )
        .grow(1.0),
    )
}

fn group_header(key: &str, title: &str, count: usize, p: Palette) -> El {
    ui::chrome::section_row(
        key,
        title,
        None,
        None,
        Some(
            text(count.to_string())
                .font(micro_mono_style())
                .color(c(p.text_faint)),
        ),
        p,
    )
}

fn hit_list(key: &str, hits: &[Hit], p: Palette) -> El {
    let mut list = col().key(key).w_full().px(space::S2);
    for (index, hit) in hits.iter().enumerate() {
        let (node, page) = (hit.node, hit.page);
        list = list.child(
            col()
                .key(format!("{key}{index}"))
                .w_full()
                .py(space::S2)
                .pl(9.0)
                .pr(space::S3)
                .radius(radius::CONTROL)
                .child(
                    row()
                        .key("n")
                        .w_full()
                        .center_y()
                        .gap(space::S3)
                        .child(rune::icon(kind_glyph(hit.kind), 12.0).color(c(
                            if hit.kind == client::tree::Kind::Instance {
                                p.accent
                            } else {
                                p.text_faint
                            },
                        )))
                        .child(highlighted(&hit.label, hit.at, hit.len, p)),
                )
                .child(
                    text(hit.crumb.clone())
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .ml(23.0)
                        .clip_soft(0.0),
                )
                .on_press(move |st: &mut crate::State| st.choose_hit(node, page)),
        );
    }
    list
}

/// The label with the matched part in a lit chip, D-28's signature.
///
/// Three spans rather than styled text, because Rune's `text` is one style
/// per element — and three elements in a row read identically.
fn highlighted(label: &str, at: usize, len: usize, p: Palette) -> El {
    let before = label.get(..at).unwrap_or_default().to_owned();
    let matched = label.get(at..at + len).unwrap_or_default().to_owned();
    let after = label.get(at + len..).unwrap_or_default().to_owned();
    let mut out = row().key("hl").center_y().grow(1.0).clip_soft(0.0);
    if !before.is_empty() {
        out = out.child(text(before).font(body_style()).color(c(p.text)));
    }
    out = out.child(
        row()
            .key("m")
            .px(2.0)
            .radius(3.0)
            .fill(c(p.well))
            .child(text(matched).font(body_style()).color(c(p.text))),
    );
    if !after.is_empty() {
        out = out.child(text(after).font(body_style()).color(c(p.text)));
    }
    out
}

const fn kind_glyph(kind: client::tree::Kind) -> &'static rune::Icon {
    match kind {
        client::tree::Kind::Text => &ui::icon::TYPE,
        client::tree::Kind::Instance => &ui::icon::INSTANCE,
        client::tree::Kind::Frame => &ui::icon::FRAME,
    }
}
