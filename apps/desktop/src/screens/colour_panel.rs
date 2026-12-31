//! D-32's Selection colours: every colour the selection uses, listed once,
//! replaceable everywhere in one step.
//!
//! The list and the rewrite share one model (`client::selection_colours`),
//! so the count a pill shows is the count a replace touches, by
//! construction rather than by two walks agreeing.

use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

use client::Editor;

/// The section, or `None` when it has nothing to say: a selection whose
/// subtree uses at most one colour needs no cross-replace, and an empty
/// list would be a header over nothing.
pub(super) fn selection_colours_group(
    p: Palette,
    editor: &Editor,
    colour_row: Option<usize>,
) -> Option<(El, El)> {
    let roots: Vec<crdt::NodeId> = editor.selection().nodes().to_vec();
    if roots.is_empty() {
        return None;
    }
    let theme = crate::document::theme(editor);
    let colours = client::selection_colours::collect(editor, &roots, &theme);
    if colours.len() < 2 && roots.len() < 2 {
        return None;
    }

    let header = row()
        .key("sc-h")
        .w_full()
        .h(26.0)
        .center_y()
        .pl(10.0)
        .pr(space::S4)
        .child(
            text("Selection colours")
                .font(ui::control::body_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            text(format!(
                "{} colour{}",
                colours.len(),
                if colours.len() == 1 { "" } else { "s" }
            ))
            .font(ui::control::mono_label_style())
            .color(c(p.text_faint)),
        );

    let untokenised = colours.iter().filter(|u| u.colour.token.is_none()).count();
    let mut rows: Vec<El> = Vec::new();
    for (index, use_) in colours.iter().enumerate() {
        rows.push(colour_row_el(p, index, use_, colour_row == Some(index)));
    }
    if let Some(index) = colour_row
        && let Some(chosen) = colours.get(index)
    {
        {
            rows.push(replace_row(p, editor, index, chosen));
            let total = chosen.count;
            rows.push(
                text(format!(
                    "Replacing updates all {total} use{} across the {} selected layer{}.{}",
                    if total == 1 { "" } else { "s" },
                    roots.len(),
                    if roots.len() == 1 { "" } else { "s" },
                    if untokenised > 0 {
                        format!(
                            " {untokenised} colour{} in this selection {} not bound to a theme token.",
                            if untokenised == 1 { "" } else { "s" },
                            if untokenised == 1 { "is" } else { "are" },
                        )
                    } else {
                        String::new()
                    },
                ))
                .font(ui::control::label_style())
                .color(c(p.text_faint))
                .wrap(),
            );
        }
    }

    Some((
        header,
        col()
            .key("sc-body")
            .w_full()
            .gap(space::S2)
            .px(10.0)
            .pb(10.0)
            .children(rows),
    ))
}

/// One colour row: swatch, hex, token name or "untokenised", usage pill.
fn colour_row_el(
    p: Palette,
    index: usize,
    use_: &client::selection_colours::ColourUse,
    selected: bool,
) -> El {
    let (r, g, b, _) = parse_hex(&use_.colour.value);
    let label = use_
        .colour
        .token
        .clone()
        .unwrap_or_else(|| "untokenised".to_owned());
    let hex = use_
        .colour
        .value
        .trim_start_matches('#')
        .to_ascii_uppercase();
    let mut item = row()
        .key(format!("sc-{index}"))
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .radius(ui::tokens::radius::CONTROL)
        .child(
            el().key("sw")
                .size(16.0, 16.0)
                .radius(3.0)
                .fill(rune::Color::srgba_u8(r, g, b, 255))
                .border(1.0, c(p.line)),
        )
        .child(
            text(format!("#{hex}"))
                .font(ui::control::mono_label_style())
                .color(c(p.text)),
        )
        .child(
            text(label)
                .font(ui::control::label_style())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(
            row()
                .key("pill")
                .center()
                .h(16.0)
                .px(space::S3)
                .radius(ui::tokens::radius::PILL)
                .fill(c(p.well))
                .child(
                    text(format!("{}", use_.count))
                        .font(ui::control::mono_label_style())
                        .color(c(p.text_dim)),
                ),
        )
        .on_press(move |st: &mut crate::State| {
            // Press again to put the replace row away.
            st.colour_row = if st.colour_row == Some(index) {
                None
            } else {
                Some(index)
            };
        });
    if selected {
        item = item.fill(c(p.well));
    }
    item
}

/// The "Replace with" control: a token picker over the document's colours.
fn replace_row(
    p: Palette,
    editor: &Editor,
    index: usize,
    chosen: &client::selection_colours::ColourUse,
) -> El {
    let theme = crate::document::theme(editor);
    let names: Vec<String> = theme
        .names(doc::theme::Namespace::Color)
        .iter()
        .map(ToString::to_string)
        .collect();
    let current = chosen.colour.token.clone().unwrap_or_default();
    let (sr, sg, sb, _) = parse_hex(&chosen.colour.value);
    row()
        .key("sc-replace")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .child(
            text("Replace with")
                .font(ui::control::label_style())
                .color(c(p.text_faint)),
        )
        .child(
            row()
                .key("sc-pick")
                .grow(1.0)
                .h(24.0)
                .center_y()
                .px(space::S3)
                .gap(space::S3)
                .radius(ui::tokens::radius::CONTROL)
                .fill(c(p.well))
                .child(
                    el().key("rsw")
                        .size(14.0, 14.0)
                        .radius(3.0)
                        .fill(rune::Color::srgba_u8(sr, sg, sb, 255))
                        .border(1.0, c(p.line)),
                )
                .child(
                    text(if current.is_empty() {
                        "Choose a token".to_owned()
                    } else {
                        current.clone()
                    })
                    .font(ui::control::body_style())
                    .color(c(p.text))
                    .grow(1.0),
                )
                .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
                .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
                    let menu = rune::PopupMenu::picker(
                        names.iter().map(|n| (n.as_str(), n.as_str())),
                        &current,
                    );
                    tx.popup_menu(menu, "sc-pick", move |st: &mut crate::State, picked, _| {
                        if let Some(token) = picked {
                            st.replace_selection_colour(index, token);
                        }
                    });
                }),
        )
}

/// `#RRGGBB` or `#RRGGBBAA` to bytes; anything else renders as mid grey
/// rather than panicking over a malformed arbitrary value.
fn parse_hex(value: &str) -> (u8, u8, u8, u8) {
    let v = value.trim_start_matches('#');
    let byte = |at: usize| u8::from_str_radix(v.get(at..at + 2).unwrap_or("80"), 16).unwrap_or(128);
    if v.len() >= 6 {
        (
            byte(0),
            byte(2),
            byte(4),
            if v.len() >= 8 { byte(6) } else { 255 },
        )
    } else {
        (128, 128, 128, 255)
    }
}
