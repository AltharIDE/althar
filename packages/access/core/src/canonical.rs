//! The canonical encoding a signature covers: JSON with object keys sorted at every depth and no spaces, so the same
//! value always signs to the same bytes. It is byte for byte what `JSON.stringify` writes once keys are sorted by
//! UTF-16 unit: its escapes, and its numbers (`1` for `1.0`, `1e+21`, `0` for `-0`).

use std::fmt::Write;

use serde_json::Value;

use crate::js;

pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => match number.as_f64() {
            Some(n) if n.is_finite() => out.push_str(ryu_js::Buffer::new().format_finite(n)),
            _ => out.push_str("null"),
        },
        Value::String(text) => quote(text, out),
        Value::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|(a, _), (b, _)| js::order(a, b));
            out.push('{');
            for (at, (key, inner)) in entries.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                quote(key, out);
                out.push(':');
                write(inner, out);
            }
            out.push('}');
        }
    }
}

/// A string as `JSON.stringify` quotes it.
fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::canonical;

    #[test]
    fn sorts_keys_at_every_depth_and_leaves_arrays_in_order() {
        let value = json!({ "b": 1, "a": { "d": [3, { "f": 1, "e": 2 }], "c": null } });
        assert_eq!(
            canonical(&value),
            r#"{"a":{"c":null,"d":[3,{"e":2,"f":1}]},"b":1}"#
        );
    }

    #[test]
    fn writes_numbers_and_strings_as_json_stringify_does() {
        let value = serde_json::from_str::<serde_json::Value>(
            r#"[1.0, -0.0, 1e21, 0.1, 123456789012, 1.5e-7, -2]"#,
        )
        .unwrap();
        assert_eq!(canonical(&value), "[1,0,1e+21,0.1,123456789012,1.5e-7,-2]");
        assert_eq!(
            canonical(&json!("a\"\\\u{8}\u{c}\n\r\t\u{1}\u{1f}\u{7f}\u{2028}é😀")),
            "\"a\\\"\\\\\\b\\f\\n\\r\\t\\u0001\\u001f\u{7f}\u{2028}é😀\""
        );
    }

    #[test]
    fn sorts_keys_by_utf16_unit() {
        assert_eq!(
            canonical(&json!({ "😀": 1, "\u{FF5E}": 2, "B": 3, "a": 4 })),
            "{\"B\":3,\"a\":4,\"😀\":1,\"\u{FF5E}\":2}"
        );
    }
}
