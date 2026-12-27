//! A name for a file nobody has named yet (D-086).
//!
//! Two words — an adjective and a concrete noun — `Inventive quartz`,
//! `Unique zenith`, `Optimistic castle`. The product names the file so the
//! person does not have to, at the one moment they have nothing to name.
//!
//! **Why this is not `Untitled`.** Three files called `Untitled` are three
//! files nobody can tell apart in a tab bar, a recents list or a `⌘P`. A pair
//! of words is memorable, distinguishable at a glance, and disposable: it is
//! renamed the moment the file is worth naming, and never before.
//!
//! **Why it lives in `ids`.** The crate already owns the identifiers people
//! see, already takes its randomness from the caller, and already compiles to
//! all three targets — native, browser wasm and Workers wasm. The name is
//! filled in server-side on `POST /files`, so the desktop, the browser,
//! `fresh.new` and an agent creating a file over MCP draw from this list
//! rather than from three that drift.
//!
//! The lists are deliberately dull about connotation. A file name is read by
//! somebody's colleagues and appears in a share link; nothing here should be a
//! joke that lands badly on the fourth reading.

use alloc::string::String;

/// A two-word file name, derived from `random`.
///
/// Deterministic: the same value always gives the same name, which is what
/// makes it testable without a clock or a generator. The caller supplies the
/// randomness, exactly as it does for [`resource_id`](crate::resource_id).
///
/// The two words are drawn from independent ranges of the value rather than
/// from one modulus, so a caller passing consecutive numbers — a test, a
/// seeded fixture — still gets both words moving.
#[must_use]
pub fn file_name(random: u128) -> String {
    let adjective = ADJECTIVES[(random % ADJECTIVES.len() as u128) as usize];
    let noun = NOUNS[((random / ADJECTIVES.len() as u128) % NOUNS.len() as u128) as usize];

    let mut out = String::with_capacity(adjective.len() + 1 + noun.len());
    out.push_str(adjective);
    out.push(' ');
    out.push_str(noun);
    out
}

/// Sentence case, because the name is a name and not a title: `Inventive
/// quartz`, never `Inventive Quartz`. The capital belongs to the first word
/// only, so the pair reads as one thing.
const ADJECTIVES: &[&str] = &[
    "Agile",
    "Amber",
    "Ample",
    "Arctic",
    "Bold",
    "Brave",
    "Breezy",
    "Bright",
    "Brisk",
    "Calm",
    "Candid",
    "Cheerful",
    "Civic",
    "Clever",
    "Cobalt",
    "Cosmic",
    "Crisp",
    "Curious",
    "Dapper",
    "Daring",
    "Dazzling",
    "Deft",
    "Eager",
    "Early",
    "Earnest",
    "Elastic",
    "Electric",
    "Elegant",
    "Endless",
    "Fabled",
    "Fearless",
    "Fertile",
    "Fleet",
    "Fluent",
    "Fond",
    "Fresh",
    "Gallant",
    "Gentle",
    "Gilded",
    "Glad",
    "Gleaming",
    "Golden",
    "Graceful",
    "Grand",
    "Hardy",
    "Honest",
    "Hopeful",
    "Humble",
    "Ideal",
    "Immense",
    "Inventive",
    "Jolly",
    "Joyful",
    "Keen",
    "Kindly",
    "Lively",
    "Loyal",
    "Lucid",
    "Lunar",
    "Marble",
    "Merry",
    "Mighty",
    "Mindful",
    "Modern",
    "Nimble",
    "Noble",
    "Opal",
    "Optimistic",
    "Patient",
    "Peaceful",
    "Playful",
    "Polar",
    "Prime",
    "Quick",
    "Quiet",
    "Radiant",
    "Rapid",
    "Ready",
    "Regal",
    "Rosy",
    "Royal",
    "Rugged",
    "Sage",
    "Scenic",
    "Serene",
    "Sincere",
    "Smooth",
    "Snowy",
    "Solar",
    "Spirited",
    "Steady",
    "Sunny",
    "Swift",
    "Tidy",
    "Tranquil",
    "True",
    "Unique",
    "Upbeat",
    "Valiant",
    "Vivid",
    "Warm",
    "Wise",
    "Witty",
    "Zesty",
];

/// Concrete, picturable, and never a word that is also in [`ADJECTIVES`] — a
/// `Marble marble` is the one pairing the generator must not be able to make.
const NOUNS: &[&str] = &[
    "anchor",
    "arbor",
    "atlas",
    "aurora",
    "basin",
    "beacon",
    "blossom",
    "bluff",
    "bridge",
    "brook",
    "cabin",
    "canyon",
    "cascade",
    "castle",
    "cedar",
    "cipher",
    "cliff",
    "comet",
    "compass",
    "coral",
    "cove",
    "crater",
    "crescent",
    "crystal",
    "delta",
    "dune",
    "ember",
    "estuary",
    "falcon",
    "fathom",
    "fern",
    "fjord",
    "flare",
    "forest",
    "fountain",
    "garden",
    "geyser",
    "glacier",
    "glade",
    "grove",
    "harbor",
    "haven",
    "heron",
    "horizon",
    "isle",
    "juniper",
    "kestrel",
    "lagoon",
    "lantern",
    "ledger",
    "lighthouse",
    "lotus",
    "meadow",
    "meridian",
    "mesa",
    "mirror",
    "monsoon",
    "mosaic",
    "nebula",
    "oasis",
    "orbit",
    "orchard",
    "otter",
    "parade",
    "pavilion",
    "pebble",
    "pennant",
    "pinnacle",
    "plateau",
    "prairie",
    "prism",
    "quartz",
    "quill",
    "rapids",
    "reef",
    "ridge",
    "river",
    "sapphire",
    "satchel",
    "savanna",
    "sextant",
    "shoal",
    "signal",
    "solstice",
    "spire",
    "summit",
    "tapestry",
    "terrace",
    "thicket",
    "tide",
    "trellis",
    "tundra",
    "valley",
    "vista",
    "willow",
    "zenith",
];

#[cfg(test)]
mod tests {
    use super::{ADJECTIVES, NOUNS, file_name};
    use alloc::borrow::ToOwned;
    use alloc::collections::BTreeSet;

    #[test]
    fn a_name_is_two_readable_words() {
        let name = file_name(0);
        let mut words = name.split(' ');
        let adjective = words.next().expect("an adjective");
        let noun = words.next().expect("a noun");
        assert_eq!(words.next(), None, "two words, not three");

        // Sentence case: the pair reads as one name rather than as a title.
        assert!(adjective.starts_with(|c: char| c.is_ascii_uppercase()));
        assert!(noun.starts_with(|c: char| c.is_ascii_lowercase()));
    }

    #[test]
    fn the_same_randomness_always_gives_the_same_name() {
        // What makes the generator testable, and what lets a fixture pin a
        // name without pinning a clock.
        assert_eq!(file_name(7), file_name(7));
        assert_eq!(file_name(u128::MAX), file_name(u128::MAX));
    }

    #[test]
    fn consecutive_seeds_move_both_words() {
        // A generator that only moved the adjective would hand five people in
        // a row the same noun, which is most of what makes `Untitled` useless.
        let names: BTreeSet<_> = (0..200u128).map(file_name).collect();
        assert!(names.len() > 190, "expected variety, got {}", names.len());

        let nouns: BTreeSet<_> = (0..200u128)
            .map(|n| file_name(n).split(' ').nth(1).unwrap().to_owned())
            .collect();
        assert!(nouns.len() > 1, "the noun never moved");
    }

    #[test]
    fn every_pairing_is_reachable_and_none_repeats_itself() {
        // `Marble marble` is the pairing the lists must not be able to make,
        // so the two vocabularies are disjoint by construction.
        let adjectives: BTreeSet<_> = ADJECTIVES.iter().map(|a| a.to_lowercase()).collect();
        let nouns: BTreeSet<_> = NOUNS.iter().map(|n| n.to_lowercase()).collect();
        assert_eq!(adjectives.len(), ADJECTIVES.len(), "a repeated adjective");
        assert_eq!(nouns.len(), NOUNS.len(), "a repeated noun");
        assert!(
            adjectives.is_disjoint(&nouns),
            "a word that is in both lists can name itself"
        );
    }

    #[test]
    fn the_vocabulary_is_plain_ascii_words() {
        // These names reach URLs, share pages and a tab bar drawn by our own
        // text shaper. A stray apostrophe or accent is a problem in all three.
        for word in ADJECTIVES.iter().chain(NOUNS.iter()) {
            assert!(
                word.chars().all(|c| c.is_ascii_alphabetic()),
                "{word} is not a plain word"
            );
            assert!(word.len() >= 3, "{word} is too short to read");
        }
    }

    #[test]
    fn there_are_enough_names_to_go_round() {
        // Nine thousand pairings is the difference between a name that feels
        // chosen and a name somebody has already seen today.
        assert!(ADJECTIVES.len() * NOUNS.len() > 9_000);
    }
}
