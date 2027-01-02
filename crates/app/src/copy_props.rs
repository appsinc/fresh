//! Copy and paste properties: Figma's property clipboard, on ⌥⌘C / ⌥⌘V.
//!
//! **What travels, exactly** (Figma's split, 0046): the *appearance* of a
//! node and never its geometry.
//!
//! - **Paint**: `bg-*` (gradients `from-`/`via-`/`to-` and `bg-blend-*`
//!   included, image fills and their `object-*` fit and `bg-repeat`/
//!   `bg-cover`/`bg-contain`/`bg-center` adjuncts too), the stroke
//!   (`border`, `border-*`: colour, width, style and sides), corner radii
//!   (`rounded-*`), `opacity-*` and `mix-blend-*`.
//! - **Effects**: `shadow*`, `inset-shadow*`, `blur*`, `backdrop-blur*`.
//! - **Typography**: `font-*`, `text-*` (size, colour and alignment share
//!   the stem), `leading-*`, `tracking-*`, `indent-*`, `list-*`,
//!   `truncate`/`line-clamp-*`, `whitespace-*`, `decoration-*`, `italic`,
//!   the underline set, the case set and the figure keywords.
//!
//! **What stays**: layout and position. `flex*`, `gap-*`, padding and
//! margin, `w-`/`h-`/`min-`/`max-`, insets and `absolute`, `order-`,
//! `self-`, `items-`/`justify-`, `overflow-*`, `z-*`, `rotate-*` and the
//! flip scales. Pasting a card's look onto a row must not also teleport or
//! resize the row.
//!
//! A variant prefix rides with its class: `dark:bg-ink` copies whole, so
//! the pasted look is the whole look, both modes. Paste replaces the target
//! family wholesale: every copyable class on the target goes, then the
//! copied set lands, through the batch seam, so one undo restores every
//! node together.

use crate::State;

/// Whether one class (its variant prefixes already stripped) is part of the
/// property clipboard.
fn copyable(base: &str) -> bool {
    const EXACT: &[&str] = &[
        "border",
        "shadow",
        "inset-shadow",
        "blur",
        "backdrop-blur",
        "truncate",
        "italic",
        "underline",
        "overline",
        "line-through",
        "no-underline",
        "uppercase",
        "lowercase",
        "capitalize",
        "normal-case",
        "tabular-nums",
        "proportional-nums",
        "lining-nums",
        "oldstyle-nums",
        "bg-repeat",
        "bg-no-repeat",
        "bg-cover",
        "bg-contain",
        "bg-center",
    ];
    const PREFIXES: &[&str] = &[
        "bg-",
        "from-",
        "via-",
        "to-",
        "border-",
        "rounded-",
        "opacity-",
        "mix-blend-",
        "shadow-",
        "inset-shadow-",
        "blur-",
        "backdrop-blur-",
        "font-",
        "text-",
        "leading-",
        "tracking-",
        "indent-",
        "list-",
        "line-clamp-",
        "whitespace-",
        "decoration-",
        "object-",
    ];
    EXACT.contains(&base) || PREFIXES.iter().any(|prefix| base.starts_with(prefix))
}

/// The class minus any variant prefixes: `dark:hover:bg-ink` reads as
/// `bg-ink` for classification, while the whole spelling travels.
fn base(class: &str) -> &str {
    class.rsplit(':').next().unwrap_or(class)
}

impl State {
    /// ⌥⌘C: remember the key object's copyable classes.
    ///
    /// The raw class string's spelling, variants included, so what lands on
    /// paste is exactly what the source carried. Copying with nothing
    /// selected changes nothing: an empty clipboard somebody did not ask
    /// for would turn the next paste into a strip.
    pub(crate) fn copy_properties(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let class = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        self.copied_props = Some(
            class
                .split_whitespace()
                .filter(|token| copyable(base(token)))
                .map(ToOwned::to_owned)
                .collect(),
        );
    }

    /// ⌥⌘V: the copied look onto every selected node, one undo step.
    ///
    /// Replacement, not merge: every copyable class on the target goes
    /// first, because pasting a look onto a node that keeps half its old
    /// shadow is a look nobody copied. Layout and position survive
    /// untouched; the module doc names the exact split.
    pub(crate) fn paste_properties(&mut self) {
        let Some(copied) = self.copied_props.clone() else {
            return;
        };
        self.set_class_on_selection(|editor, node, _| {
            let current = editor
                .document()
                .get(node, client::layout::CLASS)
                .unwrap_or_default();
            let mut kept: Vec<String> = current
                .split_whitespace()
                .filter(|token| !copyable(base(token)))
                .map(ToOwned::to_owned)
                .collect();
            kept.extend(copied.iter().cloned());
            Some(kept.join(" "))
        });
    }
}

#[cfg(test)]
mod tests {
    /// The split, pinned: paint, effects and typography travel; layout and
    /// position stay.
    #[test]
    fn the_property_clipboard_keeps_figmas_split() {
        for class in [
            "bg-accent",
            "dark:bg-ink",
            "from-[#FF0000]",
            "border",
            "border-ink",
            "border-dashed",
            "rounded-lg",
            "rounded-tl-[4px]",
            "opacity-50",
            "mix-blend-multiply",
            "shadow-md",
            "inset-shadow-sm",
            "blur-md",
            "backdrop-blur-[2px]",
            "font-semibold",
            "text-2xl",
            "text-ink",
            "leading-[20px]",
            "tracking-tight",
            "truncate",
            "line-clamp-2",
            "italic",
            "uppercase",
            "tabular-nums",
            "object-cover",
        ] {
            assert!(super::copyable(super::base(class)), "{class} travels");
        }
        for class in [
            "flex",
            "flex-col",
            "gap-4",
            "p-6",
            "pt-2",
            "w-[320px]",
            "h-full",
            "min-w-[120px]",
            "absolute",
            "left-[24px]",
            "top-0",
            "order-2",
            "self-center",
            "items-start",
            "justify-between",
            "overflow-hidden",
            "z-10",
            "rotate-45",
            "-scale-x-100",
            "grow",
        ] {
            assert!(!super::copyable(super::base(class)), "{class} stays");
        }
    }
}
