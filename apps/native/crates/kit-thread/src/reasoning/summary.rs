//! `thread/Reasoning/summary`: what a thought is about, in a line: the heading it is under, or its first sentence.

/// A heading a line is, where it is one: `**Bold**` alone on its line (with or without a colon), or `# Heading`.
fn heading_in(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let whole = match trimmed.strip_suffix(':') {
        Some(rest) => rest.trim_end(),
        None => trimmed,
    };
    if whole.len() > 4 && whole.starts_with("**") && whole.ends_with("**") {
        let words = &whole[2..whole.len() - 2];
        return (!words.contains('*')).then_some(words);
    }
    let hashes = whole.bytes().take_while(|byte| *byte == b'#').count();
    let rest = &whole[hashes..];
    ((1..=6).contains(&hashes) && rest.starts_with(char::is_whitespace))
        .then(|| &rest[rest.chars().next().map_or(0, char::len_utf8)..])
}

/// The longest a line is before it is cut.
const LONG: usize = 90;

/// Words a thought opens with that say nothing.
const FILLER: [&str; 9] = [
    "okay",
    "ok",
    "alright",
    "all right",
    "so",
    "hmm",
    "now",
    "right",
    "well",
];

/// `text` without its markdown: code ticks, links' addresses, emphasis and heading marks; its spaces single.
fn plain(text: &str) -> String {
    // `[words](address)` is its words.
    let mut linked = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let found = after.find(']').and_then(|close| {
            let tail = &after[close + 1..];
            tail.starts_with('(')
                .then(|| tail.find(')').map(|end| (close, end)))
                .flatten()
        });
        match found {
            Some((close, end)) => {
                linked.push_str(&rest[..open]);
                linked.push_str(&after[..close]);
                rest = &after[close + 1 + end + 1..];
            }
            None => {
                linked.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    linked.push_str(rest);
    let bare: String = linked
        .chars()
        .filter(|one| !matches!(one, '`' | '*' | '_' | '~' | '#' | '>'))
        .collect();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line no longer than [`LONG`]: cut at a word where one is past its middle, with an ellipsis.
fn short(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= LONG {
        return line.to_owned();
    }
    let cut: String = chars[..LONG - 1].iter().collect();
    let kept = match cut.rfind(' ') {
        Some(space) if cut[..space].chars().count() > LONG / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    let kept = kept.trim_end_matches(|one: char| {
        one.is_whitespace() || matches!(one, ',' | ';' | ':' | '–' | '—' | '-')
    });
    format!("{kept}…")
}

/// The last heading a thought has written whole, as its line says it while it thinks.
pub fn heading_of(text: &str) -> Option<String> {
    text.split('\n')
        .rev()
        .filter_map(heading_in)
        .map(plain)
        .find(|words| !words.is_empty())
        .map(|words| short(&words))
}

/// `first` without the filler it opens with, where it does.
fn unfilled(first: &str) -> &str {
    // As long as `first`, which is cut by where it ends.
    let lower = first.to_ascii_lowercase();
    for filler in FILLER {
        let Some(rest) = lower.strip_prefix(filler) else {
            continue;
        };
        // `hmm+`: as many m as it has.
        let more = if filler == "hmm" {
            rest.bytes().take_while(|byte| *byte == b'm').count()
        } else {
            0
        };
        let rest = &rest[more..];
        let mark = rest
            .chars()
            .next()
            .filter(|one| matches!(one, ',' | '.' | ':' | '!'))
            .map_or(0, char::len_utf8);
        let after = &rest[mark..];
        let space = after.len() - after.trim_start().len();
        if space > 0 {
            return &first[filler.len() + more + mark + space..];
        }
    }
    first
}

/// What a thought was about, once it is over: its heading, or its first sentence.
pub fn thought_summary(text: &str) -> String {
    if let Some(heading) = heading_of(text) {
        return heading;
    }
    // Its first paragraph: up to a line that is empty.
    let trimmed = text.trim();
    let mut paragraph = Vec::new();
    for line in trimmed.split('\n') {
        if line.trim().is_empty() && !paragraph.is_empty() {
            break;
        }
        paragraph.push(line);
    }
    let first = plain(&paragraph.join("\n"));
    let first = unfilled(&first);
    // Its first sentence: up to the first `.`, `!` or `?` that ends a word.
    let mut sentence = first;
    for (at, one) in first.char_indices() {
        if matches!(one, '.' | '!' | '?') && at > 0 {
            let end = at + one.len_utf8();
            if first[end..].chars().next().is_none_or(char::is_whitespace) {
                sentence = &first[..end];
                break;
            }
        }
    }
    let said = short(sentence);
    let said = said.strip_suffix('.').unwrap_or(&said);
    let mut chars = said.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{heading_of, thought_summary};

    /// The Kelvin sign is a letter of three bytes, and of one in small letters.
    #[test]
    fn a_first_word_shorter_in_small_letters_is_said_whole() {
        assert_eq!(thought_summary("O\u{212a}, read it."), "O\u{212a}, read it");
        assert_eq!(thought_summary("OK, read it."), "Read it");
    }

    #[test]
    fn a_bold_line_or_a_heading_is_what_it_is_on() {
        assert_eq!(
            heading_of("**Reading the limiter**\n\nIt keys by partner."),
            Some("Reading the limiter".to_owned())
        );
        assert_eq!(heading_of("## Plan:\nfirst"), Some("Plan".to_owned()));
        assert_eq!(heading_of("just words"), None);
    }

    #[test]
    fn the_last_whole_heading_counts() {
        assert_eq!(
            heading_of("**One**\ntext\n**Two**\nmore"),
            Some("Two".to_owned())
        );
    }

    #[test]
    fn a_thought_with_no_heading_is_its_first_sentence_without_its_filler() {
        assert_eq!(
            thought_summary("Okay, the limiter keys by `partner`. Then it counts."),
            "The limiter keys by partner"
        );
    }

    #[test]
    fn a_long_sentence_is_cut_at_a_word() {
        let long = "the refund router was added after the limiter and never wrapped so every refund goes straight to the ledger without a count";
        let said = thought_summary(long);
        assert!(said.ends_with('…'));
        assert!(said.chars().count() <= 90);
        assert!(said.starts_with("The refund router"));
    }

    #[test]
    fn nothing_said_is_no_summary() {
        assert_eq!(thought_summary(""), "");
    }
}
