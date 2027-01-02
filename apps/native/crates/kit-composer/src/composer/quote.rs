//! `composer/Composer/quote.ts`: words an agent said, quoted in a composer. Markdown's quote, each line after `>`, on
//! lines of their own ahead of the caret, a blank line between them and the person's words, and the caret on a line
//! after them. Put in from outside the field, a quote is a step of its own, which Undo takes back whole.

use super::history::{ComposerHistory, ComposerWords};

/// Words as Markdown quotes them: each line after `> `, an empty one a bare `>`.
pub fn as_quote(words: &str) -> String {
    words
        .split('\n')
        .map(|line| match line.trim().is_empty() {
            true => ">".to_string(),
            false => format!("> {line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The words with a quote put in ahead of the caret, a blank line before it where words are, and the caret on the
/// line after it, before what followed. Words selected stay, after it; spaces at the join go.
pub fn with_quote(words: &ComposerWords, quote: &str) -> ComposerWords {
    let at = words.start.min(words.end).min(words.text.len());
    let before = words.text[..at].trim_end_matches([' ', '\t']);
    let after = words.text[at..].trim_start_matches([' ', '\t']);
    let gap = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let head = format!("{before}{gap}{}\n\n", as_quote(quote));
    ComposerWords::at(format!("{head}{after}"), head.len())
}

/// A quote put in from outside the field: ahead of the caret where its history last knew it in these words, else
/// after them all, as a step of its own that Undo takes back whole.
pub fn quote_into(history: &mut ComposerHistory, text: &str, quote: &str) -> ComposerWords {
    let before = match history.known() {
        Some(known) if known.text == text => known.clone(),
        _ => ComposerWords::caret_at_end(text),
    };
    let after = with_quote(&before, quote);
    history.wrote(before, after.clone(), None);
    after
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/Composer/quote.test.ts`.

    use gpui_kit::App;

    use super::*;

    fn with_app(f: impl FnOnce(&mut App)) {
        crate::harness::app().update(f);
    }
    use crate::composer::history::ComposerTyping;

    fn caret(text: &str) -> ComposerWords {
        ComposerWords::caret_at_end(text)
    }

    #[test]
    fn each_line_after_a_quote_mark_an_empty_one_a_bare_mark() {
        assert_eq!(as_quote("One.\n\nTwo."), "> One.\n>\n> Two.");
        assert_eq!(as_quote("```\ncode\n```"), "> ```\n> code\n> ```");
    }

    #[test]
    fn alone_in_an_empty_composer_the_caret_under_it() {
        assert_eq!(
            with_quote(&caret(""), "It retries twice."),
            caret("> It retries twice.\n\n")
        );
    }

    #[test]
    fn a_blank_line_after_the_words_before_the_caret_and_before_those_after() {
        assert_eq!(
            with_quote(&caret("Thanks."), "It retries."),
            caret("Thanks.\n\n> It retries.\n\n")
        );
        for text in ["Thanks. ", "Thanks.\n", "Thanks.\n\n"] {
            assert_eq!(
                with_quote(&caret(text), "It retries.").text,
                "Thanks.\n\n> It retries.\n\n"
            );
        }
        let head = "Thanks.\n\n> It retries.\n\n";
        assert_eq!(
            with_quote(&ComposerWords::at("Thanks. Yes, do.", 8), "It retries."),
            ComposerWords::at(format!("{head}Yes, do."), head.len())
        );
    }

    #[test]
    fn under_a_quote_taken_before_it() {
        let first = with_quote(&caret(""), "One.");
        assert_eq!(with_quote(&first, "Two.").text, "> One.\n\n> Two.\n\n");
    }

    #[test]
    fn ahead_of_words_selected_keeping_them() {
        let put = with_quote(
            &ComposerWords {
                text: "Keep this.".into(),
                start: 0,
                end: 4,
            },
            "It retries.",
        );
        assert_eq!(put, ComposerWords::at("> It retries.\n\nKeep this.", 15));
    }

    #[test]
    fn from_outside_the_field_where_the_caret_last_was_and_undo_takes_it_back_whole() {
        with_app(|cx| {
            let mut history = ComposerHistory::default();
            history.wrote(
                caret(""),
                caret("Yes. Do it."),
                Some(ComposerTyping::Insert),
            );
            history.wrote(
                ComposerWords::at("Yes. Do it.", 4),
                ComposerWords::at("Yes. Do it.", 4),
                None,
            );
            let put = quote_into(&mut history, "Yes. Do it.", "It retries.");
            assert_eq!(put.text, "Yes.\n\n> It retries.\n\nDo it.");
            assert_eq!(history.known(), Some(&put));
            let mut now = None;
            assert!(history.undo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.clone().unwrap(), ComposerWords::at("Yes. Do it.", 4));
            assert!(history.redo(
                Some(&mut |words: &ComposerWords| now = Some(words.clone())),
                cx
            ));
            assert_eq!(now.unwrap(), put);
        });
    }

    #[test]
    fn after_the_words_where_the_history_knows_other_words_or_none() {
        let mut fresh = ComposerHistory::default();
        assert_eq!(
            quote_into(&mut fresh, "Changed elsewhere.", "It retries.").text,
            "Changed elsewhere.\n\n> It retries.\n\n"
        );
        let mut stale = ComposerHistory::default();
        stale.wrote(
            caret(""),
            ComposerWords::at("Before", 2),
            Some(ComposerTyping::Insert),
        );
        assert_eq!(
            quote_into(&mut stale, "Before, and after", "It retries.").text,
            "Before, and after\n\n> It retries.\n\n"
        );
    }
}
