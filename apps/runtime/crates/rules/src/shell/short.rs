//! What a command line runs, as the person reads it at a glance.

use std::collections::BTreeSet;

use super::{
    Separator, Words, is_output_redirect, is_redirect, name_of, parse, split, unwrap, unwrapped,
};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};

patterns! {
    /// A subcommand: `deploy`, `pull-request`.
    SUBCOMMAND = new(r"^[a-z][a-z-]{0,22}[a-z0-9]?$");
    /// A word a shell reads as it is written.
    PLAIN = new(r#"^[^\s'"\\;&|<>()`]+$"#);
    /// Flags whose value is a place, such as a config file, that a reader has no use for at a glance: `--config ../../a/vite.config.ts`.
    PLACE_FLAGS = any_case(r"^--?(config|config-?file|cwd|root|project|tsconfig|env-?file|prefix|dir|workspace)$");
    /// A program a package manager keeps in the project.
    BIN_FOLDER = new(r"(?:^|[/\\])node_modules[/\\]\.bin[/\\]([^/\\]+)$");
    /// An address's start.
    ADDRESS = any_case(r"^[a-z][a-z0-9+.-]*:\/\/");
}

/// What a command line runs, by name: its first program and, when the next word reads as one, its subcommand (`vercel
/// deploy`). Never its arguments, which may hold a secret, so it can be said where the command can't.
pub fn program_of(text: &str) -> Option<String> {
    let effort = Effort::default();
    let parsed = parse(text, &effort);
    if effort.is_over() {
        return None;
    }
    parsed.commands.iter().find_map(|words| {
        let words = unwrap(words);
        let program = words.first()?;
        if program == "cd" || is_redirect(program) {
            return None;
        }
        let name = name_of(program);
        Some(match words.get(1).filter(|next| SUBCOMMAND.test(next)) {
            Some(next) => format!("{name} {next}"),
            None => name.to_owned(),
        })
    })
}

/// Programs that only trim or filter what a command printed, when it pipes into them.
const PLUMBING: [&str; 3] = ["tail", "head", "grep"];

/// What stands between two commands, as they are said.
fn between(end: Separator) -> &'static str {
    match end {
        Separator::And => " && ",
        Separator::Or => " || ",
        Separator::Pipe => " | ",
        Separator::Background => " & ",
        _ => "; ",
    }
}

fn say_word(word: &str) -> String {
    if word.is_empty() {
        "''".to_owned()
    } else if PLAIN.test(word) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// A command's words without where its output goes: `2>&1`, `> out.log`.
fn without_redirects(words: &[String], operators: &BTreeSet<usize>) -> Words {
    words
        .iter()
        .enumerate()
        .filter(|(at, word)| {
            if operators.contains(at) && (is_output_redirect(word) || word.starts_with('&')) {
                return false;
            }
            // The word a redirect writes to.
            !at.checked_sub(1).is_some_and(|before| {
                operators.contains(&before) && is_output_redirect(js::word(words, before))
            })
        })
        .map(|(_, word)| word.clone())
        .collect()
}

/// A runner's own words before the program it runs: `npx -y`, `bunx`, `pnpm dlx`, `yarn dlx`, `bun x`.
const FETCHERS: [&[&str]; 6] = [
    &["npx"],
    &["bunx"],
    &["pnpx"],
    &["pnpm", "dlx"],
    &["yarn", "dlx"],
    &["bun", "x"],
];

const FETCHER_FLAGS: [&str; 7] = [
    "-y",
    "--yes",
    "-q",
    "--quiet",
    "--no-install",
    "--no",
    "--bun",
];

fn looks_like_place(value: &str) -> bool {
    value.contains(['/', '\\']) && !ADDRESS.test(value)
}

/// A command's last meaningful part (ADR-044): its program without the folder a package manager keeps it in or the
/// runner that fetches it, and without the flags that only say where a file is: `node_modules/.bin/vp dev --config
/// ../../a/vite.config.ts` reads `vp dev`.
fn plainer(words: &[String]) -> Words {
    let mut rest = words;
    let runner = FETCHERS.iter().find(|one| {
        one.iter()
            .enumerate()
            .all(|(at, word)| js::word(rest, at) == *word)
    });
    if let Some(runner) = runner.filter(|runner| rest.len() > runner.len()) {
        rest = js::rest(rest, runner.len());
        while rest.len() > 1 && FETCHER_FLAGS.contains(&js::word(rest, 0)) {
            rest = js::rest(rest, 1);
        }
    }
    let mut kept = Words::new();
    let mut at = 0;
    while let Some(word) = rest.get(at) {
        at += 1;
        if at == 1 {
            let bin = BIN_FOLDER.exec::<2>(word).and_then(|[_, bin]| bin);
            kept.push(bin.unwrap_or(word).to_owned());
            continue;
        }
        if word.starts_with('-') {
            let (flag, joined) = match word.split_once('=') {
                Some((flag, joined)) => (flag, Some(joined)),
                None => (word.as_str(), None),
            };
            if PLACE_FLAGS.test(flag) {
                match joined {
                    Some(joined) if looks_like_place(joined) => continue,
                    None if looks_like_place(js::word(rest, at)) => {
                        at += 1;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        kept.push(word.clone());
    }
    kept
}

/// A command line as the person reads it at a glance: what it runs, without the `cd <dir> &&` an agent puts first,
/// variable assignments, `timeout N` and the like, or the plumbing after it (`2>&1`, `| tail -20`); a program without
/// its `node_modules/.bin/` or the `npx` that fetches it, and without flags that only name a file (`plainer`). The line
/// itself is never changed; this is only what to show of it. A line that only changes folder, or that has parts the
/// shell works out when it runs, is shown as written.
pub fn short_command(text: &str) -> String {
    let whole = js::trim(text);
    let effort = Effort::default();
    let read = split(whole, &effort);
    if read.opaque || whole.contains("<<") || effort.is_over() {
        return whole.to_owned();
    }
    let parts: Vec<(&Words, Separator, &BTreeSet<usize>)> = read
        .commands
        .iter()
        .zip(&read.ends)
        .zip(&read.operators)
        .map(|((words, end), operators)| (words, *end, operators))
        .collect();
    // Leading `cd dir &&`, however many.
    let first = parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .take_while(|(words, end, _)| {
            ["cd", "pushd"].contains(&js::word(words, 0))
                && matches!(end, Separator::And | Separator::Then | Separator::Newline)
        })
        .count();
    let mut kept = parts.get(first..).unwrap_or(&[]);
    // Trailing `| tail -20`, `| grep x`, only where something comes before the pipe.
    while let [before @ .., _, (words, _, _)] = kept
        && let Some((_, Separator::Pipe, _)) = kept.get(before.len())
        && PLUMBING.contains(&js::word(&unwrap(words), 0))
    {
        kept = kept.get(..kept.len() - 1).unwrap_or(&[]);
    }
    let mut said = String::new();
    for (at, (words, end, operators)) in kept.iter().enumerate() {
        // Words dropped from the front by unwrap shift where the operators are.
        let (inner, from) = unwrapped(words);
        let operators = operators.range(from..).map(|at| at - from).collect();
        let shown = plainer(&without_redirects(&inner, &operators));
        if shown.is_empty() {
            continue;
        }
        let words: Words = shown.iter().map(|word| say_word(word)).collect();
        said.push_str(&words.join(" "));
        if at + 1 < kept.len() {
            said.push_str(between(*end));
        }
    }
    // A line that is only a `cd`, or only plumbing, has nothing to shorten to.
    match js::trim(&said) {
        "" => whole.to_owned(),
        said => said.to_owned(),
    }
}
