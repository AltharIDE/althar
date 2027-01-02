//! Markdown, as it is written here.

use althar_kit::js::trim;

use super::{plain_breaks, without_trailing_breaks};

/// The longest run of backticks in text.
fn longest_run(text: &str) -> usize {
    let runs = text.split(|c| c != '`').map(str::len);
    runs.max().unwrap_or_default()
}

/// A code span, fenced by more backticks than the code holds in a row.
pub(super) fn code_span(code: &str) -> String {
    let longest = longest_run(code);
    let fence = "`".repeat(longest + 1);
    if longest == 0 {
        format!("{fence}{code}{fence}")
    } else {
        format!("{fence} {code} {fence}")
    }
}

/// A fenced code block, with its language when it has one.
pub(super) fn code_block(code: &str, language: &str) -> String {
    let fence = "`".repeat(longest_run(code).max(2) + 1);
    let code = plain_breaks(code);
    format!(
        "{fence}{language}\n{}\n{fence}",
        without_trailing_breaks(&code)
    )
}

/// Emphasis around text, with its spaces outside, where Markdown needs them.
pub(super) fn wrap(text: &str, mark: &str) -> String {
    let core = trim(text);
    if core.is_empty() {
        return text.to_owned();
    }
    let (lead, rest) = text.split_once(core).unwrap_or(("", ""));
    format!("{lead}{mark}{core}{mark}{rest}")
}

/// Text under a list marker: its first line after the marker, the rest lined up with it.
pub(super) fn under(marker: &str, text: &str) -> String {
    let indent = " ".repeat(marker.len());
    let line = |(index, line): (usize, &str)| match (index, line) {
        (0, line) => format!("{marker}{line}"),
        (_, "") => String::new(),
        (_, line) => format!("{indent}{line}"),
    };
    let lines: Vec<String> = text.split('\n').enumerate().map(line).collect();
    lines.join("\n")
}

/// Text as a quote.
pub(super) fn quoted(text: &str) -> String {
    let line = |line: &str| match line {
        "" => ">".to_owned(),
        line => format!("> {line}"),
    };
    let lines: Vec<String> = text.split('\n').map(line).collect();
    lines.join("\n")
}

/// Markdown with each `|` escaped where it isn't already, so it stays in its table cell and reads as it would outside one. A
/// `|` after an odd run of backslashes is escaped already; after an even run, the backslashes escape each other, and the `|`
/// would end the cell.
fn pipes_escaped(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut slashes = 0;
    for c in markdown.chars() {
        if c == '|' && slashes % 2 == 0 {
            out.push('\\');
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out
}

/// A table cell's text on one line.
fn one_line(cell: &str) -> String {
    let parts = cell.split('\n').map(trim).filter(|part| !part.is_empty());
    pipes_escaped(&parts.collect::<Vec<_>>().join(" "))
}

/// A table, its first row the header, as Markdown has to have one.
pub(super) fn table(rows: &[Vec<String>]) -> String {
    let width = rows.iter().map(Vec::len).max().unwrap_or_default();
    let row = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let line = |cells: &Vec<String>| {
        let cell = |at: usize| cells.get(at).map(|cell| one_line(cell)).unwrap_or_default();
        row((0..width).map(cell).collect())
    };
    let mut lines: Vec<String> = rows.iter().map(line).collect();
    if !lines.is_empty() {
        lines.insert(1, row(vec!["---".to_owned(); width]));
    }
    lines.join("\n")
}
