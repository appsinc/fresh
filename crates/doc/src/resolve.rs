//! Resolving a class list against the variants currently in force.
//!
//! `0036-variables-and-modes.md` is normative. `crates/doc` has always parsed
//! `dark:bg-ink` into a [`Class`] carrying a [`Variant`], and every consumer has
//! then ignored it — [`crate::layout::Layout::read`] skips variant-carrying
//! classes outright, which is right for a base layout and wrong for a document
//! being *viewed* in a mode.
//!
//! This is the step that was missing, and it is deliberately **not** a `dark`
//! flag. Breakpoints (D-35) and interaction states (D-36) are the next two items
//! in this track and are the same mechanism: `md:` and `hover:` are variants
//! exactly as `dark:` is. A boolean would be torn out within a fortnight and the
//! tearing out would touch every call site.

use alloc::vec::Vec;

use crate::class::{Class, ClassList, Variant, VariantKind};
use crate::conflict::merge;

/// The breakpoint a document is being viewed at (D-35).
///
/// **Ordered, because breakpoints are min-width.** Viewing at `Lg` puts `sm:`,
/// `md:` and `lg:` all in force, exactly as a 1024px viewport satisfies all
/// three media queries. The names are the subset's closed set
/// (`crate::class` accepts only these three), so the order can live here
/// rather than in the theme; the theme owns only the *pixel width* each one
/// means, which is the canvas's concern when it sizes a preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Breakpoint {
    /// No breakpoint in force: the base classes alone.
    #[default]
    Base,
    Sm,
    Md,
    Lg,
}

impl Breakpoint {
    /// The variant text's breakpoint, if it is one.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        match text {
            "sm" => Some(Self::Sm),
            "md" => Some(Self::Md),
            "lg" => Some(Self::Lg),
            _ => None,
        }
    }

    /// The breakpoint a viewport width falls into, at Tailwind's default
    /// min-widths (`sm` 640, `md` 768, `lg` 1024).
    ///
    /// In this product every frame is its own viewport, so the width here is
    /// the frame's. The theme's `--breakpoint-*` values are a *preview* size
    /// for the bar's chips, not an input to resolution: the subset accepts
    /// only these three names, and their thresholds are the subset's too.
    #[must_use]
    pub fn at_width(width: f32) -> Self {
        if width >= 1024.0 {
            Self::Lg
        } else if width >= 768.0 {
            Self::Md
        } else if width >= 640.0 {
            Self::Sm
        } else {
            Self::Base
        }
    }

    /// What the chip prints.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
        }
    }
}

/// The interaction state the canvas is previewing (D-36).
///
/// One at a time, which is the switcher's shape: a pointer can be over an
/// element while a different one holds focus, but a *preview* answers "what
/// does this state look like", and showing two at once answers neither.
/// `Focus` puts the whole focus family in force — `focus`, `focus-visible`
/// and `focus-within` — because a preview has no way to say how focus
/// arrived, and the switcher's artboard draws one Focus chip, not three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preview {
    #[default]
    Default,
    Hover,
    Focus,
    Pressed,
    Disabled,
}

impl Preview {
    /// What the chip prints.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Hover => "Hover",
            Self::Focus => "Focus",
            Self::Pressed => "Pressed",
            Self::Disabled => "Disabled",
        }
    }

    /// Whether one interaction variant is in force under this preview.
    #[must_use]
    pub fn allows(self, text: &str) -> bool {
        match self {
            Self::Default => false,
            Self::Hover => text == "hover",
            Self::Focus => matches!(text, "focus" | "focus-visible" | "focus-within"),
            Self::Pressed => text == "active",
            Self::Disabled => text == "disabled",
        }
    }
}

/// Which variants are currently in force.
///
/// Grows a field per variant kind as each one gains a control. Everything it
/// cannot yet evaluate is **inactive**, which is the honest answer rather than a
/// guess — see [`Active::allows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Active {
    /// The **document's** mode, never the editor's chrome
    /// (`0013-design-conventions.md`: artwork does not follow the app theme).
    pub dark: bool,
    /// The breakpoint the document is being viewed at (D-35).
    pub breakpoint: Breakpoint,
    /// The interaction state being previewed (D-36).
    pub state: Preview,
}

impl Active {
    /// The light mode, which is what a document is in when nothing says otherwise.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            dark: false,
            breakpoint: Breakpoint::Base,
            state: Preview::Default,
        }
    }

    #[must_use]
    pub const fn dark() -> Self {
        Self {
            dark: true,
            breakpoint: Breakpoint::Base,
            state: Preview::Default,
        }
    }

    /// Whether one variant is in force.
    ///
    /// **A variant we cannot evaluate does not apply.** The relational,
    /// structural and data kinds have no control yet, so they never win:
    /// the correct answer everywhere a guess would paint a canvas no
    /// pointer, sibling or attribute produces.
    #[must_use]
    pub fn allows(&self, variant: &Variant) -> bool {
        match variant.kind {
            VariantKind::Mode => self.dark,
            // Min-width: every breakpoint at or below the one in force applies.
            VariantKind::Breakpoint => {
                Breakpoint::of(&variant.text).is_some_and(|b| b <= self.breakpoint)
            }
            VariantKind::Interaction => self.state.allows(&variant.text),
            VariantKind::Relational | VariantKind::Structural | VariantKind::Data => false,
        }
    }
}

/// The classes that actually apply, with variant rules winning over base ones.
///
/// **Precedence is by variant count, not by document order.** In CSS,
/// `dark:bg-ink` beats `bg-page` because it is more specific, wherever it sits
/// in the class string. Sorting base classes first and variant-carrying classes
/// after means the existing `conflict::merge` produces CSS's answer without
/// knowing what a mode is — which is why no merge rule changed for this.
///
/// Inert classes are not here at all. We do not know what they set, so they can
/// neither apply nor be overridden (D-055), and a resolver that guessed would be
/// inventing the one thing D-055 exists to refuse.
#[must_use]
pub fn resolve(list: &ClassList, active: &Active) -> Vec<Class> {
    let mut base = Vec::new();
    let mut varied: Vec<&Class> = Vec::new();

    for class in list.accepted() {
        if class.variants.is_empty() {
            base.push(class.clone());
        } else if class.variants.iter().all(|v| active.allows(v)) {
            varied.push(class);
        }
    }

    // More variants is more specific, so it goes later and therefore wins.
    // Among equals, the higher breakpoint wins: Tailwind orders its
    // stylesheet ascending by breakpoint, so at `lg` a `md:bg-x` beats a
    // `sm:bg-y` wherever the author wrote them. `sort_by_key` is stable, so
    // classes equal on both counts keep the order the author wrote — which
    // is also what CSS does with them.
    varied.sort_by_key(|class| {
        let widest = class
            .variants
            .iter()
            .filter_map(|v| Breakpoint::of(&v.text))
            .max()
            .unwrap_or(Breakpoint::Base);
        (class.variants.len(), widest)
    });

    // **The variants come off.** `conflict::merge` deliberately never merges a
    // variant class with a base one — `dark:bg-ink` and `bg-page` are different
    // rules in a stylesheet and overriding one with the other would be wrong
    // *as an edit*. But this is not an edit: resolution answers "what applies
    // right now", and a `dark:bg-ink` that applies simply **is** `bg-ink`.
    //
    // Stripping here rather than relaxing the merge rule is what keeps both
    // true at once, and it is why no merge rule changed for this feature.
    // Folded one at a time, because `merge` resolves conflicts between its
    // two arguments and not *within* the second: handed `sm:bg-a` and
    // `md:bg-b` together it would keep both, and the canvas would paint
    // whichever the renderer drew last. Folding keeps the sorted order the
    // specificity rule above established — each stripped class overrides
    // everything less specific that came before it.
    let mut out = base;
    for class in varied {
        let mut plain = class.clone();
        plain.variants.clear();
        out = merge(&out, &[plain]);
    }
    out
}

/// [`resolve`], as a `ClassList` — for callers that want to read a layout or a
/// fill out of it without rebuilding one.
///
/// The inert classes come along, because they are document state that survives
/// every transformation (D-055), not a product of resolution.
#[must_use]
pub fn resolved_list(list: &ClassList, active: &Active) -> ClassList {
    ClassList::from_parts(resolve(list, active), list.inert().to_vec())
}
