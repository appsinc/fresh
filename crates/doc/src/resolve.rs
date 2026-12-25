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
}

impl Active {
    /// The light mode, which is what a document is in when nothing says otherwise.
    #[must_use]
    pub const fn light() -> Self {
        Self { dark: false }
    }

    #[must_use]
    pub const fn dark() -> Self {
        Self { dark: true }
    }

    /// Whether one variant is in force.
    ///
    /// **A variant we cannot evaluate does not apply.** With no breakpoint
    /// modelled, `md:bg-x` simply does not win — the correct answer at the base
    /// width and the wrong one at `lg`. That is a gap for D-35 to close, not a
    /// reason to guess now, and a wrong guess here would paint a canvas that no
    /// viewport produces.
    #[must_use]
    pub const fn allows(&self, variant: &Variant) -> bool {
        match variant.kind {
            VariantKind::Mode => self.dark,
            VariantKind::Breakpoint
            | VariantKind::Relational
            | VariantKind::Structural
            | VariantKind::Data
            | VariantKind::Interaction => false,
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
    // `sort_by_key` is stable, so two classes of equal specificity keep the
    // order the author wrote — which is also what CSS does with them.
    varied.sort_by_key(|class| class.variants.len());

    // **The variants come off.** `conflict::merge` deliberately never merges a
    // variant class with a base one — `dark:bg-ink` and `bg-page` are different
    // rules in a stylesheet and overriding one with the other would be wrong
    // *as an edit*. But this is not an edit: resolution answers "what applies
    // right now", and a `dark:bg-ink` that applies simply **is** `bg-ink`.
    //
    // Stripping here rather than relaxing the merge rule is what keeps both
    // true at once, and it is why no merge rule changed for this feature.
    let over: Vec<Class> = varied
        .into_iter()
        .map(|class| {
            let mut plain = class.clone();
            plain.variants.clear();
            plain
        })
        .collect();
    merge(&base, &over)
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
