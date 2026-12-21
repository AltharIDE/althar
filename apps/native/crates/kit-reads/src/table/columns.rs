//! `thread/Table/columns.ts`: how a table of data's columns are laid out, from its head and the rows read so far: each
//! as wide as its longest value, within bounds, so it keeps that width as more rows come; and numbers to the right,
//! where every value a column holds is one, lined up by digit.

use std::sync::LazyLock;

use regex::Regex;

use super::ColumnAlign;

/// A number as a table of data writes one: signed, grouped by commas, with a fraction, an exponent, a currency or a
/// percent.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[-+]?[$€£¥]?(?:\d{1,3}(?:,\d{3})+|\d+)?(?:\.\d+)?(?:[eE][-+]?\d+)?%?$")
        .expect("a number's pattern")
});

/// Whether a value reads as a number.
pub fn is_number(value: &str) -> bool {
    value.chars().any(|c| c.is_ascii_digit()) && NUMBER.is_match(value.trim())
}

/// The columns of a table of data: each one's width, in characters, and how each sits.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns {
    pub widths: Vec<f32>,
    pub align: Vec<Option<ColumnAlign>>,
}

/// The columns of a table with this head and these rows, as many as its widest row has: each as wide as its longest
/// value in characters, at least `least` and at most `most`.
pub fn columns_of(head: &[String], rows: &[Vec<String>], least: usize, most: usize) -> Columns {
    let count = rows.iter().map(Vec::len).fold(head.len(), usize::max);
    let mut columns = Columns {
        widths: Vec::with_capacity(count),
        align: Vec::with_capacity(count),
    };
    // a value's length as JavaScript counts it, in UTF-16 units
    let length = |value: &str| value.encode_utf16().count();
    for j in 0..count {
        let mut longest = head.get(j).map_or(0, |h| length(h));
        let (mut numbers, mut words) = (0, 0);
        for row in rows {
            let value = row.get(j).map_or("", String::as_str);
            longest = longest.max(length(value));
            if value.trim().is_empty() {
                continue;
            }
            if is_number(value) {
                numbers += 1;
            } else {
                words += 1;
            }
        }
        let figures = numbers > 0 && words == 0;
        // Numbers to the right have their figures set each as wide as the widest, a little more than a character: one
        // more.
        let width = (longest + usize::from(figures)).clamp(least, most);
        columns.widths.push(width as f32);
        columns.align.push(figures.then_some(ColumnAlign::Right));
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_as_a_table_of_data_writes_them() {
        for number in ["1", "-2.5", "1,234,567", "$3.20", "12%", "1e-3", " 42 "] {
            assert!(is_number(number), "{number}");
        }
        for word in ["", "abc", "1,23", "v1", "-", "1 min"] {
            assert!(!is_number(word), "{word}");
        }
    }

    #[test]
    fn sizes_each_column_by_its_longest_value_within_bounds() {
        let head = vec!["id".to_owned(), "amount".to_owned(), "reason".to_owned()];
        let rows = vec![
            vec!["re_1".to_owned(), "0.99".to_owned(), "a".repeat(60)],
            vec!["re_2".to_owned(), "37.99".to_owned()],
        ];
        let columns = columns_of(&head, &rows, 4, 40);
        assert_eq!(columns.widths, vec![4., 7., 40.]);
        assert_eq!(columns.align, vec![None, Some(ColumnAlign::Right), None]);
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn reads_numbers_as_a_table_of_data_writes_them_all_forms() {
        for one in [
            "14",
            "-3",
            "+2.5",
            "1,204.50",
            "$1,204.50",
            "€12",
            "12%",
            "1e-9",
            ".5",
            " 42 ",
        ] {
            assert!(is_number(one), "{one}");
        }
    }

    #[test]
    fn reads_no_other_values_as_numbers() {
        for one in [
            "",
            "-",
            "$",
            "2026-11-02",
            "12:30",
            "1,2",
            "v2",
            "N/A",
            "0x1F",
            "12 KB",
        ] {
            assert!(!is_number(one), "{one}");
        }
    }

    #[test]
    fn makes_each_column_as_wide_as_its_longest_value_within_bounds() {
        let rows = vec![
            strings(&["1", "requested_by_customer"]),
            strings(&["2", &"x".repeat(90)]),
        ];
        let columns = columns_of(&strings(&["id", "reason"]), &rows, 4, 40);
        assert_eq!(columns.widths, vec![4., 40.]);
    }

    #[test]
    fn puts_a_column_to_the_right_only_where_every_value_is_a_number_blanks_aside() {
        let rows = vec![
            strings(&["2026-11-02", "$1,204.50", "14", ""]),
            strings(&["2026-11-03", "$880.00", "none", ""]),
            strings(&["2026-11-04", "", "2", ""]),
        ];
        let head = strings(&["day", "amount", "refunds", "note"]);
        let columns = columns_of(&head, &rows, 0, usize::MAX);
        assert_eq!(
            columns.align,
            vec![None, Some(ColumnAlign::Right), None, None]
        );
    }

    #[test]
    fn gives_a_column_of_numbers_a_character_more_than_its_longest() {
        let rows = vec![strings(&["1234567", "Ada Lovelace"])];
        let columns = columns_of(&strings(&["n", "name"]), &rows, 4, 40);
        assert_eq!(columns.widths, vec![8., 12.]);
    }

    #[test]
    fn has_as_many_columns_as_its_widest_row_past_its_head() {
        let rows = vec![strings(&["1", "two", "3"])];
        let columns = columns_of(&strings(&["a"]), &rows, 0, usize::MAX);
        assert_eq!(columns.widths.len(), 3);
        assert_eq!(
            columns.align,
            vec![Some(ColumnAlign::Right), None, Some(ColumnAlign::Right)]
        );
    }
}
