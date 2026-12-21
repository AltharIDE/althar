//! What a task came to, as its Outputs page tells it (`shared/tasks/outcome.ts`): what it is, in the words its pull
//! request says it. Here, the part that says what it is apart from the rest ([`split_story`]).
//!
//! Not ported yet: `outcomeOf`, which stands on the thread's evidence (`shared/thread/evidence`), the contract's
//! `screenshotsNow` and the thread snapshot; it follows with the Outputs page.

/// What it is: its first paragraph, which says so, and the rest after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    pub lede: String,
    pub rest: String,
}

/// Past this, a first paragraph is cut after a few sentences: about what three lines hold.
const LONG: usize = 320;
const LEDE: usize = 260;

/// A string's length as JavaScript counts it.
fn len16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.split(/\n\s*\n/)`: at each run of whitespace holding a blank line, from its first newline to its last.
fn paragraphs(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'\n' {
            at += 1;
            continue;
        }
        // The whitespace run after this newline, and the last newline in it.
        let mut end = at + 1;
        let mut last = None;
        for (offset, one) in text[at + 1..].char_indices() {
            if !one.is_whitespace() {
                break;
            }
            if one == '\n' {
                last = Some(at + 1 + offset);
            }
            end = at + 1 + offset + one.len_utf8();
        }
        let _ = end;
        match last {
            Some(last) => {
                parts.push(&text[from..at]);
                from = last + 1;
                at = last + 1;
            }
            None => at += 1,
        }
    }
    parts.push(&text[from..]);
    parts
}

/// `/^\s*#{1,6}\s/`: a heading over it says what part it is, not what it is.
fn is_heading(part: &str) -> bool {
    let trimmed = part.trim_start();
    let hashes = trimmed.chars().take_while(|one| *one == '#').count();
    (1..=6).contains(&hashes)
        && trimmed[hashes..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
}

/// `/^\s*[-*] /`: a list from the start.
fn is_list(part: &str) -> bool {
    let trimmed = part.trim_start();
    trimmed.starts_with("- ") || trimmed.starts_with("* ")
}

/// `line.replace(/^\s*[-*] /, '')`.
fn without_bullet(line: &str) -> &str {
    let trimmed = line.trim_start();
    trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .unwrap_or(line)
}

/// `text.split(/(?<=[.!?])\s+(?=[A-Z“"(])/)`.
fn sentences(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut previous: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, one)) = chars.next() {
        if one.is_whitespace() && previous.is_some_and(|before| matches!(before, '.' | '!' | '?')) {
            let mut end = at + one.len_utf8();
            while let Some(&(next, more)) = chars.peek() {
                if !more.is_whitespace() {
                    break;
                }
                end = next + more.len_utf8();
                chars.next();
            }
            if text[end..]
                .chars()
                .next()
                .is_some_and(|next| next.is_ascii_uppercase() || matches!(next, '“' | '"' | '('))
            {
                parts.push(&text[from..at]);
                from = end;
            }
            previous = None;
            continue;
        }
        previous = Some(one);
    }
    parts.push(&text[from..]);
    parts
}

/// Its first paragraph, and the rest. A first paragraph that runs long gives its first sentences, the rest following them.
pub fn split_story(text: &str) -> Story {
    let parts = paragraphs(text.trim());
    // A heading over it says what part it is, not what it is.
    let at = parts.iter().position(|part| !is_heading(part));
    let first = at.map_or("", |at| parts[at]);
    let rest: Vec<&str> = parts
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != at)
        .map(|(_, part)| *part)
        .collect();
    // A list from the start: its first item says what it is.
    if is_list(first) {
        let mut lines = first.split('\n');
        let head = lines.next().unwrap_or("");
        let tail = lines.collect::<Vec<_>>().join("\n");
        let mut all = vec![tail.as_str()];
        all.extend(rest.iter().copied());
        return Story {
            lede: without_bullet(head).to_string(),
            rest: all.join("\n\n").trim().to_string(),
        };
    }
    if len16(first) > LONG {
        let mut said = sentences(first).into_iter();
        let mut lede = said.next().unwrap_or("").to_string();
        let mut left: Vec<&str> = said.collect();
        while !left.is_empty() && len16(&lede) + len16(left[0]) < LEDE {
            lede = format!("{lede} {}", left.remove(0));
        }
        let joined = left.join(" ");
        let mut all = vec![joined.as_str()];
        all.extend(rest.iter().copied());
        return Story {
            lede,
            rest: all.join("\n\n").trim().to_string(),
        };
    }
    Story {
        lede: first.to_string(),
        rest: rest.join("\n\n").trim().to_string(),
    }
}
