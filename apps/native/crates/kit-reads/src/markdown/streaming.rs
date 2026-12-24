//! Markdown cut off mid-stream, as it can be shown without flickering (`thread/Markdown/streaming.ts`).
//!
//! Shown as it is, half-written markdown changes its mind as it grows: `**` shows as two stars until its word is
//! closed, a lone `-` under a line makes that line a heading for a moment, a table's first row is a paragraph of pipes
//! until the row under it arrives. So what would change its mind is held back until it can't, and a mark left open is
//! closed for now, so a word shows bold as it is written. Inside a code fence left open nothing is changed: it is read
//! as code to the end, as it will be.

/// The run of backticks or tildes a line opens or shuts a fence with: up to three spaces in, three or more.
fn fence(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = rest.len() - rest.trim_start_matches(mark).len();
    (run >= 3).then(|| &rest[..run])
}

/// Whether the text ends inside a code fence that hasn't closed.
pub fn in_open_fence(text: &str) -> bool {
    let mut open: Option<&str> = None;
    for line in text.split('\n') {
        let Some(fence) = fence(line) else { continue };
        match open {
            None => open = Some(fence),
            Some(was) => {
                if fence.as_bytes()[0] == was.as_bytes()[0]
                    && fence.len() >= was.len()
                    && line.trim() == fence
                {
                    open = None;
                }
            }
        }
    }
    open.is_some()
}

/// A line that is all it takes to start something, or that could still become one: held back until the next starts.
fn unsure(line: &str) -> bool {
    let said = line.trim();
    if said.is_empty() {
        return false;
    }
    // A list's marker, a quote's, a heading's, alone.
    let digits = said.trim_start_matches(|c: char| c.is_ascii_digit());
    let marker = matches!(said, "-" | "*" | "+" | ">")
        || (digits.len() < said.len() && matches!(digits, "" | "." | ")"))
        || (said.len() <= 6 && said.bytes().all(|c| c == b'#'));
    // A rule or a heading's underline, which could make the line before it a heading.
    let rule = said.chars().all(|c| matches!(c, '-' | '=' | '*' | '_'));
    marker || rule || opens_fence(line)
}

/// A fence's first line, its language still coming: a backtick or a tilde up to three spaces in, and no space after.
fn opens_fence(line: &str) -> bool {
    let rest = line.trim_start_matches(' ');
    let Some(mark) = rest.chars().next().filter(|c| matches!(c, '`' | '~')) else {
        return false;
    };
    let after = rest.trim_start_matches(mark);
    line.len() - rest.len() <= 3 && !after.contains(|c: char| c == '`' || c.is_whitespace())
}

fn table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// The marks left open in a paragraph, in the order they were opened (`**`, `*` and `~~` outside code, and a code
/// span's backticks), and how long the last is where nothing comes after it yet: it is dropped rather than closed.
fn open_marks(text: &str) -> (Vec<&str>, usize) {
    let bytes = text.as_bytes();
    let mut marks: Vec<(&str, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => {
                // The character it escapes, whole.
                at += 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            b'`' => {
                let run = text[at..].len() - text[at..].trim_start_matches('`').len();
                let mark = &text[at..at + run];
                match text[at + run..].find(mark) {
                    Some(close) => {
                        at += run + close + run;
                        continue;
                    }
                    None => {
                        marks.push((mark, at));
                        break;
                    }
                }
            }
            b'*' | b'~' if bytes.get(at + 1) == Some(&bytes[at]) => {
                let two = &text[at..at + 2];
                match marks.last() {
                    Some((mark, _)) if *mark == two => {
                        marks.pop();
                    }
                    _ => marks.push((two, at)),
                }
                at += 2;
                continue;
            }
            b'*' => {
                // A list's marker isn't emphasis, however far in; nor is a star with space after it.
                let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
                let marker = text[line..at].trim().is_empty();
                let spaced = (text[at + 1..].chars().next()).is_none_or(char::is_whitespace);
                if marks.last().is_some_and(|(mark, _)| *mark == "*") {
                    marks.pop();
                } else if !marker && !spaced {
                    marks.push((&text[at..at + 1], at));
                }
            }
            _ => {}
        }
        at += 1;
    }
    let dangling = (marks.last())
        .filter(|(mark, at)| at + mark.len() == text.len())
        .map_or(0, |(mark, _)| mark.len());
    if dangling > 0 {
        marks.pop();
    }
    (marks.into_iter().map(|(mark, _)| mark).collect(), dangling)
}

/// The text with a link still being written at its end cut to its words: `[words`, `[words]` and `[words](address` show
/// their words, and the address waits until it closes. Read in one pass, however many brackets a line has.
fn without_open_link(text: &str) -> String {
    let last_paren = text.rfind(')');
    let line = text.rfind('\n').map_or(0, |end| end + 1);
    let mut from = line;
    while let Some(at) = text[from..].find('[').map(|found| from + found) {
        let Some(close) = text[at + 1..].find(']').map(|found| at + 1 + found) else {
            return format!("{}{}", &text[..at], &text[at + 1..]);
        };
        // Its words closed, at the very end or with an address opened after them that hasn't closed.
        let opened = text.as_bytes().get(close + 1) == Some(&b'(')
            && last_paren.is_none_or(|last| last < close + 2);
        if close == text.len() - 1 || opened {
            return format!("{}{}", &text[..at], &text[at + 1..close]);
        }
        // Every `[` before this `]` closes on it: the next to try is after it.
        from = close + 1;
    }
    text.to_owned()
}

/// Markdown cut off mid-stream, as it can be shown now: what would change its mind held back, what is open closed for
/// now.
pub fn streamable(text: &str) -> String {
    if in_open_fence(text) {
        // Only the fence's first line, its language still coming, or a line that may be its close, half-written, waits.
        let start = text.rfind('\n').map_or(0, |cut| cut + 1);
        let end = &text[start..];
        if !in_open_fence(&text[..start]) {
            return text[..start.saturating_sub(1)].to_owned();
        }
        let mark = end.trim();
        let shuts = opens_fence(end.trim_end())
            && mark.trim_start_matches(['`', '~']).is_empty()
            && !(mark.contains('`') && mark.contains('~'));
        return if shuts { &text[..start] } else { text }.to_owned();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last().is_some_and(|end| unsure(end)) {
        lines.pop();
    }
    // The lines a table is still being started with wait until the rule under its first one is written: a line after it,
    // and it is sure, a table or not.
    // Cut just after a row's end, the line after it is there and empty: it says no more of the table than the row did
    // (the web's shows a first row's pipes for that moment, and takes them back).
    let ended = usize::from(lines.len() > 1 && lines.last() == Some(&""));
    let rows = (lines[..lines.len() - ended].iter().rev())
        .take_while(|line| table_row(line))
        .count();
    if (1..3 - ended).contains(&rows) {
        lines.truncate(lines.len() - ended - rows);
    }
    let sure = lines.join("\n");
    // The paragraph being written: marks open in it are closed for now.
    let start = sure.rfind("\n\n").map_or(0, |blank| blank + 2);
    let paragraph = &sure[start..];
    if table_row(paragraph) || paragraph.starts_with("    ") || paragraph.starts_with('\t') {
        return sure;
    }
    let linked = without_open_link(paragraph);
    let (marks, dangling) = open_marks(&linked);
    let mut shown = sure[..start].to_owned();
    // A mark closes after a word, never after the space that follows one, where it would be a star (the web's shows it as
    // one until the next word).
    let said = &linked[..linked.len() - dangling];
    let word = said.trim_end_matches(' ');
    let word = if marks.is_empty() { said } else { word };
    shown.push_str(word);
    shown.extend(marks.iter().rev().copied());
    shown.push_str(&said[word.len()..]);
    shown
}

/// The web's tests (`tests/thread/Markdown/MarkdownStreaming.test.tsx`).
#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn shows(cases: &[(&str, &str)]) {
        for (text, shown) in cases {
            assert_eq!(streamable(text), *shown, "{text:?}");
        }
    }

    #[test]
    fn holds_back_a_line_that_is_only_the_start_of_something() {
        for start in ["-", "- ", "1.", "12", "##", ">", "---", "```ts"] {
            assert_eq!(streamable(&format!("Intro\n{start}")), "Intro", "{start:?}");
        }
        // Once it says something, it shows.
        shows(&[("Intro\n- a", "Intro\n- a")]);
    }

    #[test]
    fn closes_a_mark_left_open_for_now_and_drops_one_with_nothing_after_it_yet() {
        shows(&[
            ("A **bold wo", "A **bold wo**"),
            ("A *soft wo", "A *soft wo*"),
            // Cut after a space, it closes on the word before it.
            ("A **bold ", "A **bold** "),
            ("A *soft and **bold ", "A *soft and **bold*** "),
            ("A ~~gone", "A ~~gone~~"),
            ("Run `bun te", "Run `bun te`"),
            ("A **", "A "),
            ("**Done** and **more", "**Done** and **more**"),
            // A list's star isn't emphasis, nor is a star with space after it, nor one in code.
            ("- a\n* b", "- a\n* b"),
            ("2 * 3 is", "2 * 3 is"),
            ("`a*b` and c", "`a*b` and c"),
            ("An \\*escaped star", "An \\*escaped star"),
            // Beside characters of more than a byte.
            ("Está **más cl", "Está **más cl**"),
            ("An \\é and *so", "An \\é and *so*"),
        ]);
    }

    #[test]
    fn shows_a_links_words_until_its_address_closes() {
        shows(&[
            ("See [the docs](https://exa", "See the docs"),
            ("See [the do", "See the do"),
            (
                "See [the docs](https://example.com) now",
                "See [the docs](https://example.com) now",
            ),
        ]);
    }

    #[test]
    fn holds_a_table_back_until_the_rule_under_its_first_row_arrives() {
        let ruled = "Cases:\n\n| Case | First |\n| --- | --- |\n";
        let rowed = format!("{ruled}| Not lim");
        shows(&[
            ("Cases:\n\n| Case | First |", "Cases:\n"),
            // Its first row ended, and nothing of the next yet.
            ("Cases:\n\n| Case | First |\n", "Cases:\n"),
            ("Cases:\n\n| Case | First |\n| --- | -", "Cases:\n"),
            // A line left empty after it, and it is no table.
            (
                "Cases:\n\n| Case | First |\n\n",
                "Cases:\n\n| Case | First |\n\n",
            ),
            (ruled, ruled),
            (&rowed, &rowed),
        ]);
    }

    #[test]
    fn leaves_a_code_fence_still_open_as_it_is_but_for_a_line_that_may_be_its_close() {
        assert!(in_open_fence("```ts\nconst a = 1"));
        assert!(!in_open_fence("```ts\nconst a = 1\n```\n"));
        assert!(in_open_fence("~~~\n```\n"));
        shows(&[
            ("```ts\nconst a = **b", "```ts\nconst a = **b"),
            ("```ts\nconst a = 1\n``", "```ts\nconst a = 1\n"),
        ]);
    }

    #[test]
    fn reads_a_long_line_of_brackets_at_once_as_it_reads_a_short_one() {
        assert_eq!(
            streamable(&format!("See {}", "[a".repeat(20_000))),
            format!("See a{}", "[a".repeat(19_999))
        );
        assert_eq!(streamable(&"[](".repeat(20_000)), "");
    }

    #[test]
    fn every_cut_of_an_answer_can_be_shown() {
        let answer = "It doesn't: the *wait* lives — in memory.\n\n1. A column `reset_at`.\n2. **Follow.ts** writes it.\n   - and clears it\n\n```ts\nconst a = 1\n```\n\n| Case | First |\n| --- | --- |\n| Not | at once |\n\n> A quote, with a [link](https://example.com).\n\nThe end, *with feeling*.";
        for cut in (1..=answer.len()).filter(|cut| answer.is_char_boundary(*cut)) {
            streamable(&answer[..cut]);
        }
        assert_eq!(streamable(answer), answer);
    }
}
