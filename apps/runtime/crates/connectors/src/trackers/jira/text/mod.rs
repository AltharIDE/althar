//! Jira's text, to Markdown and back. Jira Cloud writes descriptions and comments in the Atlassian Document Format (ADF), a
//! tree of JSON nodes; Jira Data Center in wiki markup. The model's text is Markdown, so an issue is read into it from
//! either, and a comment is written in whichever the edition takes. Each covers what issues and Althar's comments hold:
//! paragraphs, headings, emphasis, code, links, lists, quotes, rules, tables and mentions. Anything else keeps its text.
//!
//! Descriptions come from other people and are read in the runtime's own process, so every converter takes time in proportion
//! to its text, however odd the text: no search starts again from each of many openers, and nesting stops at `DEEPEST`
//! levels.

mod adf;
mod blocks;
mod inline;
mod wiki;
mod wiki_line;
mod written;

pub use adf::{AdfNode, adf_of, markdown_of_adf};
pub use wiki::{markdown_of_wiki, wiki_of};

/// How deep quotes, lists and emphasis nest before what is deeper is read as text.
const DEEPEST: usize = 16;

/// Text without the line breaks at its end.
fn without_trailing_breaks(text: &str) -> &str {
    text.trim_end_matches('\n')
}

/// Text with every line's end as `\n`.
fn plain_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// How long the odd texts are: a converter that went over one again from each of its marks would take minutes.
    const LONG: usize = 60_000;

    #[test]
    fn takes_time_in_proportion_to_a_text_however_odd() {
        let runs = |mark: &str| mark.repeat(LONG / mark.len());
        let counted = |made: fn(usize) -> String| (1..300).map(made).collect::<String>();
        let odd = [
            runs("*"),
            runs("*a "),
            runs("_a "),
            runs("-a "),
            runs("~~a "),
            format!("`{}", runs(" x")),
            format!("` {}b`", runs("a ")),
            counted(|at| format!("{} ", "`".repeat(at))),
            runs("["),
            runs("[a|"),
            runs("[~a"),
            runs("[a]("),
            runs("<http:"),
            format!("{{code:{}", runs("x")),
            runs("{code:a}"),
            runs("{quote}a"),
            runs("{{a"),
            runs("{a:"),
            runs("_*~"),
            format!("{}x{}", runs("*_"), runs("_*")),
            runs(">"),
            counted(|at| format!("{}- item\n", " ".repeat(at))),
            format!("#{}x", runs(" ")),
            format!("# x{}y", runs("#")),
            format!("{}x\ny", runs(" ")),
            format!("- a{}x", runs("\n")),
            format!("```\nx{}y\n```", runs("\n")),
            runs("```\nx\n```\n"),
            runs("|a|b|\n"),
            runs("- - - x\n"),
            runs("!a.b|"),
            runs("https://a.b "),
        ];
        for text in &odd {
            let began = Instant::now();
            markdown_of_wiki(text);
            wiki_of(text);
            adf_of(text);
            let took = began.elapsed();
            let start: String = text.chars().take(20).collect();
            assert!(took < Duration::from_secs(10), "{start}: {took:?}");
        }
    }
}
