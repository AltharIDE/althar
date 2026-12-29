//! What every code host shares of who a comment speaks to and who made a commit (`Hosting.mentions`, `CodeHost::made_by`):
//! a mention is `@` and a handle, at the start of the words or after a space or punctuation, with none of a handle's letters
//! after it; what speaks to no one is left out, code, fenced or inline, and lines quoted from someone else.

use althar_kit::js::{is_space, trim};

use crate::model::Person;

/// A comment's words that speak: without its code, fenced or inline, and the lines it quotes.
fn spoken(body: &str) -> String {
    let text = without_fences(body);
    let mut said = String::with_capacity(text.len());
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            said.push('\n');
        }
        // A backtick with no other after it on its line is a letter like any.
        let mut rest = line;
        while let Some((before, from)) = rest.split_once('`') {
            said.push_str(before);
            match from.split_once('`') {
                Some((_, after)) => rest = after,
                None => {
                    said.push('`');
                    rest = from;
                }
            }
        }
        said.push_str(rest);
    }
    let speaks = |line: &&str| !line.trim_start_matches(is_space).starts_with('>');
    said.split('\n')
        .filter(speaks)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The fence a line opens or closes, where it is one: three of its marks, after no more than spaces.
fn fence(line: &str) -> Option<&'static str> {
    let line = line.trim_start_matches([' ', '\t']);
    ["```", "~~~"]
        .into_iter()
        .find(|mark| line.starts_with(mark))
}

/// A text without its fenced code: from a line that opens a fence to the end of the next that closes it. One never closed is
/// text.
fn without_fences(body: &str) -> String {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut said: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        let closed = fence(line).and_then(|mark| {
            let after = lines.iter().skip(at + 1);
            after
                .enumerate()
                .find(|(_, line)| fence(line) == Some(mark))
        });
        match closed {
            Some((more, _)) => {
                // What is around the fence is on lines of its own still.
                said.push("");
                at += more + 2;
            }
            None => {
                said.push(line);
                at += 1;
            }
        }
    }
    said.join("\n")
}

/// A handle's letters.
fn letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

/// Whether words mention `handle`, in any case: `@handle`, at their start or after anything but a handle's letters, `@`, `/`
/// or a dot (an address, a path), and followed by none of a handle's letters, nor a dot before one (`@john` isn't in
/// `@john.smith`). A sentence's full stop after it is no letter of it.
pub fn mentioned(body: &str, handle: &str) -> bool {
    let handle = folded(trim(handle));
    if handle.is_empty() {
        return false;
    }
    let said: Vec<char> = folded(&spoken(body)).chars().collect();
    let wanted: Vec<char> = std::iter::once('@').chain(handle.chars()).collect();
    let mentions = |at: usize, seen: &[char]| {
        let before = at.checked_sub(1).and_then(|at| said.get(at)).copied();
        let mut after = said.iter().skip(at + wanted.len()).copied();
        let next = after.next();
        seen == wanted
            && !before.is_some_and(|c| letter(c) || matches!(c, '@' | '/' | '.' | '`'))
            && !next.is_some_and(letter)
            && !(next == Some('.') && after.next().is_some_and(letter))
    };
    let mut places = said.windows(wanted.len()).enumerate();
    places.any(|(at, seen)| mentions(at, seen))
}

/// Text as a pattern that ignores case compares it: each character its small one, where that is one character.
fn folded(text: &str) -> String {
    let small = |c: char| {
        let mut small = c.to_lowercase();
        match (small.next(), small.next()) {
            (Some(small), None) => small,
            _ => c,
        }
    };
    text.chars().map(small).collect()
}

/// Whether words mention `handle` quoted, as Bitbucket Data Center writes a name with spaces or dots: `@"jane.doe"`.
pub fn mentioned_quoted(body: &str, handle: &str) -> bool {
    let handle = trim(handle).to_lowercase();
    !handle.is_empty()
        && spoken(body)
            .to_lowercase()
            .contains(&format!("@\"{handle}\""))
}

/// A name a bot signs with on any host that has no other way to say so: `claude[bot]`.
pub fn bot_name(name: &str) -> bool {
    trim(name).to_ascii_lowercase().ends_with("[bot]")
}

/// A commit's author as git names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Author {
    /// Their name.
    pub name: String,
    /// Their address; empty where none is given.
    pub email: String,
}

/// A commit's author as git names them, where the host links them to no account: their address stands for the account, their
/// name for its login, and `bot` is the host's own reading of them.
pub fn author_as_committed(author: Author, bot: bool) -> Person {
    let Author { name, email } = author;
    Person {
        id: if email.is_empty() {
            name.clone()
        } else {
            email
        },
        login: name.clone(),
        name: Some(name),
        bot,
    }
}

/// A git person as `Name <address>` gives them, as Bitbucket Cloud says a commit's author.
pub fn author_from(raw: &str) -> Author {
    let raw = trim(raw);
    let said = raw.strip_suffix('>').and_then(|raw| {
        let (name, email) = raw.rsplit_once('<')?;
        // A line's end is no part of a name.
        let whole = !email.contains('>') && !name.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
        whole.then(|| (name.trim_end_matches(is_space), email))
    });
    let (name, email) = said.unwrap_or((raw, ""));
    Author {
        name: name.to_owned(),
        email: email.to_owned(),
    }
}
