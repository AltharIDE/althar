//! Canonical JSON, the bytes a pass or a trust bundle is signed over (PROTOCOL.md §5): object keys sorted by UTF-16
//! code unit, no whitespace, strings and numbers as JavaScript's `JSON.stringify` writes them. It is
//! `@althar/access`'s `canonical()`, so Althar Cloud, the home and the relay sign and check the same bytes.

use serde_json::{Map, Number, Value};
use std::fmt::Write;

/// `value` in canonical form.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => write_number(out, number),
        Value::String(text) => write_string(out, text),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => write_object(out, map),
    }
}

fn write_object(out: &mut String, map: &Map<String, Value>) {
    let mut entries: Vec<(&String, &Value)> = map.iter().collect();
    // JavaScript compares strings by UTF-16 code unit, which differs from Rust's byte order above U+FFFF.
    entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    out.push('{');
    for (index, (key, item)) in entries.into_iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_string(out, key);
        out.push(':');
        write_value(out, item);
    }
    out.push('}');
}

/// A string as `JSON.stringify` quotes it: only `"`, `\` and control characters escaped, lower-case hex.
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// JavaScript reads every number as a double, so a number is written as that double's `Number.prototype.toString`.
fn write_number(out: &mut String, number: &Number) {
    match number.as_f64() {
        Some(value) => out.push_str(&js_number(value)),
        // serde_json holds only finite numbers, which all have a double; `null` is what JSON.stringify writes for
        // the ones that don't, so nothing here can disagree with it.
        None => out.push_str("null"),
    }
}

/// ECMAScript's Number::toString(x) for a finite double: the shortest digits that read back as `x`, laid out by
/// the specification's rules on where the point and the exponent go.
pub fn js_number(value: f64) -> String {
    if !value.is_finite() {
        return "null".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value < 0.0 {
        return format!("-{}", js_number(-value));
    }
    // Rust writes the shortest round-trip digits too; only the layout differs.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let k = digits.len() as i64;
    let n = exponent + 1;
    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        let (whole, fraction) = digits.split_at(n as usize);
        format!("{whole}.{fraction}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if n > 0 { '+' } else { '-' };
        let power = (n - 1).abs();
        let (first, rest) = digits.split_at(1);
        if rest.is_empty() {
            format!("{first}e{sign}{power}")
        } else {
            format!("{first}.{rest}e{sign}{power}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> Value {
        serde_json::from_str(include_str!("../testdata/vectors.json")).unwrap_or(Value::Null)
    }

    #[test]
    fn matches_the_vectors_canonical_case_byte_for_byte() {
        let vectors = vectors();
        let input = &vectors["canonical"]["input"];
        let output = vectors["canonical"]["output"].as_str().unwrap_or_default();
        assert!(!output.is_empty());
        assert_eq!(canonical(input), output);
    }

    #[test]
    fn matches_the_vectors_signing_inputs() {
        let vectors = vectors();
        let pass = canonical(&vectors["pass"]["signed"]["pass"]);
        assert_eq!(
            format!("althar.relay-pass.v1\n{pass}"),
            vectors["pass"]["signingInput"].as_str().unwrap_or_default()
        );
        let bundle = canonical(&vectors["bundle"]["signed"]["bundle"]);
        assert_eq!(
            format!("althar.relay-trust.v1\n{bundle}"),
            vectors["bundle"]["signingInput"]
                .as_str()
                .unwrap_or_default()
        );
    }

    #[test]
    fn sorts_keys_by_utf16_code_unit_not_by_code_point() {
        // U+FF61 sorts after U+1F600 by code point, but before it by UTF-16 code unit (0xFF61 > 0xD83D).
        let value: Value =
            serde_json::from_str(r#"{"😀":1,"｡":2,"b":3,"a":4,"":5}"#).unwrap_or(Value::Null);
        assert_eq!(canonical(&value), r#"{"":5,"a":4,"b":3,"😀":1,"｡":2}"#);
    }

    #[test]
    fn quotes_strings_as_json_stringify_does() {
        let value = Value::String("\u{0}\u{1f}\u{7f}/\u{2028}é\"\\\u{8}\t\n\u{c}\r".to_owned());
        assert_eq!(
            canonical(&value),
            "\"\\u0000\\u001f\u{7f}/\u{2028}é\\\"\\\\\\b\\t\\n\\f\\r\""
        );
    }

    #[test]
    fn writes_numbers_as_javascript_does() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (100.0, "100"),
            (0.1, "0.1"),
            (0.1 + 0.2, "0.30000000000000004"),
            (123.456, "123.456"),
            (1e20, "100000000000000000000"),
            (1e21, "1e+21"),
            (1.5e21, "1.5e+21"),
            (0.000001, "0.000001"),
            (1e-7, "1e-7"),
            (1.25e-7, "1.25e-7"),
            (9007199254740992.0, "9007199254740992"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (123456789012345680000.0, "123456789012345680000"),
        ] {
            assert_eq!(js_number(value), text, "{value:e}");
        }
        // Numbers past a double's precision read as JavaScript reads them: to the nearest double.
        let parsed: Value =
            serde_json::from_str("[1.0, 18446744073709551615, -9007199254740993, 2.5e-3]")
                .unwrap_or(Value::Null);
        assert_eq!(
            canonical(&parsed),
            "[1,18446744073709552000,-9007199254740992,0.0025]"
        );
    }
}
