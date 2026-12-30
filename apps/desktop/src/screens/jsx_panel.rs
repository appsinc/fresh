//! D-37 — the JSX panel: the live source of the selection.
//!
//! The thing no other tool has, because in this product the file *is* JSX:
//! what this panel shows is `doc::jsx::print`'s own output for the selected
//! subtree, byte-for-byte what a commit would write, not a paraphrase.

use rune::{El, Tx, col, text};
use ui::c;
use ui::control::{Emphasis, button, mono_label_style};
use ui::tokens::{Palette, space};

/// How many lines the panel shows before deferring to the copy button.
///
/// A deep subtree is better served by "Copy as JSX" than by an inspector
/// column of code; the cap is said out loud in the last line rather than
/// silently truncating, the same rule the MCP surface holds itself to.
const SHOWN: usize = 40;

/// The section's rows: a header, the source, the copy button.
#[must_use]
pub(crate) fn section(s: &crate::State, p: Palette) -> Vec<El> {
    let Some(node) = s.doc.editor.selection().key() else {
        return Vec::new();
    };
    let source = client::component::jsx_of(&s.doc.editor, node);

    let mut code = col().key("jsx-code").w_full().px(space::S5).gap(2.0);
    let lines: Vec<&str> = source.lines().collect();
    for (index, line) in lines.iter().take(SHOWN).enumerate() {
        code = code.child(
            text((*line).to_owned())
                .font(mono_label_style())
                .color(c(shade(line, p)))
                .key(format!("j{index}")),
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

    // The same press-is-the-confirmation pattern the agent panel uses: the
    // button itself says "Copied" instead of making the eye hunt a toast.
    let done = s.copied.as_ref().is_some_and(|(which, _)| which == "jsx");
    let copy = button(
        "jsx-copy",
        if done { "Copied" } else { "Copy as JSX" },
        Emphasis::Secondary,
        p,
    )
    .on_press(move |st: &mut crate::State, tx: &mut Tx| {
        if let Some(node) = st.doc.editor.selection().key() {
            tx.copy(client::component::jsx_of(&st.doc.editor, node));
            st.copied = Some(("jsx".to_owned(), st.clock));
        }
    });

    vec![
        ui::chrome::prop_header("jsx-h", "JSX", None, p),
        code,
        col()
            .key("jsx-cp")
            .w_full()
            .px(space::S5)
            .py(space::S4)
            .child(copy),
    ]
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
