//! D-37 — the Code tab: the live source of the selection.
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
    let Some(node) = s.doc.editor.selection().key() else {
        return vec![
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
    vec![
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
    ]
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
