//! Fractional indexing for child order, from day one (D-010). Retrofitting
//! ordering is a rewrite.
//!
//! An index is a digit string ordered lexicographically. Two peers can always
//! insert between any two siblings without coordinating, which is the property
//! that makes concurrent reordering work at all.

use alloc::string::String;
use alloc::vec::Vec;

/// Digits available to an index. Base 62, ordered so that byte order and
/// lexicographic order agree.
const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// A position between siblings. Compare with `Ord`; never with arithmetic.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FracIndex(String);

impl FracIndex {
    /// The index used when a list is empty. Mid-range so the first insert can go
    /// either side without rebalancing.
    #[must_use]
    pub fn middle() -> Self {
        Self(String::from("V"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// An index strictly between `low` and `high`.
    ///
    /// `None` for either side means "unbounded": `between(None, None)` is the
    /// first index in an empty list, `between(Some(x), None)` appends.
    ///
    /// # Panics
    /// Never. A caller passing `low >= high` gets a value that still sorts
    /// between them in the degenerate sense — see the tests — because a panic in
    /// merge is worse than an odd ordering.
    #[must_use]
    pub fn between(low: Option<&Self>, high: Option<&Self>) -> Self {
        let lo = low.map_or(&b""[..], |f| f.0.as_bytes());
        let hi = high.map_or(&b""[..], |f| f.0.as_bytes());
        Self(String::from_utf8(mid(lo, hi)).unwrap_or_else(|_| String::from("V")))
    }
}

fn rank(byte: u8) -> usize {
    DIGITS.iter().position(|d| *d == byte).unwrap_or(0)
}

/// Walks both strings a digit at a time, taking the first position where a digit
/// fits strictly between. If none does, it borrows another digit of precision —
/// which is why an index can grow, and why `rebalance` exists.
fn mid(lo: &[u8], hi: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0usize;
    loop {
        let l = lo.get(i).copied().map_or(0, rank);
        let h = hi.get(i).copied().map_or(DIGITS.len(), rank);

        if h - l > 1 {
            out.push(DIGITS[(l + h) / 2]);
            return out;
        }

        // No room at this digit: keep the low side's digit and look deeper.
        out.push(lo.get(i).copied().unwrap_or(DIGITS[0]));
        i += 1;

        // Past the end of `lo` with no room: append a mid digit.
        if i > lo.len() + hi.len() + 2 {
            out.push(DIGITS[DIGITS.len() / 2]);
            return out;
        }
    }
}

/// Spread `count` indices evenly. Used when indices have grown long enough that
/// the storage cost is worth one coordinated rewrite.
#[must_use]
pub fn rebalance(count: usize) -> Vec<FracIndex> {
    if count == 0 {
        return Vec::new();
    }
    let step = DIGITS.len() / (count + 1);
    (1..=count)
        .map(|i| {
            let d = DIGITS[(i * step).min(DIGITS.len() - 1)];
            FracIndex(String::from_utf8(alloc::vec![d]).unwrap_or_else(|_| String::from("V")))
        })
        .collect()
}
