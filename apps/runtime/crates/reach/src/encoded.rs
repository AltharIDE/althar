//! What a device sends as text, read the one way it can be said: base64url with no padding, hexadecimal, and JSON as
//! JavaScript reads it.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

/// Bytes as unpadded base64url.
pub fn base64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The bytes of unpadded base64url, `N` of them: none where it is anything else, or has bits left over, which would say the
/// same bytes another way.
pub fn exactly<const N: usize>(text: &str) -> Option<[u8; N]> {
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

/// The bytes of unpadded base64url, however many, as long as it is said the one way it can be.
pub fn bytes(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Bytes in lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether text is `length` digits of lower-case hexadecimal.
pub fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && (text.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether text is an id of a kind, by its prefix (`home`, `dev`).
pub fn is_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|rest| is_hex(rest, 32))
}

/// A whole number that JavaScript holds exactly, however JSON wrote it.
pub fn whole(value: &Value) -> Option<i64> {
    const MOST: f64 = 9_007_199_254_740_991.0;
    value
        .as_i64()
        .filter(|whole| whole.unsigned_abs() < 1 << 53)
        .or_else(|| {
            let number = value.as_f64()?;
            (number.fract() == 0.0 && number.abs() <= MOST).then_some(number as i64)
        })
}

/// 32 bytes no one can guess, as unpadded base64url: a challenge's nonce, a pairing code's token.
pub fn unguessable() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(base64url(&bytes))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn bytes_are_said_one_way() {
        let said = base64url(&[0xff; 32]);
        assert_eq!(exactly::<32>(&said), Some([0xff; 32]));
        // The same bytes but for the bits nobody reads, a byte short, and padded.
        let mut other = said.clone();
        other.replace_range(42.., "9");
        for not in [other.as_str(), &said[..42], &format!("{said}=")] {
            assert_eq!(exactly::<32>(not), None, "{not}");
        }
    }

    #[test]
    fn whole_numbers_are_javascripts() {
        for (given, read) in [
            (json!(7), Some(7)),
            (json!(7.0), Some(7)),
            (json!(7.5), None),
            (json!(9_007_199_254_740_992_i64), None),
            (json!("7"), None),
        ] {
            assert_eq!(whole(&given), read, "{given}");
        }
    }

    #[test]
    fn ids_are_of_their_kind() {
        let id = format!("home_{}", "0a".repeat(16));
        assert!(is_id(&id, "home"));
        assert!(
            !is_id(&id, "dev") && !is_id(&id.to_uppercase(), "home") && !is_id("home_", "home")
        );
    }
}
