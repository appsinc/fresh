//! Reading the gate's form.
//!
//! Hand-rolled because a share page's only form has one field and pulling in a
//! URL-encoding crate for that is a dependency on every build of the public
//! Worker. Small enough to read, so it is tested rather than trusted.

/// Pull one field out of an `application/x-www-form-urlencoded` body.
pub fn field(body: &str, name: &str) -> String {
    body.split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| percent_decode(v))
        .unwrap_or_default()
}

/// Enough of percent-decoding for a form field.
pub fn percent_decode(value: &str) -> String {
    let bytes = value.replace('+', " ").into_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_field_is_read() {
        assert_eq!(field("password=hunter2", "password"), "hunter2");
    }

    #[test]
    fn a_missing_field_is_empty_rather_than_an_error() {
        // An empty password is simply a wrong one, and the gate says so. A
        // malformed body must not be a different code path.
        assert_eq!(field("other=1", "password"), "");
        assert_eq!(field("", "password"), "");
        assert_eq!(field("nonsense", "password"), "");
    }

    #[test]
    fn later_fields_are_found() {
        assert_eq!(field("a=1&password=x&b=2", "password"), "x");
    }

    /// A password is exactly the kind of string that contains the characters
    /// form encoding exists for.
    #[test]
    fn percent_escapes_and_plus_are_decoded() {
        assert_eq!(field("password=a%20b", "password"), "a b");
        assert_eq!(field("password=a+b", "password"), "a b");
        assert_eq!(field("password=%26%3D%25", "password"), "&=%");
        assert_eq!(field("password=caf%C3%A9", "password"), "café");
    }

    #[test]
    fn a_truncated_escape_is_kept_rather_than_panicking() {
        // Malformed input arrives from strangers; it must not be a crash.
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("%A"), "%A");
        assert_eq!(percent_decode("%ZZ"), "%ZZ");
    }

    /// The field name must match exactly, or `passwordx=` would answer for
    /// `password`.
    #[test]
    fn a_prefix_is_not_a_match() {
        assert_eq!(field("passwordx=no", "password"), "");
    }
}
