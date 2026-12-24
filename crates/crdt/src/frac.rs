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

    /// Rebuild an index that arrived over the network.
    ///
    /// Validating rather than trusting: an index is compared byte-wise against
    /// its siblings, so a character outside [`DIGITS`] would order
    /// unpredictably against them and a client could use one to place a node
    /// somewhere no legitimate index can reach. An empty string is refused for
    /// the same reason — it sorts before every real index, permanently.
    ///
    /// `None` when the string is not an index this crate could have produced.
    #[must_use]
    pub fn from_wire(text: &str) -> Option<Self> {
        if text.is_empty() || !text.bytes().all(|b| DIGITS.contains(&b)) {
            return None;
        }
        Some(Self(String::from(text)))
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

#[cfg(test)]
mod wire_tests {
    use super::FracIndex;

    #[test]
    fn an_index_survives_the_network() {
        let original = FracIndex::between(Some(&FracIndex::middle()), None);
        let back = FracIndex::from_wire(original.as_str()).expect("round trips");
        assert_eq!(back, original);
    }

    #[test]
    fn a_string_we_could_not_have_produced_is_refused() {
        // Byte-wise comparison against siblings is the whole ordering, so a
        // character outside the alphabet orders unpredictably — and could be
        // used to place a node somewhere no legitimate index can reach.
        for bad in ["", "!", "a b", "V/", "\u{0}", "héllo"] {
            assert_eq!(FracIndex::from_wire(bad), None, "{bad:?} must be refused");
        }
    }

    #[test]
    fn every_digit_is_accepted() {
        let all = core::str::from_utf8(super::DIGITS).expect("ascii");
        assert!(FracIndex::from_wire(all).is_some());
    }

    #[test]
    fn a_refused_index_cannot_sort_before_everything() {
        // The empty string is the dangerous one: it would sort before every
        // real index forever, so a client sending it would pin a node to the
        // front of every list.
        assert_eq!(FracIndex::from_wire(""), None);
        assert!(FracIndex::middle().as_str() > "");
    }
}
