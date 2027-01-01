//! The utility table and the value rules.
//!
//! This is `0004-tailwind-subset.md` as data. The spec is normative; where the two
//! disagree the spec is right and this file is a bug.
//!
//! Two tables, because Tailwind has two shapes of utility: bare keywords with no
//! value (`flex`, `absolute`) and stems that take one (`p-4`, `bg-accent`).

use alloc::string::{String, ToString};

use crate::bare::BARE;
use crate::stems::STEMS;
use crate::theme::Namespace;

/// Which inspector section owns a utility — and therefore its position in a
/// canonical `className`. The order of this enum *is* the serialisation order
/// (`0004-tailwind-subset.md`, "Canonical serialisation").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Position,
    Sizing,
    AutoLayout,
    Grid,
    Fill,
    Stroke,
    Effects,
    Typography,
    Overflow,
    Appearance,
    Transition,
}

/// What a stem accepts after its dash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSpec {
    /// A `--ns-*` token, a numeric scale step, an arbitrary length, or a keyword.
    Length {
        ns: Namespace,
        keywords: &'static [&'static str],
    },
    /// A `--ns-*` colour, an arbitrary colour, or a keyword.
    Color {
        ns: Namespace,
        keywords: &'static [&'static str],
    },
    /// A gradient stop: a `--ns-*` colour, an arbitrary colour, a keyword,
    /// **or an integer percentage position** (`from-10%`), which is Tailwind
    /// v4's `from-<percentage>` form. One stem, two properties, exactly like
    /// `text-`; `conflict` tells them apart by the trailing `%`.
    GradientStop {
        ns: Namespace,
        keywords: &'static [&'static str],
    },
    /// A bounded integer, or a keyword.
    Int {
        max: u16,
        keywords: &'static [&'static str],
    },
    /// One of a closed keyword set.
    Enum(&'static [&'static str]),
    /// `max-w-` is two namespaces wearing one stem: a `--container-*` name
    /// (`max-w-md`) or a spacing value (`max-w-4`), exactly as the subset
    /// spec's sizing table says. The container names win the lookup because
    /// they are the reason the stem differs from `min-w-` at all.
    MaxWidthStem {
        keywords: &'static [&'static str],
    },
    /// `border-` is two families wearing one stem: a `--color-*` name
    /// (`border-subtle`) or a width (`border-2`, Tailwind's bare-integer
    /// pixels). Arbitrary values resolve by their shape: `[#...]`/`[rgb...]`
    /// is a colour, a bracketed length is a width.
    BorderStem {
        keywords: &'static [&'static str],
    },
    /// `text-` is genuinely three families wearing one stem: a `--text-*` size, a
    /// `--color-*` colour, or an alignment keyword. Tailwind resolves it by what
    /// the theme defines, and so do we.
    TextStem,
    /// `font-` is two: a `--font-*` family, or a `--font-weight-*` weight
    /// (plus the bare hundreds). The subset spec's §3 table has always said
    /// so; the code checked only the weight half, which rejected `font-mono`
    /// in every document.
    FontStem,
    Angle,
    Duration,
}

/// One row of the stem table.
#[derive(Debug, Clone, Copy)]
pub struct Stem {
    pub name: &'static str,
    pub value: ValueSpec,
    pub section: Section,
    /// Whether a leading `-` is accepted (`-mt-4`, `-top-2`).
    pub signed: bool,
}

/// Find the bare utility or stem that owns `body` (a class with its variants
/// already stripped). Longest match wins.
#[must_use]
pub fn lookup(body: &str) -> Option<Match> {
    let (negative, body) = match body.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, body),
    };

    if !negative && let Some((name, section)) = BARE.iter().find(|(n, _)| *n == body) {
        return Some(Match::Bare {
            name,
            section: *section,
        });
    }

    let mut best: Option<&Stem> = None;
    for candidate in STEMS {
        if let Some(rest) = body.strip_prefix(candidate.name)
            && rest.starts_with('-')
            && best.is_none_or(|b| candidate.name.len() > b.name.len())
        {
            best = Some(candidate);
        }
    }
    let found = best?;
    if negative && !found.signed {
        return None;
    }
    let value = body[found.name.len() + 1..].to_string();
    Some(Match::Stem {
        stem: found,
        value,
        negative,
    })
}

/// What `lookup` resolved to.
#[derive(Debug, Clone)]
pub enum Match {
    Bare {
        name: &'static str,
        section: Section,
    },
    Stem {
        stem: &'static Stem,
        value: String,
        negative: bool,
    },
}

impl Match {
    #[must_use]
    pub const fn section(&self) -> Section {
        match self {
            Self::Bare { section, .. } => *section,
            Self::Stem { stem, .. } => stem.section,
        }
    }
}
