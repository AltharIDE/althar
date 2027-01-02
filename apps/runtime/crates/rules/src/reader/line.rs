//! Why a command line of a role that only reads would do more than look.

use std::collections::BTreeSet;

use super::flags::{Reads, reads_of};
use super::held::{ENV_REFUSED, env_outside};
use super::names::{is_substituted, never_a_flag, only_names, without_any_redirects};
use super::programs::{elsewhere_reason, is_elsewhere, words_reason, written_reason};
use super::substitutions::substitutions_in;
use super::variables::{sets_of, variants_of};
use super::{ReaderOptions, Trust};
use crate::context::TOO_MUCH;
use crate::js::{self, pattern::patterns};
use crate::places::{command_reason, credential_reason, env_file, paths_in_word};
use crate::shell::{is_redirect, name_of, parse, redirects_last, split, unwrap, unwrapped};
use crate::system::Asked;

patterns! {
    SETS = new(r"^([A-Za-z_][A-Za-z0-9_]*)=");
    /// A shell, by its program's name: what `sh -c` hands a script to.
    SHELL = new(r"^(ba|z|da|k)?sh$");
    HANDS_SCRIPT = new(r"^-[a-z]*c[a-z]*$");
    /// How a shell may be started: plainly (`bash -lc`).
    STARTS_PLAINLY = new(r"^-[celuvx]+$");
}

/// Why `sed` would run what a command printed as its script: it could be any `sed` command, `w` among them, which writes.
const SED_OUTPUT: &str = "`sed` would run what a command printed as its script, which could be any `sed` command, `w` among them, which writes. Keep only its digits as you set it (`n=$(… | grep -oE '[0-9]+')`), as this role only reads.";

/// Why the words that start a reader's command, before its program, would change what runs: a variable set for it (`PATH=.
/// cat`, `GIT_EXTERNAL_DIFF=… git diff`), `env`, which can set one or search a path of its own, `sudo`, or `exec`, which
/// hands the shell over to it. Timing and niceness wrappers are only that.
fn launch_reason(words: &[String], from: usize) -> Option<String> {
    js::part(words, 0, from)
        .iter()
        .enumerate()
        .find_map(|(index, word)| {
            if let Some([_, Some(set)]) = SETS.exec::<2>(word) {
                return Some(format!(
                    "Setting {set} for a command can change what it runs, and this role only reads."
                ));
            }
            match word.as_str() {
                // `env` alone only prints the environment.
                "env" if index + 1 < words.len() => {
                    Some("`env` runs another command, and this role only reads.")
                }
                "sudo" => Some("`sudo` runs a command as someone else, and this role only reads."),
                "exec" => {
                    Some("`exec` hands the shell over to a command, and this role only reads.")
                }
                _ => None,
            }
            .map(str::to_owned)
        })
}

/// What a command hands a shell to run, and why the shell itself may not be started so.
fn shell_script(inner: &[String]) -> Option<(&str, Option<String>)> {
    let named = js::word(inner, 0);
    let program = name_of(named);
    let args = js::rest(inner, 1);
    let hands = args.iter().position(|arg| HANDS_SCRIPT.test(arg))?;
    let script = args.get(hands + 1).filter(|_| SHELL.test(program))?;
    // `-i`, `--rcfile` and the like have the shell read a file of its own first.
    let reason = if is_elsewhere(named) {
        Some(elsewhere_reason(named))
    } else {
        js::part(args, 0, hands + 1)
            .iter()
            .find(|arg| !STARTS_PLAINLY.test(arg))
            .map(|option| {
                format!("`{program} {option}` has the shell read or run more than its script, and this role only reads.")
            })
            .or_else(|| written_reason(inner))
    };
    Some((script, reason))
}

/// Why a program whose flags are read closely could take a word the shell expands for one of them, or nothing: from a
/// file's name, or from what a command printed. After `--` none is a flag. `expanded` holds the places of the words the
/// shell expands.
fn expansion_reason(
    inner: &[String],
    expanded: impl Iterator<Item = usize>,
    asked: &Asked<'_>,
) -> Option<String> {
    let program = name_of(js::word(inner, 0));
    let ends = inner.iter().position(|word| word == "--");
    let mut expanded = expanded.filter(|at| *at >= 1 && ends.is_none_or(|ends| *at < ends));
    let at = expanded.find(|at| {
        let word = js::word(inner, *at);
        !is_redirect(js::word(inner, at - 1))
            && !only_names(word)
            // What a substitution printed is read below, wherever it stands in the word.
            && (is_substituted(word) || !never_a_flag(word, 0, &asked.effort))
    })?;
    let word = js::word(inner, at);
    if !is_substituted(word) {
        return Some(format!(
            "The shell would expand `{word}`, which `{program}` could take for a flag where a file's name starts with a dash; quote it or name the files, as this role only reads."
        ));
    }
    // As `sed`'s script it is worse than a flag; digits alone are neither.
    let script = inner.iter().skip(1).position(|arg| !arg.starts_with('-'));
    if program == "sed" && script == Some(at - 1) {
        return Some(SED_OUTPUT.to_owned());
    }
    Some(format!(
        "What `$(…)` prints, or a variable set from it, could start with a dash, which `{program}` would take for a flag: run it on its own and name what it prints, or put it after `--`, as this role only reads."
    ))
}

/// Why one command of a reader's line would do more than look. `operators` and `expanded` are the places of the words the
/// shell reads as its own, and of those it expands.
fn command_of_line_reason(
    written: &[String],
    operators: &BTreeSet<usize>,
    expanded: &BTreeSet<usize>,
    options: &ReaderOptions,
    asked: &Asked<'_>,
) -> Option<String> {
    let trust = options.trust();
    // Redirects after the rest, as the shell reads them: `> /dev/null security …` runs `security`.
    let (words, moved_to) = redirects_last(written, operators);
    // A trusted reader's `for`, `read`, assignment or closing keyword runs nothing; `variants_of` read what it sets.
    if trust != Trust::None && sets_of(&without_any_redirects(written, operators)).is_some() {
        return written_reason(&words);
    }
    let (inner, from) = unwrapped(&words);
    if let Some(launched) = launch_reason(&words, from) {
        return Some(launched);
    }
    // A wrapper alone runs nothing else: `env` prints the environment.
    let (inner, from) = if inner.is_empty() {
        (words, 0)
    } else {
        (inner, from)
    };
    if let Some((script, reason)) = shell_script(&inner) {
        return reason.or_else(|| line_reason(script, options, asked));
    }
    // A program whose flags are read closely can't take one the shell made from a file's name.
    let closely = reads_of(name_of(js::word(&inner, 0)), trust != Trust::None)
        .is_some_and(|reads| reads != Reads::Any);
    if closely {
        let expanded = expanded
            .iter()
            .filter_map(|at| moved_to.get(at)?.checked_sub(from));
        if let Some(reason) = expansion_reason(&inner, expanded, asked) {
            return Some(reason);
        }
    }
    words_reason(&inner, trust)
}

/// Why a command a reader wants to run would change something, or run something that isn't the system's own program, or
/// nothing when it only looks. Each command of the line is read alike, whatever joins them (`|`, `&&`, `;`), and a script
/// handed to a shell is read as commands of its own. A reader may read a repository it doesn't trust, as the lead of a
/// review does, so a read is decided from what runs, never from a name the repository could give something else: no
/// program from its folders, no variable set to change what runs, by a word before it, a shell command (`printf -v PATH
/// .`, `read`, `hash`, a function named `cat`) or an expansion (`${PATH:=.}`, `$[PATH=1]`), and no file name the shell
/// expands into a flag (`rg x *` where a file is named `--pre=./run.sh`).
fn commands_reason(text: &str, options: &ReaderOptions, asked: &Asked<'_>) -> Option<String> {
    let read = split(text, &asked.effort);
    let whole = [
        // Only outside quotes: inside them `<(` is text. A trusted reader's are read before this, as `$(…)` is (`substitutions_in`).
        (
            read.substituted,
            "A process substitution, `<(…)`, runs a command of its own, and this role only reads.",
        ),
        (
            read.opaque,
            "Althar can't tell what this command does until it runs, and this role only reads.",
        ),
        (
            read.grouped,
            "Parentheses start a subshell, define a function or qualify a pattern, any of which can run a command of its own; quote them where they are text, as this role only reads.",
        ),
        (
            read.evaluated,
            "An expansion such as `${X:=…}`, `$[…]` or `$a[…]` can set a variable or work out arithmetic, which changes what runs; name a variable plainly, as `$X`, as this role only reads.",
        ),
    ];
    if let Some((_, reason)) = whole.iter().find(|(found, _)| *found) {
        return Some((*reason).to_owned());
    }
    read.commands
        .iter()
        .zip(read.operators.iter().zip(&read.expanded))
        .find_map(|(written, (operators, expanded))| {
            command_of_line_reason(written, operators, expanded, options, asked)
        })
}

/// Whether a trusted reader's line names a `.env` file outside its folder: by its path, or by any name at all where a `cd`
/// takes it elsewhere first.
fn env_outside_in(command: &str, cwd: &str, asked: &Asked<'_>) -> bool {
    let system = asked.machine.system(None, None);
    let commands = parse(command, &asked.effort).commands;
    let moves = commands
        .iter()
        .any(|words| ["cd", "pushd"].contains(&js::word(words, 0)));
    commands.iter().any(|words| {
        js::rest(words, 1)
            .iter()
            .flat_map(|word| paths_in_word(word))
            .any(|path| {
                if moves {
                    env_file(path)
                } else {
                    env_outside(path, cwd, &system)
                }
            })
    })
}

/// Why a command line a reader wants to run would do more than look, or nothing when it only looks. A trusted reader's
/// substitutions, `$(…)` and backticks, are each read as a line of their own, and what they print as words the shell
/// expands.
pub(super) fn line_reason(
    command: &str,
    options: &ReaderOptions,
    asked: &Asked<'_>,
) -> Option<String> {
    let effort = &asked.effort;
    let Some(_deeper) = effort.deeper() else {
        return Some(TOO_MUCH.to_owned());
    };
    if !options.trusted {
        return plain_line_reason(command, options, asked);
    }
    if let Some(cwd) = &options.cwd
        && env_outside_in(command, cwd, asked)
    {
        return Some(ENV_REFUSED.to_owned());
    }
    let read = substitutions_in(command, effort).and_then(|found| {
        variants_of(&found.text, &found.arithmetic, effort)
            .map(|variants| (found.scripts, variants))
    });
    match read {
        Err(reason) => Some(reason),
        Ok((scripts, variants)) => scripts
            .iter()
            .find_map(|script| line_reason(script, options, asked))
            .or_else(|| {
                variants
                    .iter()
                    .find_map(|line| plain_line_reason(line, options, asked))
            }),
    }
}

/// Why a line, its substitutions and variables read already, would do more than look: the rules every reader's line meets.
fn plain_line_reason(command: &str, options: &ReaderOptions, asked: &Asked<'_>) -> Option<String> {
    let cwd = options.cwd.as_deref();
    if options.trusted && cwd.is_some_and(|cwd| env_outside_in(command, cwd, asked)) {
        return Some(ENV_REFUSED.to_owned());
    }
    let system = asked.machine.system(None, None);
    parse(command, &asked.effort)
        .commands
        .iter()
        .find_map(|words| credential_reason(&unwrap(words), &asked.effort))
        .or_else(|| command_reason(command, cwd, &system, asked))
        .map(str::to_owned)
        .or_else(|| commands_reason(command, options, asked))
}
