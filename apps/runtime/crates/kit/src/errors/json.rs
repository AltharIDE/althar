//! A code's facts as the contract's JSON has them: a number written as JavaScript's `JSON.stringify` writes it, and a
//! fact left out, never null, where it is absent. The generated codes (`codes.rs`) name these in their serde attributes.

use serde::{Deserialize, Deserializer, Serializer};

/// The largest integer below which JavaScript writes a number's digits whole: from 1e21 on it writes an exponent.
const DIGITS_BELOW: f64 = 1e21;

/// A whole number as JavaScript writes it, where it writes the digits: its shortest digits that read back as it, then
/// zeros to its size (2^60 is `1152921504606847000`, not `1152921504606846976`). None for a fraction, or from 1e21.
pub(crate) fn whole(value: f64) -> Option<i128> {
    if !value.is_finite() || value.fract() != 0.0 || value.abs() >= DIGITS_BELOW {
        return None;
    }
    // Rust's `{:e}` writes the shortest digits that read back as the value, as JavaScript's Number::toString picks them.
    let written = format!("{:e}", value.abs());
    let (mantissa, exponent) = written.split_once('e')?;
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let size = usize::try_from(exponent.parse::<i32>().ok()? + 1).ok()?;
    let zeros = size.checked_sub(digits.len())?;
    let magnitude: i128 = format!("{digits}{}", "0".repeat(zeros)).parse().ok()?;
    Some(if value < 0.0 { -magnitude } else { magnitude })
}

/// A number as `JSON.stringify` writes it: a whole one without `.0`, and its digits as JavaScript picks them. A fraction
/// is written as serde_json writes it, which is JavaScript's own from 0.00001 up; below that, and from 1e21, serde_json
/// writes an exponent where JavaScript writes digits, or the other way about. No code's fact is such a number: they are
/// counts, sizes in bytes and MiB.
pub(crate) fn number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    match whole(*value) {
        Some(whole) => match i64::try_from(whole) {
            Ok(small) => serializer.serialize_i64(small),
            Err(_) => serializer.serialize_i128(whole),
        },
        // serde_json writes a number that isn't finite as null, as JSON.stringify does.
        None => serializer.serialize_f64(*value),
    }
}

/// `number`, for a fact that may be left out: it is written only where it is there.
pub(crate) fn some_number<S: Serializer>(
    value: &Option<f64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => number(value, serializer),
        None => serializer.serialize_none(),
    }
}

/// A fact that may be left out, read where it is there: null is no value of it, as the contract's `Schema.optional` has
/// it, so a code that says null reads as one whose facts are of another shape. Its absence is serde's `default`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::whole;

    #[test]
    fn writes_a_whole_number_as_javascript_does() {
        assert_eq!(whole(0.0), Some(0));
        assert_eq!(whole(-0.0), Some(0));
        assert_eq!(whole(1234.0), Some(1234));
        assert_eq!(whole(-5.0), Some(-5));
        assert_eq!(whole(9_007_199_254_740_991.0), Some(9_007_199_254_740_991));
        // Past 2^53 JavaScript writes the shortest digits that read back, then zeros.
        assert_eq!(whole(2_f64.powi(60)), Some(1_152_921_504_606_847_000));
        assert_eq!(whole(1e20), Some(100_000_000_000_000_000_000));
        assert_eq!(whole(1e21), None);
        assert_eq!(whole(0.5), None);
        assert_eq!(whole(f64::NAN), None);
        assert_eq!(whole(f64::INFINITY), None);
    }
}
