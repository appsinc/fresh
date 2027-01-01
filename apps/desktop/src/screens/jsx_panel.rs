//! D-37: the Code tab: the live source of the selection.
//!
//! The thing no other tool has, because in this product the file *is* JSX:
//! what this panel shows is `doc::jsx::print`'s own output for the selected
//! subtree, byte-for-byte what a commit would write, not a paraphrase. The
//! artboard's shape: a breadcrumb, the file the frame serialises into, the
//! numbered source, and a footer whose Copy is the real action.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{micro_mono_style, mono_label_style};
use ui::tokens::{Palette, radius, space};

/// How many lines the panel shows before deferring to the copy button.
///
/// A deep subtree is better served by Copy than by an inspector column of
/// code; the cap is said out loud in the last line rather than silently
/// truncating, the same rule the MCP surface holds itself to.
const SHOWN: usize = 40;

/// The Code tab's sections, or nothing while no node is selected.
#[must_use]
pub(crate) fn code_mode(s: &crate::State, p: Palette) -> Vec<El> {
    let report = crate::importer::stored(s);
    let Some(node) = s.doc.editor.selection().key() else {
        let mut sections = vec![
            row()
                .key("jsx-none")
                .w_full()
                .px(space::S5)
                .py(space::S4)
                .child(
                    text("Select something to read its source.")
                        .font(ui::control::status_style())
                        .color(c(p.text_faint)),
                ),
        ];
        if let Some(report) = report.as_ref() {
            sections.push(import_report_section(s, report, p));
        }
        return sections;
    };
    let source = client::component::jsx_of(&s.doc.editor, node);
    let file = s.file.as_ref().map_or("Untitled", |f| f.name.as_str());

    let mut code = col().key("jsx-code").w_full().px(space::S5).gap(2.0);
    let lines: Vec<&str> = source.lines().collect();
    for (index, line) in lines.iter().take(SHOWN).enumerate() {
        code = code.child(
            row()
                .key(format!("j{index}"))
                .w_full()
                .gap(space::S4)
                .child(
                    text(format!("{}", index + 1))
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .w(16.0),
                )
                .child(
                    text((*line).to_owned())
                        .font(mono_label_style())
                        .color(c(shade(line, p)))
                        .grow(1.0)
                        .clip_soft(0.0),
                ),
        );
    }
    if lines.len() > SHOWN {
        code = code.child(
            text(format!("\u{2026} {} more lines", lines.len() - SHOWN))
                .font(mono_label_style())
                .color(c(p.text_faint))
                .key("j-more"),
        );
    }

    let done = s.copied.as_ref().is_some_and(|(which, _)| which == "jsx");
    let mut sections = vec![
        breadcrumb(s, node, p),
        path_row(file, p),
        code,
        // The dot is a statement, not decoration: this source is the node
        // lit on the canvas, and it re-prints as the canvas changes.
        row()
            .key("jsx-live")
            .w_full()
            .px(space::S5)
            .pt(space::S4)
            .gap(space::S3)
            .center_y()
            .child(
                el().key("dot")
                    .size(6.0, 6.0)
                    .radius(radius::PILL)
                    .fill(c(ui::tokens::fixed::SELECT)),
            )
            .child(
                text("Selected on canvas")
                    .font(ui::control::status_style())
                    .color(c(p.text_faint)),
            ),
        el().key("jsx-gap")
            .w_full()
            .h(1.0)
            .mt(space::S4)
            .fill(c(p.line)),
        footer(done, p),
    ];
    if let Some(report) = report.as_ref() {
        sections.push(import_report_section(s, report, p));
    }
    sections
}

/// Compact persisted import report rendered at the foot of the Code tab.
fn import_report_section(s: &crate::State, report: &serde_json::Value, p: Palette) -> El {
    let counts = &report["counts"];
    let conflicts = report["tokenConflicts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let entries = report["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let shown = report["count"].as_u64().unwrap_or(entries.len() as u64);
    let total = report["total"].as_u64().unwrap_or(entries.len() as u64);
    let tone = crate::importer::tone(counts, p);

    let mut section = col()
        .key("jsx-import-report")
        .w_full()
        .px(space::S5)
        .py(space::S4)
        .gap(space::S3)
        .child(el().key("jir-rule").w_full().h(1.0).fill(c(p.line)))
        .child(
            row()
                .key("jir-head")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    el().key("jir-dot")
                        .size(6.0, 6.0)
                        .radius(radius::PILL)
                        .fill(tone),
                )
                .child(
                    text("Import report")
                        .font(ui::control::tab_label_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(if s.import_detail { "Hide" } else { "Details" })
                        .font(ui::control::label_style())
                        .color(c(p.text_dim))
                        .on_press(|st: &mut crate::State| st.toggle_import_detail()),
                ),
        )
        .child(
            text(
                report["headline"]
                    .as_str()
                    .unwrap_or("Import complete")
                    .to_owned(),
            )
            .font(ui::control::status_style())
            .color(c(p.text_dim))
            .w_full()
            .wrap(),
        );

    if !conflicts.is_empty() {
        let mut c_col = col().key("jir-conflicts").w_full().min_w(0.0).gap(2.0);
        for (idx, conflict) in conflicts.iter().take(4).enumerate() {
            let name = conflict["name"].as_str().unwrap_or("?");
            let arrived = conflict["arrivedAs"].as_str().unwrap_or("?");
            c_col = c_col.child(
                text(format!("Token conflict: {name} \u{2192} {arrived}"))
                    .font(micro_mono_style())
                    .color(c(p.caution))
                    .key(format!("jirc-{idx}"))
                    .w_full()
                    .wrap(),
            );
        }
        section = section.child(c_col);
    }

    if s.import_detail {
        let mut details = col().key("jir-details").w_full().min_w(0.0).gap(2.0).child(
            text(format!("{shown} of {total} entries"))
                .font(micro_mono_style())
                .color(c(p.text_faint)),
        );
        for (idx, entry) in entries.iter().take(24).enumerate() {
            details = details.child(
                text(crate::importer::detail_line(entry))
                    .font(micro_mono_style())
                    .color(c(p.text_dim))
                    .key(format!("jird-{idx}"))
                    .w_full()
                    .wrap(),
            );
        }
        if entries.len() > 24 {
            details = details.child(
                text(format!(
                    "\u{2026} {} more in report dialog",
                    entries.len() - 24
                ))
                .font(micro_mono_style())
                .color(c(p.text_faint))
                .key("jird-more"),
            );
        }
        section = section.child(details);
    }
    section
}

/// Where the selection lives: page / parents / node, the artboard's trail.
fn breadcrumb(s: &crate::State, node: crdt::NodeId, p: Palette) -> El {
    let mut names: Vec<String> = Vec::new();
    let mut at = Some(node);
    while let Some(current) = at {
        let name = s
            .doc
            .editor
            .document()
            .get(current, client::tree::NAME)
            .unwrap_or_default();
        if !name.is_empty() && !name.starts_with('#') {
            names.push(name.to_owned());
        }
        at = s
            .doc
            .editor
            .document()
            .placement(current)
            .map(|(parent, _)| parent)
            .filter(|parent| *parent != client::ROOT);
    }
    names.reverse();
    row()
        .key("jsx-crumb")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .child(
            text(names.join(" / "))
                .font(ui::control::status_style())
                .color(c(p.text_faint))
                .clip_soft(0.0),
        )
}

/// The file this frame serialises into, with the copy that proves it.
fn path_row(file: &str, p: Palette) -> El {
    row()
        .key("jsx-path")
        .w_full()
        .mx(space::S5)
        .mb(space::S4)
        .h(26.0)
        .center_y()
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .child(
            text(format!("frames/{file}.jsx"))
                .font(micro_mono_style())
                .color(c(p.text_dim))
                .grow(1.0)
                .clip_soft(0.0),
        )
        .child(icon(&ui::icon::COPY, 11.0).color(c(p.text_faint)))
}

/// The footer: the format, the copy, and the editor hand-off to come.
fn footer(done: bool, p: Palette) -> El {
    row()
        .key("jsx-foot")
        .w_full()
        .px(space::S5)
        .py(space::S4)
        .gap(space::S4)
        .center_y()
        // One format exists, so the dropdown is drawn dimmed rather than
        // offering a choice with one answer.
        .child(ui::chrome::unbuilt(
            row()
                .key("jsx-fmt")
                .h(26.0)
                .center_y()
                .pl(space::S4)
                .pr(space::S3)
                .gap(space::S3)
                .radius(radius::CONTROL)
                .border(1.0, c(p.line_strong))
                .child(
                    text("JSX")
                        .font(ui::control::body_style())
                        .color(c(p.text_dim)),
                )
                .child(icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint))),
        ))
        .child(el().key("sp").grow(1.0))
        .child(
            ui::control::button(
                "jsx-copy",
                if done { "Copied" } else { "Copy" },
                ui::control::Emphasis::Secondary,
                p,
            )
            .on_press(move |st: &mut crate::State, tx: &mut Tx| st.copy_jsx(tx)),
        )
        // "Open in editor" needs a checkout to open into; dimmed until the
        // repo link exists.
        .child(ui::chrome::unbuilt(ui::control::button(
            "jsx-open",
            "Open in editor",
            ui::control::Emphasis::Primary,
            p,
        )))
}

/// The artboard's colouring, by what a line is.
///
/// Four shades, decided by shape rather than by a grammar: the root tag
/// lines in accent, attribute lines dimmed, pure text content in the accept
/// green, and everything else in the body colour. A real highlighter is a
/// tokenizer this panel does not need — the point is scannability, and four
/// shades carry it.
fn shade(line: &str, p: Palette) -> ui::tokens::Color {
    let trimmed = line.trim_start();
    let depth = line.len() - trimmed.len();
    if depth == 0 && (trimmed.starts_with('<') || trimmed.starts_with('>')) {
        return p.accent;
    }
    if !trimmed.contains('<') {
        if trimmed.contains('=') || trimmed == ">" || trimmed == "/>" {
            return p.text_dim;
        }
        return p.accept;
    }
    p.text
}
