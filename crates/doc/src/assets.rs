//! Content-addressed asset names (0045).
//!
//! An image in a document is the class `bg-[url(assets/<name>)]`, and this
//! module is the one definition of `<name>`: the first 32 hex characters of
//! the content's SHA-256, a dot, and the extension its content type maps to.
//!
//! # Why the hash is truncated to 128 bits
//!
//! The name only has to be collision-free within one workspace, and what it
//! defends against is two different images landing on one name. Preimage
//! resistance is not in play, because the bytes behind a name are the bytes
//! that produced it. 128 bits keeps a deliberate collision as hard as
//! guessing a UUID and keeps the class string readable; the full 64
//! characters would double the length of every image fill for no property we
//! rely on.
//!
//! # Why it lives in `crates/doc`
//!
//! The desktop computes a name offline (the cache and the document both need
//! it before any server is reached), the Worker computes it on upload, and
//! the MCP tools compute it from a base64 payload. Three computations of the
//! same name is a convergence bug waiting to happen; one function the three
//! call is not. This crate compiles to all three targets, so it is the one
//! place the definition can live.

use alloc::string::String;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};

/// Hex characters of SHA-256 a name carries: 128 bits.
pub const HASH_CHARS: usize = 32;

/// The image types the pipeline accepts, as (content type, extension).
///
/// Closed on purpose, like every other subset: a type not on this list is
/// refused at upload rather than stored and then undrawable. The canvas and
/// the exported page both have to render what is here.
pub const TYPES: &[(&str, &str)] = &[
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/gif", "gif"),
    ("image/webp", "webp"),
    ("image/svg+xml", "svg"),
];

/// The extension for a content type, or `None` for one the pipeline refuses.
///
/// Parameters after a `;` are ignored: `image/svg+xml; charset=utf-8` is
/// still an SVG.
#[must_use]
pub fn extension_for(content_type: &str) -> Option<&'static str> {
    let bare = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    TYPES
        .iter()
        .find(|(mime, _)| *mime == bare)
        .map(|(_, ext)| *ext)
}

/// The content type behind a name, read back from its extension.
#[must_use]
pub fn content_type_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1;
    TYPES.iter().find(|(_, e)| *e == ext).map(|(mime, _)| *mime)
}

/// The name these bytes get: `<hash>.<ext>`.
///
/// `None` when the content type is not one the pipeline accepts.
#[must_use]
pub fn name_for(bytes: &[u8], content_type: &str) -> Option<String> {
    let ext = extension_for(content_type)?;
    let digest = Sha256::digest(bytes);
    let mut name = String::with_capacity(HASH_CHARS + 1 + ext.len());
    for byte in &digest[..HASH_CHARS / 2] {
        push_hex(&mut name, *byte);
    }
    name.push('.');
    name.push_str(ext);
    Some(name)
}

fn push_hex(out: &mut String, byte: u8) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(HEX[(byte >> 4) as usize] as char);
    out.push(HEX[(byte & 0xf) as usize] as char);
}

/// Whether `name` is a name this module could have minted.
///
/// Stricter than the subset's character class on purpose: the subset accepts
/// any plain file name inside `url(assets/...)`, while a *stored* asset is
/// always `<32 lowercase hex>.<known ext>`. A route or a tool validating
/// with this cannot be walked out of its prefix, because `/` is not hex.
#[must_use]
pub fn is_name(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else {
        return false;
    };
    hash.len() == HASH_CHARS
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && TYPES.iter().any(|(_, e)| *e == ext)
}

/// The class token that paints an asset: `bg-[url(assets/<name>)]`.
#[must_use]
pub fn class_for(name: &str) -> String {
    let mut class = String::with_capacity(name.len() + 16);
    class.push_str("bg-[url(assets/");
    class.push_str(name);
    class.push_str(")]");
    class
}

/// The asset name a class token carries, if it is an image fill.
#[must_use]
pub fn name_in_class(token: &str) -> Option<&str> {
    token.strip_prefix("bg-[url(assets/")?.strip_suffix(")]")
}

/// Every asset name a class string references, in order.
#[must_use]
pub fn names_in(class: &str) -> Vec<&str> {
    class.split_whitespace().filter_map(name_in_class).collect()
}

#[cfg(test)]
mod tests {
    use super::{class_for, content_type_of, extension_for, is_name, name_for, name_in_class};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_name_is_the_hash_and_the_extension() {
        let name = name_for(b"not really a png", "image/png").expect("a known type");
        let (hash, ext) = name.split_once('.').expect("a dot");
        assert_eq!(hash.len(), 32);
        assert_eq!(ext, "png");
        assert!(is_name(&name), "{name}");
        // Content addressing: the same bytes always get the same name, and
        // different bytes do not.
        assert_eq!(name_for(b"not really a png", "image/png"), Some(name));
        assert_ne!(
            name_for(b"other bytes", "image/png"),
            name_for(b"not really a png", "image/png"),
        );
    }

    #[test]
    fn the_name_fits_the_subset_it_will_be_written_into() {
        // The class this module builds must be a class `doc::class` accepts,
        // or the tool stores what the canvas refuses to draw.
        let name = name_for(b"\x89PNG\r\n", "image/png").expect("a name");
        let class = class_for(&name);
        let theme = crate::theme::Theme::default();
        let (classes, report) = crate::class::parse(&class, &theme);
        assert!(report.rejects().is_empty(), "{:?}", report.rejects());
        assert_eq!(classes.accepted().len(), 1);
        assert_eq!(name_in_class(&class), Some(name.as_str()));
    }

    #[test]
    fn a_type_off_the_list_is_refused_rather_than_guessed() {
        assert_eq!(name_for(b"GIF89a", "image/tiff"), None);
        assert_eq!(name_for(b"...", "application/pdf"), None);
        assert_eq!(name_for(b"...", "text/html"), None);
    }

    #[test]
    fn a_parameterised_content_type_still_maps() {
        assert_eq!(extension_for("image/svg+xml; charset=utf-8"), Some("svg"));
        assert_eq!(extension_for("IMAGE/PNG"), Some("png"));
    }

    #[test]
    fn the_extension_reads_back_to_its_type() {
        for (mime, _) in super::TYPES {
            let name = name_for(b"bytes", mime).expect("every listed type mints");
            assert_eq!(content_type_of(&name), Some(*mime));
        }
        assert_eq!(content_type_of("deadbeef.exe"), None);
    }

    #[test]
    fn a_name_nobody_minted_is_not_a_name() {
        // The shapes a path-traversal or a probe would send.
        for bad in [
            "../../../etc/passwd",
            "a.png",
            "00000000000000000000000000000000.exe",
            "0000000000000000000000000000000G.png",
            "00000000000000000000000000000000png",
            "",
        ] {
            assert!(!is_name(bad), "{bad:?} must be refused");
        }
    }
}
