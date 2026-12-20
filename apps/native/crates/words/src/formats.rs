//! What a locale builds its sentences with: numbers, plurals and lists, each in that locale's own rules. The locale
//! files make them with Intl (packages/words/src/formats.ts); these say the same, as Bun's Intl says them, for the
//! locales there are. A locale's rules are data, so another is another const.

/// The form of a counted phrase, as Intl.PluralRules names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plural {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

/// How a list joins its names: a, b and c; a, b or c; a, b, c.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListType {
    Conjunction,
    Disjunction,
    Unit,
}

/// A locale's numbers, plurals and lists.
pub struct Formats {
    /// The locale's tag, as Intl reads it.
    pub tag: &'static str,
    /// The form a count takes, from the count as the locale writes it (its digits, three after the point at most).
    plural: fn(&str) -> Plural,
    /// What separates a number's thousands, and its whole part from the rest.
    group: &'static str,
    decimal: &'static str,
    /// What joins the last two of a list, and each pair before them.
    and: &'static str,
    or: &'static str,
    between: &'static str,
}

/// English as Britain writes it: 1,234.5; a, b and c.
pub const EN_GB: Formats = Formats {
    tag: "en-GB",
    plural: |digits| {
        if digits == "1" {
            Plural::One
        } else {
            Plural::Other
        }
    },
    group: ",",
    decimal: ".",
    and: " and ",
    or: " or ",
    between: ", ",
};

impl Formats {
    /// A number as the locale writes it, as `toLocaleString` does: grouped, three digits after the point at most.
    pub fn number(&self, value: f64) -> String {
        if value.is_nan() {
            return "NaN".into();
        }
        let sign = if value.is_sign_negative() { "-" } else { "" };
        if value.is_infinite() {
            return format!("{sign}∞");
        }
        let (whole, fraction) = rounded(value.abs(), 3);
        let mut grouped = String::new();
        for (i, digit) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                grouped.push_str(self.group);
            }
            grouped.push(digit);
        }
        if fraction.is_empty() {
            format!("{sign}{grouped}")
        } else {
            format!("{sign}{grouped}{}{fraction}", self.decimal)
        }
    }

    /// The form a count takes, as Intl.PluralRules picks it.
    pub fn plural(&self, count: f64) -> Plural {
        if !count.is_finite() {
            return Plural::Other;
        }
        let (whole, fraction) = rounded(count.abs(), 3);
        let digits = if fraction.is_empty() {
            whole
        } else {
            format!("{whole}.{fraction}")
        };
        (self.plural)(&digits)
    }

    /// Names in a row, as Intl.ListFormat joins them.
    pub fn list<S: AsRef<str>>(&self, items: &[S], kind: ListType) -> String {
        let last = match kind {
            ListType::Conjunction => self.and,
            ListType::Disjunction => self.or,
            ListType::Unit => self.between,
        };
        let mut out = String::new();
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(if i == items.len() - 1 {
                    last
                } else {
                    self.between
                });
            }
            out.push_str(item.as_ref());
        }
        out
    }
}

/// A finite, positive number to `places` digits after its point, as Intl rounds it: from its shortest decimal (the
/// digits that read back as it), half away from zero, with no zeros at the end. Its whole part and the rest, apart.
fn rounded(value: f64, places: usize) -> (String, String) {
    let (digits, exponent) = crate::js::shortest(value);
    // The digits on a line long enough to hold the point wherever it falls.
    let point = exponent + 1;
    let (mut whole, mut fraction): (Vec<u8>, Vec<u8>) = if point <= 0 {
        (
            vec![b'0'],
            [vec![b'0'; (-point) as usize], digits.clone()].concat(),
        )
    } else if point as usize >= digits.len() {
        (
            [digits.clone(), vec![b'0'; point as usize - digits.len()]].concat(),
            Vec::new(),
        )
    } else {
        (
            digits[..point as usize].to_vec(),
            digits[point as usize..].to_vec(),
        )
    };
    if fraction.len() > places {
        let up = fraction[places] >= b'5';
        fraction.truncate(places);
        if up {
            let mut carry = true;
            for digit in fraction.iter_mut().rev().chain(whole.iter_mut().rev()) {
                if !carry {
                    break;
                }
                if *digit == b'9' {
                    *digit = b'0';
                } else {
                    *digit += 1;
                    carry = false;
                }
            }
            if carry {
                whole.insert(0, b'1');
            }
        }
    }
    while fraction.last() == Some(&b'0') {
        fraction.pop();
    }
    let whole = String::from_utf8(whole).unwrap_or_default();
    let whole = whole.trim_start_matches('0');
    (
        if whole.is_empty() {
            "0".into()
        } else {
            whole.into()
        },
        String::from_utf8(fraction).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_intl_writes_them() {
        let cases = [
            (0.0, "0"),
            (1.5, "1.5"),
            (1234.5678, "1,234.568"),
            (1234567.891, "1,234,567.891"),
            (-1234.5, "-1,234.5"),
            (0.0005, "0.001"),
            (1.0005, "1.001"),
            (0.1245, "0.125"),
            (999.9995, "1,000"),
            (5e-7, "0"),
            (-0.0001, "-0"),
            (-0.0, "-0"),
            (1e21, "1,000,000,000,000,000,000,000"),
            (f64::INFINITY, "∞"),
            (f64::NAN, "NaN"),
        ];
        for (value, said) in cases {
            assert_eq!(EN_GB.number(value), said, "{value}");
        }
    }

    #[test]
    fn plurals_read_the_count_as_written() {
        for (count, form) in [
            (1.0, Plural::One),
            (-1.0, Plural::One),
            (1.0001, Plural::One),
            (0.9995, Plural::One),
            (1.0005, Plural::Other),
            (0.0, Plural::Other),
            (1.5, Plural::Other),
            (f64::NAN, Plural::Other),
        ] {
            assert_eq!(EN_GB.plural(count), form, "{count}");
        }
    }

    #[test]
    fn lists_join_as_intl_does() {
        assert_eq!(EN_GB.list::<&str>(&[], ListType::Conjunction), "");
        assert_eq!(EN_GB.list(&["a"], ListType::Conjunction), "a");
        assert_eq!(EN_GB.list(&["a", "b"], ListType::Conjunction), "a and b");
        assert_eq!(
            EN_GB.list(&["a", "b", "c"], ListType::Disjunction),
            "a, b or c"
        );
        assert_eq!(EN_GB.list(&["a", "b", "c"], ListType::Unit), "a, b, c");
    }
}
