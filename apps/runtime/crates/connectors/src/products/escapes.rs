//! Escapes in an address, as JavaScript's `encodeURIComponent` and `decodeURIComponent` make and read them.

use std::fmt::Write as _;

/// `encodeURIComponent(text)`.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(char::from(byte)),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(char::from(byte));
            }
            // Writing to a text can't fail.
            _ => drop(write!(out, "%{byte:02X}")),
        }
    }
    out
}

/// `decodeURIComponent(text)`: none for escapes that don't read.
pub fn decode_component(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        let escaped = digit()? * 16 + digit()?;
        out.push(u8::try_from(escaped).ok()?);
    }
    String::from_utf8(out).ok()
}

/// A branch as a URL's path takes it: each part encoded, its slashes kept.
pub fn branch_path(branch: &str) -> String {
    let parts: Vec<String> = branch.split('/').map(encode_component).collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_and_reads_escapes_as_javascript_does() {
        let text = "a b/é😀!~*'()%&";
        let made = "a%20b%2F%C3%A9%F0%9F%98%80!~*'()%25%26";
        assert_eq!(encode_component(text), made);
        assert_eq!(decode_component(made).as_deref(), Some(text));
        for odd in ["%", "%4", "%zz", "%ff", "%+1"] {
            assert_eq!(decode_component(odd), None, "{odd}");
        }
        assert_eq!(branch_path("feat/a b"), "feat/a%20b");
    }
}
