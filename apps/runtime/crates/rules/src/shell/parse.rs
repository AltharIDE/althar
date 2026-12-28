//! A command line's commands as the shell runs them: each one's subshells and blocks, and a script handed to a shell read
//! as commands of its own.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::windows::{Script, windows_script};
use super::{SHELL_KEYWORDS, Separator, Words, is_redirect, name_of, split, unwrap};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};

patterns! {
    /// A function's name with its parentheses: `build()`.
    FUNCTION = new(r"^[\w.:-]+\(\)$");
    /// A shell, by its program's name.
    SHELL = new(r"^(ba|z|da|k)?sh$");
    /// The option that hands a shell a script: `-c`, `-lc`.
    HANDS_SCRIPT = new(r"^-[a-z]*c[a-z]*$");
}

/// A line's commands as the shell runs them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Parsed {
    /// Each command, as its words, in the order the shell would run them.
    pub commands: Vec<Words>,
    /// The text has parts the shell works out only when it runs: `$(…)`, backticks, `eval`.
    pub opaque: bool,
    /// For each command, the subshells it starts before it and ends after it, where a `cd` holds only inside.
    pub scopes: Vec<Scope>,
}

/// Whether a flag isn't set, and so isn't written.
fn is_not(flag: &bool) -> bool {
    !flag
}

/// What a command waits for of the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Joined {
    /// `&&`: that it succeeded.
    #[serde(rename = "&&")]
    And,
    /// `||`: that it failed.
    #[serde(rename = "||")]
    Or,
}

/// How a command runs: the subshells it starts and ends (`(cd x`, `ls)`, a script handed to a shell, a side of a pipe),
/// and whether it runs at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Scope {
    /// The subshells it starts before it.
    pub opens: usize,
    /// The subshells it ends after it.
    pub closes: usize,
    /// It may keep its `cd` or not: zsh runs a pipe's last side in the shell itself, bash in a subshell.
    #[serde(skip_serializing_if = "is_not")]
    pub keeps: bool,
    /// It runs only where the one before succeeded (`&&`) or failed (`||`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined: Option<Joined>,
    /// It's inside an `if`, a loop, a `case` or a function: it may never run.
    #[serde(skip_serializing_if = "is_not")]
    pub maybe: bool,
    /// It's inside a loop or a function: it may run many times.
    #[serde(skip_serializing_if = "is_not")]
    pub repeats: bool,
    /// It's inside a function, which may run whenever it's called, later in the line.
    #[serde(skip_serializing_if = "is_not")]
    pub called: bool,
}

/// How many `c` a word starts with, and ends with.
fn leading(word: &str, c: char) -> usize {
    word.len() - word.trim_start_matches(c).len()
}

fn trailing(word: &str, c: char) -> usize {
    word.len() - word.trim_end_matches(c).len()
}

/// The subshells a command as written starts and ends with its parentheses: `( cd x`, `then (rm`, `ls )`, `(ls)`.
fn scope_of(words: &[String]) -> Scope {
    let mut scope = Scope::default();
    for word in words {
        if SHELL_KEYWORDS.contains(&word.as_str()) {
            continue;
        }
        let opening = leading(word, '(');
        scope.opens += opening;
        if opening == 0 || opening < word.len() {
            break;
        }
    }
    for word in words.iter().rev() {
        let closing = trailing(word, ')');
        // `"$(pwd))"`: a parenthesis the word opens itself takes one of its own.
        let own = js::slice(word, 0, word.len() - closing)
            .trim_start_matches('(')
            .matches('(')
            .count();
        scope.closes += closing.saturating_sub(own);
        if closing == 0 || closing < word.len() {
            break;
        }
    }
    scope
}

/// Scopes for commands run inside one more of them, with a command's own around them all: what runs them runs only as it does.
fn wrapped(scopes: impl IntoIterator<Item = Scope>, own: Scope, extra: usize) -> Vec<Scope> {
    let mut scopes: Vec<Scope> = scopes.into_iter().collect();
    for scope in &mut scopes {
        scope.maybe |= own.maybe;
        scope.repeats |= own.repeats;
        scope.called |= own.called;
    }
    if let Some(first) = scopes.first_mut() {
        first.opens += own.opens + extra;
        first.joined = own.joined.or(first.joined);
    }
    if let Some(last) = scopes.last_mut() {
        last.closes += own.closes + extra;
        last.keeps |= own.keeps;
    }
    scopes
}

/// A compound command, which may run what's in it never, once or many times.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opened {
    If,
    /// `while`, `until`, `for` or `select`.
    Loop,
    Case,
    Function,
    /// `{`, which runs what is in it once.
    Braces,
}

/// What opens one, by its word.
fn opened(word: &str) -> Option<Opened> {
    match word {
        "if" => Some(Opened::If),
        "while" | "until" | "for" | "select" => Some(Opened::Loop),
        "case" => Some(Opened::Case),
        _ => None,
    }
}

/// Where a command stands among the compound commands of its line.
#[derive(Default)]
struct Block {
    /// Where what it runs starts, past a function's name or a `case`'s pattern, which aren't commands: `f() { rm …`, `a) rm …`.
    start: usize,
    maybe: bool,
    repeats: bool,
    called: bool,
    /// It's a part of a `case`'s pattern, `a|b)`, whose `|` is no pipe.
    pattern: bool,
}

/// Each command's place among the `if`s, loops, `case`s, groups and functions of its line, by the words that open and close them.
fn blocks_of(commands: &[Words], ends: &[Separator]) -> Vec<Block> {
    let mut open: Vec<Opened> = Vec::new();
    // A `case`'s pattern comes after its `in`, after `;;`, and after a `|` in a pattern.
    let mut pattern_next = false;
    let mut before = Separator::End;
    commands
        .iter()
        .zip(ends)
        .map(|(words, end)| {
            let mut index = 0;
            let mut start = 0;
            let mut pattern = false;
            let mut at_pattern =
                pattern_next || matches!(before, Separator::Arm | Separator::NextArm);
            before = *end;
            pattern_next = false;
            // After a function's name, its `{` is its body's.
            let mut named = false;
            while let Some(written) = words.get(index) {
                let word = written.trim_start_matches('(');
                let bare = word.trim_end_matches(')');
                if at_pattern && open.last() == Some(&Opened::Case) && bare != "esac" {
                    at_pattern = false;
                    let taken = if word.ends_with(')') {
                        1
                    } else if js::word(words, index + 1) == ")" {
                        2
                    } else {
                        0
                    };
                    if taken > 0 {
                        index += taken;
                        start = index;
                        continue;
                    }
                    if *end == Separator::Pipe {
                        pattern = true;
                        pattern_next = true;
                        break;
                    }
                }
                if ["fi", "done", "esac", "}"].contains(&bare) {
                    open.pop();
                    index += 1;
                    continue;
                }
                if let Some(opens) = opened(word) {
                    open.push(opens);
                    index += 1;
                    if opens == Opened::Case {
                        // `case x in`, then a pattern.
                        index += 2;
                        start = index;
                        at_pattern = true;
                        continue;
                    }
                    if word == "for" || word == "select" {
                        break;
                    }
                    continue;
                }
                let head = if word == "function" {
                    2 + usize::from(js::word(words, index + 2) == "()")
                } else if FUNCTION.test(word) {
                    1
                } else if js::word(words, index + 1) == "()" {
                    2
                } else {
                    0
                };
                if head > 0 {
                    open.push(Opened::Function);
                    index += head;
                    start = index;
                    named = true;
                    continue;
                }
                if word == "{" {
                    if !named {
                        open.push(Opened::Braces);
                    }
                    named = false;
                    index += 1;
                    continue;
                }
                if SHELL_KEYWORDS.contains(&word) {
                    index += 1;
                    continue;
                }
                break;
            }
            // `case x in` at the end of a line: the pattern is on the next.
            if at_pattern {
                pattern_next = true;
            }
            Block {
                start,
                maybe: open.iter().any(|each| *each != Opened::Braces),
                repeats: open
                    .iter()
                    .any(|each| matches!(each, Opened::Loop | Opened::Function)),
                called: open.contains(&Opened::Function),
                pattern,
            }
        })
        .collect()
}

/// Splits a command line into commands and words, as a POSIX shell would for plain words, quotes and escapes. Each
/// command's redirects come after its other words (`redirects_last`), so its first word is what it runs.
pub fn parse(text: &str, effort: &Effort) -> Parsed {
    let Some(_deeper) = effort.deeper() else {
        return Parsed {
            opaque: true,
            ..Parsed::default()
        };
    };
    let written = split(text, effort);
    let blocks = blocks_of(&written.commands, &written.ends);
    let mut commands = Vec::with_capacity(written.commands.len());
    let mut scopes = Vec::with_capacity(written.commands.len());
    let mut before: Option<(Separator, bool)> = None;
    let each = written.commands.into_iter().zip(written.operators);
    for ((words, operators), (block, end)) in each.zip(blocks.iter().zip(&written.ends)) {
        // Without a function's name or a `case`'s pattern, keeping the parentheses before them: `(case x in a) rm …`.
        let headless = block.start > 0 && block.start >= words.len();
        let (words, operators) = if block.start == 0 || headless {
            (words, operators)
        } else {
            without_head(&words, &operators, block.start)
        };
        let mut scope = scope_of(&words);
        if headless {
            // A line of only a `case`'s head or a pattern (`b)`) closes no subshell.
            scope.closes = 0;
        }
        scope.joined = match before {
            Some((Separator::And, _)) => Some(Joined::And),
            Some((Separator::Or, _)) => Some(Joined::Or),
            _ => None,
        };
        scope.maybe = block.maybe;
        scope.repeats = block.repeats;
        scope.called = block.called;
        // Every side of a pipe but the last, and what runs in the background, runs in a subshell; zsh runs a pipe's last side in its own shell.
        let piped = *end == Separator::Pipe && !block.pattern;
        let last_side = matches!(before, Some((Separator::Pipe, false)));
        if piped || *end == Separator::Background {
            scope.opens += 1;
            scope.closes += 1;
        } else if last_side {
            scope.opens += 1;
            scope.closes += 1;
            scope.keeps = true;
        }
        before = Some((*end, block.pattern));
        commands.push(redirects_last(&words, &operators).0);
        scopes.push(scope);
    }
    expand_shells(commands, written.opaque, &scopes, effort)
}

/// A command from where what it runs starts, with the parentheses before that, and which of its words are operators there.
fn without_head(
    words: &[String],
    operators: &BTreeSet<usize>,
    start: usize,
) -> (Words, BTreeSet<usize>) {
    let opens = scope_of(js::part(words, 0, start)).opens;
    let parens = (opens > 0).then(|| "(".repeat(opens));
    let extra = usize::from(parens.is_some());
    (
        parens
            .into_iter()
            .chain(js::rest(words, start).iter().cloned())
            .collect(),
        operators
            .range(start..)
            .map(|at| at + extra - start)
            .collect(),
    )
}

/// A command's words with its redirects after the rest, as the shell reads them wherever they stand: `> /dev/null git
/// push` and `git > /dev/null push` both run `git push`, so every rule that reads what a command runs from its first
/// words reads it there. Only what the shell takes for a redirect moves, with the file or stream it names (`2>&1`), not
/// a quoted `'>'`. The map says where each word went.
pub fn redirects_last(
    words: &[String],
    operators: &BTreeSet<usize>,
) -> (Words, BTreeMap<usize, usize>) {
    let mut order = Vec::with_capacity(words.len());
    let mut moved = Vec::new();
    let mut index = 0;
    while let Some(word) = words.get(index) {
        if !operators.contains(&index) || !is_redirect(word) {
            order.push(index);
            index += 1;
            continue;
        }
        moved.push(index);
        index += 1;
        // What it reads or writes: a stream it names (`&1`), else the next word, unless that is a redirect of its own (`<<`).
        if let Some(next) = words.get(index)
            && (!operators.contains(&index) || next.starts_with('&'))
        {
            moved.push(index);
            index += 1;
        }
    }
    order.append(&mut moved);
    (
        order
            .iter()
            .map(|from| js::word(words, *from).to_owned())
            .collect(),
        order
            .iter()
            .enumerate()
            .map(|(to, from)| (*from, to))
            .collect(),
    )
}

/// The script a command hands to a POSIX shell: `sh -c '…'`.
fn posix_script(inner: &[String]) -> Option<&String> {
    let program = inner.first()?;
    if !SHELL.test(name_of(program)) {
        return None;
    }
    let args = js::rest(inner, 1);
    let flag = args.iter().position(|arg| HANDS_SCRIPT.test(arg))?;
    args.get(flag + 1)
}

/// Commands as the shell runs them: a script handed to a shell is read as commands of its own.
fn expand_shells(
    commands: Vec<Words>,
    opaque: bool,
    scopes_of: &[Scope],
    effort: &Effort,
) -> Parsed {
    let mut parsed = Parsed {
        opaque,
        ..Parsed::default()
    };
    for (command, own) in commands.into_iter().zip(scopes_of) {
        let inner = unwrap(&command);
        let windows = windows_script(&inner);
        if windows == Some(Script::Unreadable) {
            parsed.opaque = true;
        }
        let handed = match (posix_script(&inner), windows) {
            (Some(script), _) => Some(script.clone()),
            // cmd's and PowerShell's backslashes separate folders: read as POSIX, they would escape the next letter.
            (None, Some(Script::Read(script))) => Some(script.replace('\\', "/")),
            _ => None,
        };
        if let Some(handed) = handed {
            let script = parse(&handed, effort);
            parsed.opaque |= script.opaque;
            // Where the shell's own output goes stays a command of its own, made of its redirects alone: `sh -c '…' > ~/.zshrc`.
            let redirected: Words = inner
                .iter()
                .enumerate()
                .filter(|(_, word)| is_redirect(word))
                .flat_map(|(at, _)| js::part(&inner, at, at + 2).iter().cloned())
                .collect();
            // The script runs in a shell of its own: a `cd` in it doesn't hold after.
            let inside = wrapped(script.scopes, Scope::default(), 1);
            let ends = (!redirected.is_empty()).then(Scope::default);
            parsed
                .scopes
                .extend(wrapped(inside.into_iter().chain(ends), *own, 0));
            parsed.commands.extend(script.commands);
            if !redirected.is_empty() {
                parsed.commands.push(redirected);
            }
            continue;
        }
        let program = inner.first().map_or("", String::as_str);
        if ["eval", "xargs", "source", "."].contains(&program) {
            parsed.opaque = true;
        }
        // What `eval` runs, as commands of their own, so git and the rest read them as they would written out: `eval git stash drop`.
        // It runs in the shell itself, so its `cd` holds.
        if program == "eval" {
            let ran = parse(&js::rest(&inner, 1).join(" "), effort);
            parsed.scopes.extend(wrapped(
                std::iter::once(Scope::default()).chain(ran.scopes),
                *own,
                0,
            ));
            parsed.commands.push(inner);
            parsed.commands.extend(ran.commands);
            continue;
        }
        parsed.scopes.push(*own);
        parsed.commands.push(inner);
    }
    parsed
}
