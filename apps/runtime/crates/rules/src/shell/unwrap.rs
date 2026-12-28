//! What a command really runs: past the words that only run it, and through a package runner, an interpreter, `xargs` or `eval`.

use super::{INTERPRETERS, SHELL_KEYWORDS, Words, name_of, parse};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};

patterns! {
    /// A variable set for the command after it.
    SETS = new(r"^[A-Za-z_][A-Za-z0-9_]*=");
}

/// Programs that only run the command after them.
const WRAPPERS: [&str; 9] = [
    "sudo",
    "command",
    "builtin",
    "exec",
    "env",
    "nice",
    "time",
    "nohup",
    "caffeinate",
];

/// Past the options at a place, those of `valued` with the word after them.
fn past_options(words: &[String], from: usize, valued: &[&str]) -> usize {
    let mut index = from;
    while js::word(words, index).starts_with('-') {
        index += if valued.contains(&js::word(words, index)) {
            2
        } else {
            1
        };
    }
    index
}

/// A command without the words that only run it: shell keywords, a subshell's parentheses, variable assignments, `sudo`,
/// `env`, `command`, `time`… The place says where what it runs starts among the words as written: a `)` alone taken from
/// the end (`ls )`) moves none of them.
pub fn unwrapped(written: &[String]) -> (Words, usize) {
    // A subshell's or a group's command, and one a shell keyword starts: `(rm …)`, `{ rm …; }`, `do rm …`, `then rm …`, `! rm …`.
    // A parenthesis may stand as a word of its own: `( rm … )`, `( ( rm … ) )`.
    let mut before = 0;
    let mut first = None;
    while let Some(word) = written.get(before) {
        let bare = word.trim_start_matches('(');
        if SHELL_KEYWORDS.contains(&bare) || (bare.is_empty() && !word.is_empty()) {
            before += 1;
        } else {
            first = Some(bare.to_owned());
            break;
        }
    }
    let mut command: Words = first
        .into_iter()
        .chain(js::rest(written, before + 1).iter().cloned())
        .collect();
    while command.len() > 1
        && command
            .last()
            .is_some_and(|word| !word.is_empty() && word.bytes().all(|c| c == b')'))
    {
        command.pop();
    }
    if written.first().is_some_and(|word| word.starts_with('('))
        && let Some(last) = command.last_mut()
    {
        let bare = last.trim_end_matches(')').len();
        if bare > 0 {
            last.truncate(bare);
        }
    }
    let mut index = 0;
    while let Some(word) = command.get(index) {
        // The Flatpak bridge is an ordinary wrapper; the visible command still meets the irreversible rules.
        if name_of(word) == "flatpak-spawn" {
            index += 1;
            while js::word(&command, index).starts_with('-') {
                index += match js::word(&command, index) {
                    "--" => {
                        index += 1;
                        break;
                    }
                    "--env"
                    | "--unset-env"
                    | "--directory"
                    | "--sandbox-expose"
                    | "--sandbox-expose-ro" => 2,
                    _ => 1,
                };
            }
            continue;
        }
        // `timeout [options] 60 cmd`: its options, then how long, then the command.
        if word == "timeout" {
            index = past_options(
                &command,
                index + 1,
                &["-s", "-k", "--signal", "--kill-after"],
            ) + 1;
            continue;
        }
        if SETS.test(word) || WRAPPERS.contains(&word.as_str()) {
            // `sudo -u x`, `env -i`, `nice -n 5`: their options too.
            index = past_options(&command, index + 1, &["-u", "-n", "-g"]);
            continue;
        }
        break;
    }
    if index > 0 {
        command.drain(..index.min(command.len()));
    }
    (command, before + index)
}

/// A command without the words that only run it.
pub fn unwrap(written: &[String]) -> Words {
    unwrapped(written).0
}

/// The command a package runner runs for it, as its own words: `npx vercel deploy`, `pnpm exec prisma migrate reset`. None where the command isn't one.
fn runner_runs(words: &[String]) -> Option<Words> {
    let start = match (name_of(js::word(words, 0)), js::word(words, 1)) {
        ("npx" | "bunx" | "pnpx" | "uvx", _) => 1,
        ("pnpm" | "yarn", "exec" | "dlx") | ("npm", "exec") | ("bun", "x") => 2,
        _ => return None,
    };
    let valued = ["-p", "--package", "-c", "--call", "--from"];
    Some(past_dashes(words, start, &valued))
}

/// The words past the options at a place, to a `--` that ends them.
fn past_dashes(words: &[String], from: usize, valued: &[&str]) -> Words {
    let mut index = from;
    while js::word(words, index).starts_with('-') && js::word(words, index) != "--" {
        index += if valued.contains(&js::word(words, index)) {
            2
        } else {
            1
        };
    }
    if js::word(words, index) == "--" {
        index += 1;
    }
    js::rest(words, index).to_vec()
}

/// The script an interpreter runs, as a command of its own; none where it runs no script.
fn script_runs(words: &[String]) -> Option<Words> {
    if !INTERPRETERS.contains(&name_of(js::word(words, 0))) {
        return None;
    }
    let rest = js::rest(words, 1);
    let at = rest.iter().position(|word| !word.starts_with('-'))?;
    Some(js::rest(rest, at).to_vec())
}

/// `xargs`'s options that take the next word.
const XARGS_VALUED: [&str; 17] = [
    "-a",
    "-d",
    "-E",
    "-e",
    "-I",
    "-L",
    "-l",
    "-n",
    "-P",
    "-s",
    "--arg-file",
    "--delimiter",
    "--max-args",
    "--max-procs",
    "--max-chars",
    "--max-lines",
    "--process-slot-var",
];

/// The command `xargs` runs, with the words its input adds left out; none where it isn't `xargs`.
pub fn xargs_runs(words: &[String]) -> Option<Words> {
    (name_of(js::word(words, 0)) == "xargs").then(|| past_dashes(words, 1, &XARGS_VALUED))
}

/// A command as itself, and as what a package runner, an interpreter, `xargs` or `eval` runs for it.
pub fn commands_in(words: &[String], effort: &Effort) -> Vec<Words> {
    if !effort.spend(words.len()) {
        return Vec::new();
    }
    // The commands `eval` runs, read again as the shell would.
    let evaluated = if js::word(words, 0) == "eval" {
        parse(&js::rest(words, 1).join(" "), effort).commands
    } else {
        Vec::new()
    };
    [
        Some(words.to_vec()),
        runner_runs(words),
        script_runs(words),
        xargs_runs(words),
    ]
    .into_iter()
    .flatten()
    .chain(evaluated)
    .filter(|each| !each.is_empty())
    .collect()
}
