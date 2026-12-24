//! The error taxonomy.
//!
//! Every rejection names the rule it broke. `0004-tailwind-subset.md` is explicit
//! about why: *"an error that says only 'unsupported' sends the reader to the
//! compiler source, which this document exists to prevent."* So each variant
//! carries the offending text and maps to a row of a spec a person can open.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Why a class, value or variant was refused.
///
/// The `Display` text is user-facing: it appears in an import report, in an MCP
/// write failure and in the canvas error state, so it reads as a sentence rather
/// than a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    /// No family in the subset owns this utility.
    UnknownUtility { class: String },
    /// A v3 class name. We can name the v4 spelling, so we do.
    LegacyName { class: String, v4: &'static str },
    /// The family exists; the value is not one it accepts.
    BadValue {
        class: String,
        family: &'static str,
        expected: &'static str,
    },
    /// A theme reference with no such name. Near misses help more than a list.
    UnknownToken {
        class: String,
        name: String,
        near: Vec<String>,
    },
    /// A scale step outside the family's range.
    OutOfRange {
        class: String,
        family: &'static str,
        min: u16,
        max: u16,
    },
    /// An arbitrary value that is not statically resolvable.
    ///
    /// `rule` is the row of `0004-tailwind-subset.md` it hit, quoted, so the
    /// message and the spec stay in correspondence.
    BadArbitrary { class: String, rule: &'static str },
    /// A variant prefix outside the accepted set.
    UnknownVariant { class: String, variant: String },
    /// In the subset's vocabulary but deliberately out of v1, with the decision
    /// that put it out. Distinct from `UnknownUtility` because these are counted
    /// separately in an import report so a v2 revisit can measure real usage.
    OutOfScope {
        class: String,
        decision: &'static str,
        why: &'static str,
    },
}

impl Reject {
    /// The class that was refused. Every variant has one; callers group by it.
    #[must_use]
    pub fn class(&self) -> &str {
        match self {
            Self::UnknownUtility { class }
            | Self::LegacyName { class, .. }
            | Self::BadValue { class, .. }
            | Self::UnknownToken { class, .. }
            | Self::OutOfRange { class, .. }
            | Self::BadArbitrary { class, .. }
            | Self::UnknownVariant { class, .. }
            | Self::OutOfScope { class, .. } => class,
        }
    }

    /// Whether an import should count this separately rather than as one more
    /// unsupported class (D-055).
    #[must_use]
    pub const fn counted_separately(&self) -> bool {
        matches!(self, Self::OutOfScope { .. })
    }
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownUtility { class } => {
                write!(f, "`{class}` is not a utility in the subset")
            }
            Self::LegacyName { class, v4 } => write!(
                f,
                "`{class}` is a Tailwind v3 name; we target v4 (D-032). Use `{v4}`"
            ),
            Self::BadValue {
                class,
                family,
                expected,
            } => write!(f, "`{class}`: `{family}` accepts {expected}"),
            Self::UnknownToken { class, name, near } => {
                write!(f, "`{class}`: no `{name}` in theme.css")?;
                if !near.is_empty() {
                    write!(f, " (did you mean {}?)", near.join(", "))?;
                }
                Ok(())
            }
            Self::OutOfRange {
                class,
                family,
                min,
                max,
            } => write!(f, "`{class}`: `{family}` accepts {min}–{max}"),
            Self::BadArbitrary { class, rule } => write!(f, "`{class}`: {rule}"),
            Self::UnknownVariant { class, variant } => {
                write!(f, "`{class}`: `{variant}:` is not an accepted variant")
            }
            Self::OutOfScope {
                class,
                decision,
                why,
            } => write!(f, "`{class}` is out of v1 ({decision}): {why}"),
        }
    }
}

impl core::error::Error for Reject {}
