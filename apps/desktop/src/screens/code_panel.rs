//! Code Mode right inspector panel: 6-target live code emitter (React+TW,
//! HTML+CSS, HTML+TW, SwiftUI, DTCG Tokens, WGSL), Box Model metrics card,
//! copyable monospace code preview, and HTML/CSS/Tailwind reverse importer.

use codegen::{BoxModelInfo, CodeOutput, CodeTarget};
use rune::{El, Tx, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{
    Emphasis, button, chip_style, field_shell, input, label_style, micro_mono_style, status_style,
    ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Maximum source lines rendered in the inspector preview before showing a count note.
const MAX_PREVIEW_LINES: usize = 60;

/// Render the Code Mode inspector panel for the active selection (or active page).
#[must_use]
pub(crate) fn view(s: &crate::State, p: Palette) -> El {
    let target = s.creative.code_target;
    let root = s.doc.editor.selection().key().or_else(|| s.active_page());
    let output = s.generated_code();
    let bm = root.map(|node| client::creative::box_model(&s.doc.editor, node));
    let node_name = root.map(|node| {
        s.doc
            .editor
            .document()
            .get(node, client::tree::NAME)
            .unwrap_or("Layer")
            .to_owned()
    });
    let solved = s
        .active_page()
        .and_then(|page| crate::document_scene::selected_size(&s.doc.editor, page, s.active()));
    let copied = s.copied.as_ref().is_some_and(|(which, _)| which == "code");

    let sections = vec![
        header(target, p),
        el().key("code-rule-top").w_full().h(1.0).fill(c(p.line)),
        prop_header("code-tgt-h", "Target", None, p),
        target_grid(target, p),
        el().key("code-rule-bm").w_full().h(1.0).fill(c(p.line)),
        prop_header("code-bm-h", "Box Model", None, p),
        box_model_card(node_name.as_deref(), bm.as_ref(), solved, p),
        el().key("code-rule-out").w_full().h(1.0).fill(c(p.line)),
        code_output_section(output.as_ref(), copied, p),
        el().key("code-rule-imp").w_full().h(1.0).fill(c(p.line)),
        html_import_section(s, p),
        el().key("code-foot-pad").w_full().h(space::S6),
    ];

    inspector(p, sections)
}

fn header(target: CodeTarget, p: Palette) -> El {
    row()
        .key("code-top")
        .w_full()
        .h(40.0)
        .center_y()
        .px(space::S5)
        .gap(space::S2)
        .child(text("Code").font(ui_style()).color(c(p.text)).grow(1.0))
        .child(
            row()
                .key("code-lang-badge")
                .center()
                .h(18.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line_strong))
                .child(
                    text(target.language().to_ascii_uppercase())
                        .font(chip_style())
                        .color(c(p.text_dim)),
                ),
        )
}

fn target_grid(active: CodeTarget, p: Palette) -> El {
    let targets: &[(CodeTarget, &str)] = &[
        (CodeTarget::ReactTailwind, "React+TW"),
        (CodeTarget::HtmlCss, "HTML+CSS"),
        (CodeTarget::HtmlTailwind, "HTML+TW"),
        (CodeTarget::SwiftUI, "SwiftUI"),
        (CodeTarget::TokensDtcg, "Tokens"),
        (CodeTarget::Wgsl, "WGSL"),
    ];
    let mut grid = col()
        .key("code-targets")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, chunk) in targets.chunks(3).enumerate() {
        let mut r = row()
            .key(format!("code-trow-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for &(target, short) in chunk {
            let on = target == active;
            r = r.child(
                row()
                    .key(format!("code-tgt-{short}"))
                    .role("button")
                    .label(target.label())
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(24.0)
                    .center()
                    .px(space::S2)
                    .radius(radius::CONTROL)
                    .fill(c(if on { p.raised } else { p.well }))
                    .border(1.0, c(if on { p.accent } else { p.line }))
                    .child(
                        text(short)
                            .font(label_style())
                            .color(c(if on { p.text } else { p.text_dim }))
                            .clip_soft(0.0),
                    )
                    .on_press(move |st: &mut crate::State| st.set_code_target(target)),
            );
        }
        grid = grid.child(r);
    }
    grid
}

fn box_model_card(
    name: Option<&str>,
    bm: Option<&BoxModelInfo>,
    solved: Option<(f32, f32)>,
    p: Palette,
) -> El {
    let Some(bm) = bm else {
        return col()
            .key("code-bm-empty")
            .w_full()
            .px(space::S5)
            .pb(space::S4)
            .child(
                text("Select a layer to inspect its box model.")
                    .font(status_style())
                    .color(c(p.text_faint)),
            );
    };

    let size_text = match (&bm.width, &bm.height, solved) {
        (Some(w), Some(h), _) => format!("{w} x {h}"),
        (_, _, Some((w, h))) => format!("{} x {}", w.round() as i64, h.round() as i64),
        (Some(w), None, None) => format!("{w} x auto"),
        (None, Some(h), None) => format!("auto x {h}"),
        (None, None, None) => "auto".to_owned(),
    };
    let display_text = match &bm.direction {
        Some(dir) => format!("{} ({dir})", bm.display),
        None if bm.display.is_empty() => "block".to_owned(),
        None => bm.display.clone(),
    };
    let pad_text = format!(
        "{} {} {} {}",
        bm.padding[0].round() as i64,
        bm.padding[1].round() as i64,
        bm.padding[2].round() as i64,
        bm.padding[3].round() as i64
    );
    let gap_text = bm
        .gap
        .map_or_else(|| "0".to_owned(), |g| format!("{}px", g.round() as i64));
    let rad_text = format!("{}px", bm.radius[0].round() as i64);
    let font_text = match (bm.font_size, bm.font_weight) {
        (Some(sz), Some(w)) => format!("{}px / {w}", sz.round() as i64),
        (Some(sz), None) => format!("{}px", sz.round() as i64),
        (None, Some(w)) => format!("weight {w}"),
        (None, None) => "inherit".to_owned(),
    };

    col()
        .key("code-bm-card-wrap")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .child(
            col()
                .key("code-bm-card")
                .w_full()
                .padding(space::S3)
                .gap(space::S2)
                .radius(radius::CARD)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(
                    row()
                        .key("code-bm-head")
                        .w_full()
                        .center_y()
                        .child(
                            text(name.unwrap_or("Layer").to_owned())
                                .font(label_style())
                                .color(c(p.text))
                                .grow(1.0)
                                .clip_soft(0.0),
                        )
                        .child(
                            text(size_text)
                                .font(micro_mono_style())
                                .color(c(p.text_dim)),
                        ),
                )
                .child(bm_row("bm-disp", "Display", &display_text, p))
                .child(bm_row("bm-pad", "Padding", &pad_text, p))
                .child(bm_row("bm-gap", "Gap", &gap_text, p))
                .child(bm_row("bm-rad", "Radius", &rad_text, p))
                .child(bm_row("bm-font", "Font", &font_text, p)),
        )
}

fn bm_row(key: &'static str, label: &'static str, value: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .child(
            text(label)
                .font(status_style())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(
            text(value.to_owned())
                .font(micro_mono_style())
                .color(c(p.text_dim))
                .clip_soft(0.0),
        )
}

fn code_output_section(output: Option<&CodeOutput>, copied: bool, p: Palette) -> El {
    let Some(output) = output else {
        return col()
            .key("code-empty")
            .w_full()
            .px(space::S5)
            .py(space::S4)
            .child(
                text("No node available to emit code.")
                    .font(status_style())
                    .color(c(p.text_faint)),
            );
    };

    let meta = if output.truncated {
        format!("{} lines (truncated)", output.line_count)
    } else {
        format!(
            "{} line{}",
            output.line_count,
            if output.line_count == 1 { "" } else { "s" }
        )
    };

    let lines: Vec<&str> = output.code.lines().collect();
    let mut code_box = col()
        .key("code-lines")
        .w_full()
        .padding(space::S3)
        .gap(2.0)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line));

    for (idx, line) in lines.iter().take(MAX_PREVIEW_LINES).enumerate() {
        code_box = code_box.child(
            row()
                .key(format!("cl-{idx}"))
                .w_full()
                .gap(space::S2)
                .child(
                    text(format!("{}", idx + 1))
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .w(18.0),
                )
                .child(
                    col()
                        .key(format!("cl-body-{idx}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text((*line).to_owned())
                                .font(micro_mono_style())
                                .color(c(p.text))
                                .w_full()
                                .wrap(),
                        ),
                ),
        );
    }
    if lines.len() > MAX_PREVIEW_LINES {
        code_box = code_box.child(
            text(format!("+ {} more lines", lines.len() - MAX_PREVIEW_LINES))
                .font(micro_mono_style())
                .color(c(p.text_faint))
                .key("cl-more"),
        );
    }

    col()
        .key("code-output")
        .w_full()
        .px(space::S5)
        .py(space::S4)
        .gap(space::S3)
        .child(
            row()
                .key("code-out-head")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    text(output.language.clone())
                        .font(chip_style())
                        .color(c(p.accent)),
                )
                .child(
                    text(meta)
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    button(
                        "code-copy",
                        if copied { "Copied" } else { "Copy" },
                        Emphasis::Secondary,
                        p,
                    )
                    .on_press(|st: &mut crate::State, tx: &mut Tx| st.copy_generated_code_tx(tx)),
                ),
        )
        .child(code_box)
}

fn html_import_section(s: &crate::State, p: Palette) -> El {
    let mut section = col()
        .key("code-import")
        .w_full()
        .min_w(0.0)
        .px(space::S5)
        .py(space::S4)
        .gap(space::S3)
        .child(
            button(
                "code-import-toggle",
                if s.creative.html_import_open {
                    "Hide HTML / CSS Import"
                } else {
                    "Import HTML / CSS"
                },
                Emphasis::Secondary,
                p,
            )
            .on_press(|st: &mut crate::State| {
                st.creative.html_import_open = !st.creative.html_import_open;
                st.edits += 1;
            }),
        );

    if s.creative.html_import_open {
        section = section
            .child(field_shell(
                "code-html-shell",
                p,
                input(
                    &s.creative.html_import_text,
                    "<div class=\"flex p-4\">Hello</div>",
                    p,
                )
                .key("code-html-input")
                .label("HTML or Tailwind snippet")
                .on_edit(|st: &mut crate::State| &mut st.creative.html_import_text),
            ))
            .child(
                button("code-html-insert", "Insert layers", Emphasis::Primary, p)
                    .on_press(|st: &mut crate::State| st.import_html_from_panel()),
            );
        if let Some(status) = &s.creative.html_import_status {
            section = section.child(
                col()
                    .key("code-html-status-wrap")
                    .w_full()
                    .min_w(0.0)
                    .child(
                        text(status.clone())
                            .font(status_style())
                            .color(c(p.text_dim))
                            .w_full()
                            .wrap(),
                    ),
            );
        }
    }
    section
}
