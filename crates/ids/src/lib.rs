//! Identifiers people see, and the secrets they must not be confused with.
//!
//! **Two kinds, deliberately generated differently** (D-058).
//!
//! A *resource id* — `file_01jf3k2m9xqz8h4` — is a type prefix plus a
//! time-sortable UUIDv7 in Crockford base32. Sortable so Postgres appends to
//! the index rather than scattering inserts through it, which matters for a
//! product sold on large, long-lived files. Typed so a mis-passed id shows up
//! in a log as `folder_…` where a file was expected, instead of as a 404
//! nobody can reproduce.
//!
//! A *share token* is not an id at all. `view.` takes no login, so the token
//! in the URL is the only thing protecting the file: it is 128 bits of
//! randomness, carries no timestamp, and lives in its own column so revoking a
//! link never touches the file's identity.
//!
//! A *file name* — `Inventive quartz` — is neither. It is what the product
//! calls a document nobody has named yet (D-086), and it is here because this
//! is the crate that owns the words people read off a screen. [`name`].
//!
//! The caller supplies randomness and the clock. That keeps this crate
//! testable — the same inputs give the same id — and free of a platform.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

pub mod name;

use alloc::string::String;

pub use name::file_name;

/// What an id refers to. The prefix is the type, visible wherever the id goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    Comment,
    /// The Durable Object behind a file. Separate from the file's own id
    /// because it must survive renames and moves untouched.
    Document,
    ShareLink,
}

impl Kind {
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "fold",
            Self::Comment => "cmnt",
            Self::Document => "doc",
            Self::ShareLink => "link",
        }
    }

    /// Parse the prefix of an id. `None` for anything we did not issue.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        let prefix = id.split_once('_')?.0;
        [
            Self::File,
            Self::Folder,
            Self::Comment,
            Self::Document,
            Self::ShareLink,
        ]
        .into_iter()
        .find(|k| k.prefix() == prefix)
    }
}

/// Crockford base32: no `I`, `L`, `O` or `U`, so an id read aloud or copied
/// out of a screenshot cannot become a different id.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Build a resource id from a timestamp and 10 random bytes.
///
/// The layout is UUIDv7's: 48 bits of milliseconds, then randomness. Encoded
/// base32 rather than hyphenated hex, because this goes in URLs.
///
/// `now_ms` is truncated to 48 bits, which lasts until the year 10889.
#[must_use]
pub fn resource_id(kind: Kind, now_ms: u64, random: [u8; 10]) -> String {
    let mut bytes = [0u8; 16];
    let ms = now_ms & 0x0000_FFFF_FFFF_FFFF;
    bytes[0..6].copy_from_slice(&ms.to_be_bytes()[2..8]);
    bytes[6..16].copy_from_slice(&random);

    // Version 7 and the RFC 4122 variant, so the bytes are a real UUIDv7 if
    // anything ever needs to read them as one.
    bytes[6] = (bytes[6] & 0x0F) | 0x70;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;

    let mut out = String::with_capacity(kind.prefix().len() + 27);
    out.push_str(kind.prefix());
    out.push('_');
    encode_base32(&bytes, &mut out);
    out
}

/// The milliseconds encoded in a resource id, for ordering without a database.
///
/// `None` when the id was not issued by us or is malformed.
#[must_use]
pub fn timestamp_ms(id: &str) -> Option<u64> {
    let (_, body) = id.split_once('_')?;
    let bytes = decode_base32(body)?;
    let mut ms = [0u8; 8];
    ms[2..8].copy_from_slice(&bytes[0..6]);
    Some(u64::from_be_bytes(ms))
}

/// A share-link token: 128 bits of randomness, no prefix, no timestamp.
///
/// **Not an id.** It is the only thing standing between a stranger and the
/// file, so it leaks nothing about when the link was made or what it points
/// at, and it is reissued rather than reused.
#[must_use]
pub fn share_token(random: [u8; 16]) -> String {
    let mut out = String::with_capacity(26);
    encode_base32(&random, &mut out);
    out
}

/// Big-endian base32 of exactly 16 bytes: 128 bits into 26 characters.
fn encode_base32(bytes: &[u8; 16], out: &mut String) {
    let mut buffer: u64 = 0;
    let mut bits = 0u32;
    for &byte in bytes {
        buffer = (buffer << 8) | u64::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 0x1F) as usize;
            out.push(ALPHABET[index] as char);
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1F) as usize;
        out.push(ALPHABET[index] as char);
    }
}

fn decode_base32(text: &str) -> Option<[u8; 16]> {
    let mut bytes = [0u8; 16];
    let mut buffer: u64 = 0;
    let mut bits = 0u32;
    let mut written = 0usize;

    for ch in text.bytes() {
        let value = ALPHABET
            .iter()
            .position(|&c| c == ch.to_ascii_uppercase())? as u64;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            if written < 16 {
                bytes[written] = ((buffer >> bits) & 0xFF) as u8;
                written += 1;
            }
        }
    }
    if written == 16 { Some(bytes) } else { None }
}

#[cfg(test)]
mod tests {
    use super::{Kind, resource_id, share_token, timestamp_ms};

    const R: [u8; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

    #[test]
    fn an_id_announces_what_it_is() {
        let file = resource_id(Kind::File, 1_767_000_000_000, R);
        assert!(file.starts_with("file_"));
        assert_eq!(Kind::of(&file), Some(Kind::File));
        // The whole point of the prefix: a folder id passed where a file was
        // expected is visible, not a mystery 404.
        assert_ne!(Kind::of(&file), Some(Kind::Folder));
        assert_eq!(Kind::of("unknown_01234"), None);
        assert_eq!(Kind::of("no-underscore"), None);
    }

    #[test]
    fn ids_sort_in_the_order_they_were_made() {
        // This is what buys index locality: lexicographic order matches time
        // order, so Postgres appends rather than scattering.
        let early = resource_id(Kind::File, 1_000_000_000_000, R);
        let later = resource_id(Kind::File, 1_000_000_000_001, R);
        let latest = resource_id(Kind::File, 2_000_000_000_000, R);
        assert!(early < later, "{early} should sort before {later}");
        assert!(later < latest);
    }

    #[test]
    fn the_timestamp_survives_the_round_trip() {
        let now = 1_767_123_456_789;
        let id = resource_id(Kind::Comment, now, R);
        assert_eq!(timestamp_ms(&id), Some(now));
    }

    #[test]
    fn randomness_separates_ids_made_in_the_same_millisecond() {
        let a = resource_id(Kind::File, 42, [0; 10]);
        let b = resource_id(Kind::File, 42, [255; 10]);
        assert_ne!(a, b);
    }

    #[test]
    fn the_bytes_are_a_real_uuid_v7() {
        let id = resource_id(Kind::File, 1_767_000_000_000, R);
        let body = id.split_once('_').unwrap().1;
        let bytes = super::decode_base32(body).expect("decodes");
        assert_eq!(bytes[6] >> 4, 0x7, "version nibble must say 7");
        assert_eq!(bytes[8] >> 6, 0b10, "variant bits must be RFC 4122");
    }

    #[test]
    fn the_alphabet_cannot_turn_one_id_into_another() {
        let id = resource_id(Kind::File, 1_767_000_000_000, R);
        // Crockford base32 omits I, L, O and U precisely so an id copied out
        // of a screenshot or read aloud cannot become a different valid id.
        for forbidden in ['I', 'L', 'O', 'U'] {
            assert!(!id.contains(forbidden), "{id} contains {forbidden}");
        }
    }

    #[test]
    fn a_share_token_is_not_an_id() {
        let token = share_token([7; 16]);
        // No prefix, so it cannot be mistaken for a resource...
        assert_eq!(Kind::of(&token), None);
        assert!(!token.contains('_'));
        // ...and 128 bits in 26 base32 characters.
        assert_eq!(token.len(), 26);
    }

    #[test]
    fn a_share_token_leaks_no_time() {
        // Two tokens made far apart must be unrelated. A timestamp prefix
        // would tell a stranger when a link was created, and would make two
        // links from the same session adjacent.
        let a = share_token([0; 16]);
        let b = share_token([255; 16]);
        assert_ne!(a, b);
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn different_kinds_have_different_prefixes() {
        let kinds = [
            Kind::File,
            Kind::Folder,
            Kind::Comment,
            Kind::Document,
            Kind::ShareLink,
        ];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(a.prefix(), b.prefix());
            }
        }
    }
}
