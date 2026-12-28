//! What a word may be once the shell has expanded it: whether what a command printed, or a file's name, could be a flag.

use std::collections::BTreeSet;

use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::shell::{Separator, Words, is_redirect, parse, split};

patterns! {
    /// `git rev-parse`'s and `git rev-list`'s flags that keep them printing names: `rev-parse` prints any other flag back.
    NAMES_FLAGS = new(r"^(--short(=\d+)?|--abbrev-ref|--verify|--quiet|-q|--symbolic-full-name|--count|--first-parent|--reverse|--merges|--no-merges|--all|--branches|--tags|--max-count=\d+|-\d+)$");
    /// What a shell expands in a word.
    EXPANDS = new(r"[$`*?[{]");
    WILD = new(r"[*?[$]");
    BRACES = new(r"\{[^{}]*(,|\.\.)[^{}]*\}");
    WC_COUNTS = new(r"^-[lcwm]+$");
    TR_KEEPS = new(r"^-(cd|dc)$");
    GREP_PARTS = new(r"^-[oxE]+$");
    LINES = new(r"^(-n?\d*|\d+)$");
    SORT_ORDERS = new(r"^-[nru]+$");
    /// A first character every name a glob or a brace keeps as it is, and that no flag starts with: what
    /// `packages/src/*.ts` or `../notes/{a,b}.md` expands to starts so too, so none of it can be a flag. A tilde becomes a
    /// folder, which starts with `/`.
    KEPT_START = new(r"^[A-Za-z0-9_./~@:,+]");
    /// Where a word holds a substitution's output.
    OUTPUTS = new(r"\$ALTHAR_(OUTPUT|NAMES)");
}

/// Whether a word holds a substitution's output.
pub(super) fn is_substituted(word: &str) -> bool {
    OUTPUTS.test(word)
}

/// What stands for a command substitution's output once its command is read (`substitutions`): a variable, which the shell
/// expands into words that may be anything, a flag among them.
pub(super) const OUTPUT: &str = "$ALTHAR_OUTPUT";

/// What stands for the output of a substitution that prints only commits' and refs' names, which never start with a dash.
pub(super) const NAMES: &str = "$ALTHAR_NAMES";

/// What stands for the output of a substitution that prints only digits (`numbers_only`), and for an arithmetic
/// expansion's: a number, as any it prints is to every rule here, among a command's words, in a `sed` script or in
/// arithmetic.
pub(super) const NUMBER: &str = "1";

/// Whether a substitution's command prints only commits' and refs' names, or a count: one git command of those that do, as
/// `git describe --tags`. A name never starts with a dash, so what it prints is never a flag.
fn names_only(script: &str, effort: &Effort) -> bool {
    let parsed = parse(script, effort);
    let [only] = parsed.commands.as_slice() else {
        return false;
    };
    if parsed.opaque || js::word(only, 0) != "git" {
        return false;
    }
    let args = js::rest(only, 2);
    match js::word(only, 1) {
        "describe" | "merge-base" => true,
        "branch" => matches!(args, [only] if only == "--show-current"),
        "rev-parse" | "rev-list" => args.iter().all(|arg| {
            if arg.starts_with('-') {
                NAMES_FLAGS.test(arg)
            } else {
                !EXPANDS.test(arg)
            }
        }),
        _ => false,
    }
}

/// A command's words without its redirects and what they name: `wc -l < notes.md` is `wc -l`.
pub(super) fn without_any_redirects(words: &[String], operators: &BTreeSet<usize>) -> Words {
    words
        .iter()
        .enumerate()
        .filter(|(at, _)| {
            let named = at.checked_sub(1).is_some_and(|before| {
                operators.contains(&before) && is_redirect(js::word(words, before))
            });
            !operators.contains(at) && !named
        })
        .map(|(_, word)| word.clone())
        .collect()
}

/// Whether a command prints only digits, with spaces or new lines between, whatever it reads: a count from `wc`, or what
/// `grep -o` or `tr -cd` keeps of it.
fn prints_digits(words: &[String]) -> bool {
    let args = js::rest(words, 1);
    let (flags, operands): (Vec<&str>, Vec<&str>) = args
        .iter()
        .map(String::as_str)
        .partition(|arg| arg.starts_with('-'));
    match js::word(words, 0) {
        "wc" => operands.is_empty() && flags.iter().all(|flag| WC_COUNTS.test(flag)),
        "tr" => {
            matches!(args, [how, what] if TR_KEEPS.test(how) && (what == "0-9" || what == "[:digit:]"))
        }
        "grep" => {
            let [pattern] = operands.as_slice() else {
                return false;
            };
            if !flags.iter().all(|flag| GREP_PARTS.test(flag)) {
                return false;
            }
            let has = |letter: char| flags.iter().any(|flag| flag.contains(letter));
            let anchored = pattern.starts_with('^') && pattern.ends_with('$');
            let run = if anchored {
                js::slice(pattern, 1, pattern.len() - 1)
            } else {
                pattern
            };
            // Patterns that match a run of digits and nothing else. `+` repeats only in an extended pattern; in a basic one it is a `+` to match.
            let digits = match run {
                "[0-9]+" | "[[:digit:]]+" => has('E'),
                "[0-9][0-9]*" | "[[:digit:]][[:digit:]]*" => true,
                _ => false,
            };
            digits && (anchored || has('o') || has('x'))
        }
        _ => false,
    }
}

/// Whether a command prints only some of the lines it reads, unchanged: `head -1`, `sort -n`.
fn keeps_lines(words: &[String]) -> bool {
    let args = js::rest(words, 1);
    match js::word(words, 0) {
        "head" | "tail" => args.iter().all(|arg| LINES.test(arg)),
        "sort" => args.iter().all(|arg| SORT_ORDERS.test(arg)),
        _ => false,
    }
}

/// Whether a substitution's command prints only digits: one pipeline whose last command that changes what it prints is a
/// count or keeps only digits (`grep -n x f | head -1 | cut -d: -f1 | grep -oE '[0-9]+'`), or `git rev-list --count`. What
/// it prints is then a number, never a flag, nor a `sed` command, nor arithmetic that could run one.
fn numbers_only(script: &str, effort: &Effort) -> bool {
    let read = split(script, effort);
    let piped = read
        .ends
        .iter()
        .rev()
        .skip(1)
        .all(|end| *end == Separator::Pipe);
    if read.opaque || read.grouped || read.evaluated || !piped {
        return false;
    }
    let stages: Vec<Words> = read
        .commands
        .iter()
        .zip(&read.operators)
        .map(|(words, operators)| without_any_redirects(words, operators))
        .collect();
    let mut last = stages.as_slice();
    while let [before @ .., stage] = last
        && !before.is_empty()
        && keeps_lines(stage)
    {
        last = before;
    }
    let Some(producer) = last.last() else {
        return false;
    };
    prints_digits(producer)
        || (stages.len() == 1
            && js::word(producer, 0) == "git"
            && js::word(producer, 1) == "rev-list"
            && producer.iter().any(|word| word == "--count")
            && names_only(script, effort))
}

/// What stands for what a script prints.
pub(super) fn stands_for(script: &str, effort: &Effort) -> &'static str {
    if numbers_only(script, effort) {
        NUMBER
    } else if names_only(script, effort) {
        NAMES
    } else {
        OUTPUT
    }
}

/// Whether all a word's shell expands is the output of substitutions that print only names (`NAMES`): it can't become a flag.
pub(super) fn only_names(word: &str) -> bool {
    if !word.contains(NAMES) {
        return false;
    }
    let rest = word.replace(NAMES, "x");
    !WILD.test(&rest) && !BRACES.test(&rest)
}

/// The alternatives of the brace a word starts with, each with what follows the brace, or nothing where it starts with none.
fn brace_alternatives(word: &str) -> Option<Vec<String>> {
    if !word.starts_with('{') {
        return None;
    }
    let mut depth = 0_usize;
    let mut cuts = Vec::new();
    for (at, c) in word.char_indices() {
        match c {
            '{' => depth += 1,
            ',' if depth == 1 => cuts.push(at),
            '}' => {
                depth -= 1;
                if depth > 0 {
                    continue;
                }
                let inner = js::slice(word, 1, at);
                let rest = js::from(word, at + 1);
                if cuts.is_empty() {
                    // A sequence, `{1..9}`: its ends say how each name starts.
                    return inner.contains("..").then(|| {
                        inner
                            .split("..")
                            .map(|end| format!("{end}{rest}"))
                            .collect()
                    });
                }
                cuts.push(at);
                let mut from = 1;
                return Some(
                    cuts.into_iter()
                        .map(|to| {
                            let one = js::slice(word, from, to);
                            from = to + 1;
                            format!("{one}{rest}")
                        })
                        .collect(),
                );
            }
            _ => {}
        }
    }
    None
}

/// Whether nothing the shell makes of a word, its globs and braces, can start with a dash: so a program never takes it for a flag.
pub(super) fn never_a_flag(word: &str, depth: usize, effort: &Effort) -> bool {
    if KEPT_START.test(word) {
        return true;
    }
    // A brace with many alternatives before a long rest is written out once for each.
    let braces = word.bytes().filter(|c| *c == b',').count();
    if depth >= 4 || !effort.spend(word.len().saturating_mul(braces + 1)) {
        return false;
    }
    brace_alternatives(word).is_some_and(|alternatives| {
        alternatives
            .iter()
            .all(|each| never_a_flag(each, depth + 1, effort))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_brace_s_alternatives() {
        assert_eq!(brace_alternatives("{a,-b}c").unwrap(), ["ac", "-bc"]);
        assert_eq!(brace_alternatives("{1..9}x").unwrap(), ["1x", "9x"]);
        assert_eq!(brace_alternatives("{{a,b},c}").unwrap(), ["{a,b}", "c"]);
        assert_eq!(brace_alternatives("{a}"), None);
        assert_eq!(brace_alternatives("a{b,c}"), None);
    }
}
