//! The commands a line's substitutions run, and the line with what each one prints standing for it.

use super::names::stands_for;
use crate::effort::Effort;
use crate::js;

/// What a line's substitutions run, and the line without them.
pub(super) struct Substituted {
    /// The commands `$(…)`, backticks, `<(…)` and `>(…)` run, each a line of its own.
    pub scripts: Vec<String>,
    /// The line with each one's output standing for it, outside quotes, so it is read as words the shell expands.
    pub text: String,
    /// What its arithmetic expansions work out: each stands as `${ALTHAR_ARITH0}`, by its number, for `variants_of` to read
    /// once it knows what the line's variables hold.
    pub arithmetic: Vec<String>,
}

/// What a process substitution stands for once its command is read: a file descriptor's path.
const PROCESS_FILE: &str = "/dev/fd/63";

/// The place of the `)` that closes what opens just before `from`, past quotes and parentheses of its own; none where none does.
fn closing_of(text: &str, from: usize) -> Option<usize> {
    let mut depth = 1_usize;
    let mut quoted = false;
    let mut index = from;
    while let Some(c) = js::byte(text, index) {
        match c {
            b'\\' => index += 1,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'\'' => index = js::find_from(text, '\'', index + 1)?,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// A backtick's script, from past it, and where it closes, past what it escapes.
fn in_backticks(text: &str, from: usize) -> Option<(String, usize)> {
    let mut script = String::new();
    let mut chars = js::from(text, from).char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '`' => return Some((script, from + at)),
            '\\' => {
                let (_, next) = chars.next()?;
                if !"`$\\".contains(next) {
                    script.push('\\');
                }
                script.push(next);
            }
            c => script.push(c),
        }
    }
    None
}

/// The commands a line's substitutions run, `$(…)` and backticks, and the line with each one's output standing for it; or
/// why it can't be read so. For a trusted reader: each command is read as a line of its own.
pub(super) fn substitutions_in(text: &str, effort: &Effort) -> Result<Substituted, String> {
    let mut found = Substituted {
        scripts: Vec::new(),
        text: String::with_capacity(text.len()),
        arithmetic: Vec::new(),
    };
    let mut quoted = false;
    let mut index = 0;
    while let Some(c) = js::char_at(text, index) {
        let after = index + c.len_utf8();
        let next = js::byte(text, after);
        let script = match c {
            '\\' => {
                let to = after + js::char_at(text, after).map_or(0, char::len_utf8);
                found.text.push_str(js::slice(text, index, to));
                index = to;
                continue;
            }
            '\'' if !quoted => {
                let to = js::find_from(text, '\'', after).map_or(text.len(), |close| close + 1);
                found.text.push_str(js::slice(text, index, to));
                index = to;
                continue;
            }
            '$' if next == Some(b'(') && js::byte(text, after + 1) == Some(b'(') => {
                let end = closing_of(text, after + 1).filter(|end| {
                    effort.spend(end - index)
                        && js::byte(text, end - 1) == Some(b')')
                        && closing_of(text, after + 2) == Some(end - 1)
                });
                let Some(end) = end else {
                    return Err(
                        "Althar can't tell where this `$((…))` ends, and this role only reads."
                            .to_owned(),
                    );
                };
                let number = found.arithmetic.len();
                found.text.push_str(&format!("${{ALTHAR_ARITH{number}}}"));
                found
                    .arithmetic
                    .push(js::slice(text, after + 2, end - 1).to_owned());
                index = end + 1;
                continue;
            }
            // `<(…)` and `>(…)` run a command of their own too, which stands as a file: read like `$(…)`, never refused for being one.
            '<' | '>' if next == Some(b'(') && !quoted => {
                let Some(end) = closing_of(text, after + 1) else {
                    return Err("Althar can't tell where this process substitution ends, and this role only reads.".to_owned());
                };
                found
                    .scripts
                    .push(js::slice(text, after + 1, end).to_owned());
                found.text.push_str(PROCESS_FILE);
                index = end + 1;
                continue;
            }
            '$' if next == Some(b'(') => {
                let Some(end) = closing_of(text, after + 1) else {
                    return Err(
                        "Althar can't tell where this `$(…)` ends, and this role only reads."
                            .to_owned(),
                    );
                };
                index = end + 1;
                js::slice(text, after + 1, end).to_owned()
            }
            '`' => {
                let Some((script, end)) = in_backticks(text, after) else {
                    return Err(
                        "Althar can't tell where this backtick ends, and this role only reads."
                            .to_owned(),
                    );
                };
                index = end + 1;
                script
            }
            c => {
                if c == '"' {
                    quoted = !quoted;
                }
                found.text.push(c);
                index = after;
                continue;
            }
        };
        let stands = stands_for(&script, effort);
        if quoted {
            found.text.extend(["\"", stands, "\""]);
        } else {
            found.text.push_str(stands);
        }
        found.scripts.push(script);
    }
    Ok(found)
}
