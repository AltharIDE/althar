//! Reading command lines (packages/runtime/src/policy/rules/shellCommands.ts): the commands of a line, as a POSIX shell
//! splits them, and a line shortened to what it runs.

use althar_kit::js;

/// One command of a line, as it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub words: Vec<String>,
    /// The separator that ends it, empty for the last.
    pub end: &'static str,
    /// Which of its words are redirect operators, not arguments that look like them (`echo '>'`).
    pub operators: Vec<usize>,
}

/// A line's commands, and whether it has parts the shell works out only when it runs (`$(…)`, backticks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub commands: Vec<Command>,
    pub opaque: bool,
}

const SEPARATORS: [&str; 8] = [";;&", ";;", "&&", "||", ";", "|", "&", "\n"];
const REDIRECTS: [&str; 5] = [">>", "&>", "2>", ">", "<"];

/// A line's commands as written (`splitCommandLine`), but for a here-document, whose text it would read as commands: a
/// caller passes over a line that has one.
pub fn split(source: &str) -> Line {
    let text: Vec<char> = source.chars().collect();
    let mut splitting = Splitting::default();
    let at = |index: usize| text.get(index).copied();
    let starts = |index: usize, with: &str| {
        let mut from = index;
        with.chars().all(|c| {
            from += 1;
            at(from - 1) == Some(c)
        })
    };
    let mut index = 0;
    while let Some(char) = at(index) {
        match char {
            '\'' => {
                splitting.quoted();
                index += 1;
                while let Some(inner) = at(index).filter(|c| *c != '\'') {
                    splitting.word.push(inner);
                    index += 1;
                }
                index += 1;
                continue;
            }
            '"' => {
                splitting.quoted();
                index += 1;
                while let Some(inner) = at(index).filter(|c| *c != '"') {
                    let next = at(index + 1);
                    if let ('\\', Some(escaped @ ('"' | '\\' | '$' | '`'))) = (inner, next) {
                        splitting.word.push(escaped);
                        index += 2;
                        continue;
                    }
                    splitting.opaque |= inner == '`' || (inner == '$' && next == Some('('));
                    splitting.word.push(inner);
                    index += 1;
                }
                index += 1;
                continue;
            }
            '\\' => {
                splitting.quoted();
                splitting.word.extend(at(index + 1));
                index += 2;
                continue;
            }
            // `$'…'`, quoted as C is, where `\'` doesn't end it: kept as written.
            '$' if at(index + 1) == Some('\'') => {
                splitting.quoted();
                let mut end = index + 2;
                while let Some(inner) = at(end).filter(|c| *c != '\'') {
                    end += if inner == '\\' { 2 } else { 1 };
                }
                splitting.word.push('$');
                splitting.word.extend(&text[index + 2..end.min(text.len())]);
                index = end + 1;
                continue;
            }
            // A comment, from a word's start to the line's end: nothing in it runs, and what follows the line does.
            '#' if !splitting.in_word => {
                while at(index).is_some_and(|c| c != '\n') {
                    index += 1;
                }
                continue;
            }
            _ => {}
        }
        splitting.opaque |= char == '`' || (char == '$' && at(index + 1) == Some('('));
        let separator = SEPARATORS.iter().find(|one| starts(index, one));
        if let Some(separator) = separator.filter(|one| **one != "&" || !starts(index, "&>")) {
            splitting.end_command(separator);
            index += separator.len();
            continue;
        }
        if let Some(redirect) = REDIRECTS.iter().find(|one| starts(index, one)) {
            splitting.redirect(redirect);
            index += redirect.len();
            // `2>&1`, `>&2`: a redirect to another stream, not to a file.
            if at(index) == Some('&') {
                let stream: String = (index + 1..)
                    .map_while(|i| at(i).filter(|c| c.is_ascii_digit() || *c == '-'))
                    .collect();
                if !stream.is_empty() {
                    index += 1 + stream.len();
                    splitting.operator(format!("&{stream}"));
                }
            }
            continue;
        }
        if char == ' ' || char == '\t' {
            splitting.end_word();
        } else {
            splitting.word.push(char);
            splitting.in_word = true;
        }
        index += 1;
    }
    splitting.end_command("");
    Line {
        commands: splitting.commands,
        opaque: splitting.opaque,
    }
}

/// A line as far as it is split.
#[derive(Default)]
struct Splitting {
    commands: Vec<Command>,
    words: Vec<String>,
    operators: Vec<usize>,
    word: String,
    in_word: bool,
    /// The word in progress has a quoted or escaped part.
    literal: bool,
    opaque: bool,
}

impl Splitting {
    fn quoted(&mut self) {
        self.in_word = true;
        self.literal = true;
    }

    fn end_word(&mut self) {
        let word = std::mem::take(&mut self.word);
        if std::mem::take(&mut self.in_word) {
            self.words.push(word);
        }
        self.literal = false;
    }

    fn end_command(&mut self, end: &'static str) {
        self.end_word();
        let operators = std::mem::take(&mut self.operators);
        let words = std::mem::take(&mut self.words);
        if !words.is_empty() {
            self.commands.push(Command {
                words,
                end,
                operators,
            });
        }
    }

    fn operator(&mut self, word: String) {
        self.operators.push(self.words.len());
        self.words.push(word);
    }

    fn redirect(&mut self, redirect: &str) {
        // `1>file`: the descriptor belongs to the redirect, not to the arguments.
        let descriptor = self.in_word
            && !self.literal
            && !self.word.is_empty()
            && self.word.bytes().all(|byte| byte.is_ascii_digit());
        if descriptor && [">", ">>", "2>"].contains(&redirect) {
            self.word.clear();
            self.in_word = false;
        }
        self.end_word();
        self.operator(redirect.to_owned());
    }
}

/// The words a shell reads before a command it runs: `then rm …`.
const KEYWORDS: [&str; 9] = [
    "if", "then", "else", "elif", "do", "while", "until", "!", "{",
];

fn all_of(word: &str, character: char) -> bool {
    !word.is_empty() && word.chars().all(|c| c == character)
}

/// A command without the words that only run it (`unwrapped`): shell keywords, a subshell's parentheses, variable
/// assignments, `sudo`, `env`, `command`, `time`… with where what it runs starts among the words as written: a `)` alone
/// taken from the end (`ls )`) moves none of them.
pub fn unwrapped(written: &[String]) -> (Vec<String>, usize) {
    let mut command: Vec<String> = written.to_vec();
    // A subshell's or a group's command, and one a shell keyword starts: `(rm …)`, `{ rm …; }`, `do rm …`, `! rm …`; a
    // parenthesis may stand as a word of its own: `( rm … )`, `( ( rm … ) )`.
    while let Some(first) = command.first() {
        if KEYWORDS.contains(&first.as_str()) || all_of(first, '(') {
            command.remove(0);
        } else if first.starts_with('(') {
            command[0] = first.trim_start_matches('(').to_owned();
        } else {
            break;
        }
    }
    let before = written.len() - command.len();
    while command.len() > 1 && command.last().is_some_and(|word| all_of(word, ')')) {
        command.pop();
    }
    if written.first().is_some_and(|word| word.starts_with('('))
        && let Some(last) = command.last_mut()
        && !all_of(last, ')')
    {
        let kept = last.trim_end_matches(')').len();
        last.truncate(kept);
    }
    let word = |index: usize| command.get(index).map_or("", String::as_str);
    let past_flags = |mut index: usize, valued: &[&str]| {
        while word(index).starts_with('-') {
            index += if valued.contains(&word(index)) { 2 } else { 1 };
        }
        index
    };
    let mut index = 0;
    while index < command.len() {
        let one = word(index);
        // The Flatpak bridge is an ordinary wrapper.
        if one.rsplit('/').next() == Some("flatpak-spawn") {
            index += 1;
            while word(index).starts_with('-') {
                if word(index) == "--" {
                    index += 1;
                    break;
                }
                let valued = [
                    "--env",
                    "--unset-env",
                    "--directory",
                    "--sandbox-expose",
                    "--sandbox-expose-ro",
                ];
                index += if valued.contains(&word(index)) { 2 } else { 1 };
            }
        } else if one == "timeout" {
            // `timeout [options] 60 cmd`: its options, then how long, then the command.
            index = past_flags(index + 1, &["-s", "-k", "--signal", "--kill-after"]) + 1;
        } else if assigns(one)
            || [
                "sudo",
                "command",
                "builtin",
                "exec",
                "env",
                "nice",
                "time",
                "nohup",
                "caffeinate",
            ]
            .contains(&one)
        {
            // `sudo -u x`, `env -i`, `nice -n 5`: their options too.
            index = past_flags(index + 1, &["-u", "-n", "-g"]);
        } else {
            break;
        }
    }
    let words = command.split_off(index.min(command.len()));
    (words, before + index)
}

/// `/^[A-Za-z_][A-Za-z0-9_]*=/`.
fn assigns(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

const OUTPUT_REDIRECTS: [&str; 4] = [">>", "&>", "2>", ">"];

/// Programs that only trim or filter what a command printed, when it pipes into them.
const PLUMBING: [&str; 3] = ["tail", "head", "grep"];

/// A command's words without where its output goes: `2>&1`, `> out.log`.
fn without_redirects(words: &[String], operators: &[usize]) -> Vec<String> {
    let is_output = |index: usize| {
        operators.contains(&index)
            && words
                .get(index)
                .is_some_and(|word| OUTPUT_REDIRECTS.contains(&word.as_str()))
    };
    let mut kept = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let stream = operators.contains(&index) && word.starts_with('&');
        // The word a redirect writes to goes with it.
        let written = index > 0 && is_output(index - 1);
        if !is_output(index) && !stream && !written {
            kept.push(word.clone());
        }
    }
    kept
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

/// Flags whose value is a place, such as a config file, that a reader has no use for at a glance: `--config ../../a/b.ts`.
fn is_place_flag(flag: &str) -> bool {
    let name = flag.strip_prefix("--").or_else(|| flag.strip_prefix('-'));
    let places = [
        "config",
        "configfile",
        "config-file",
        "cwd",
        "root",
        "project",
        "tsconfig",
        "envfile",
        "env-file",
        "prefix",
        "dir",
        "workspace",
    ];
    name.is_some_and(|name| places.contains(&name.to_ascii_lowercase().as_str()))
}

fn looks_like_place(value: &str) -> bool {
    // `/^[a-z][a-z0-9+.-]*:\/\//i`: an address, not a place.
    let address = value.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    value.contains(['/', '\\']) && !address
}

/// A program kept in a package manager's folder: `/(?:^|[/\\])node_modules[/\\]\.bin[/\\]([^/\\]+)$/`.
fn in_bin_folder(word: &str) -> Option<&str> {
    let parts: Vec<&str> = word.split(['/', '\\']).collect();
    match parts.as_slice() {
        [.., "node_modules", ".bin", program] if !program.is_empty() => Some(program),
        _ => None,
    }
}

/// A command's last meaningful part (ADR-044): its program without the folder a package manager keeps it in or the runner
/// that fetches it, and without the flags that only say where a file is: `node_modules/.bin/vp dev --config ../../a/b.ts`
/// reads `vp dev`.
fn plainer(words: Vec<String>) -> Vec<String> {
    let mut rest = words.as_slice();
    let runner = FETCHERS
        .iter()
        .find(|one| rest.len() >= one.len() && one.iter().zip(rest).all(|(a, b)| a == b));
    if let Some(runner) = runner.filter(|runner| rest.len() > runner.len()) {
        rest = &rest[runner.len()..];
        while rest.len() > 1 && FETCHER_FLAGS.contains(&rest[0].as_str()) {
            rest = &rest[1..];
        }
    }
    let mut kept = Vec::new();
    let mut at = 0;
    while let Some(word) = rest.get(at) {
        at += 1;
        if at == 1 {
            kept.push(in_bin_folder(word).unwrap_or(word).to_owned());
            continue;
        }
        if word.starts_with('-') {
            let (flag, joined) = match word.split_once('=') {
                Some((flag, joined)) => (flag, Some(joined)),
                None => (word.as_str(), None),
            };
            if is_place_flag(flag) {
                match joined {
                    Some(joined) if looks_like_place(joined) => continue,
                    None if rest.get(at).is_some_and(|next| looks_like_place(next)) => {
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

fn say_word(word: &str) -> String {
    let bare = |c: char| !js::is_space(c) && !"'\"\\;&|<>()`".contains(c);
    if word.is_empty() {
        "''".to_owned()
    } else if word.chars().all(bare) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// A command line as the person reads it at a glance (`shortCommand`): what it runs, without the `cd <dir> &&` an agent
/// puts first, variable assignments, `timeout N` and the like, or the plumbing after it (`2>&1`, `| tail -20`); a program
/// without its `node_modules/.bin/` or the `npx` that fetches it, and without flags that only name a file. The line itself
/// is never changed; this is only what to show of it. A line that only changes folder, or that has parts the shell works
/// out when it runs, is shown as written.
pub fn short_command(text: &str) -> String {
    let whole = js::trim(text);
    // A here-document is shown as written too, so `split` never meets one.
    if whole.contains("<<") {
        return whole.to_owned();
    }
    let Line { commands, opaque } = split(whole);
    if opaque {
        return whole.to_owned();
    }
    let mut kept = commands.as_slice();
    // Leading `cd dir &&`, however many.
    while let [first, _, ..] = kept
        && ["cd", "pushd"].contains(&first.words[0].as_str())
        && ["&&", ";", "\n"].contains(&first.end)
    {
        kept = &kept[1..];
    }
    // Trailing `| tail -20`, `| grep x`, only where something comes before the pipe.
    while let [.., before, last] = kept
        && before.end == "|"
        && unwrapped(&last.words)
            .0
            .first()
            .is_some_and(|program| PLUMBING.contains(&program.as_str()))
    {
        kept = &kept[..kept.len() - 1];
    }
    let mut said = String::new();
    for (index, command) in kept.iter().enumerate() {
        // Words dropped from the front move where the operators are.
        let (words, from) = unwrapped(&command.words);
        let operators: Vec<usize> = command
            .operators
            .iter()
            .filter_map(|at| at.checked_sub(from))
            .collect();
        let shown = plainer(without_redirects(&words, &operators));
        if shown.is_empty() {
            continue;
        }
        let shown: Vec<String> = shown.iter().map(|word| say_word(word)).collect();
        said.push_str(&shown.join(" "));
        if index + 1 < kept.len() {
            said.push_str(match command.end {
                "&&" => " && ",
                "||" => " || ",
                "|" => " | ",
                "&" => " & ",
                _ => "; ",
            });
        }
    }
    // A line that is only a `cd`, or only plumbing, has nothing to shorten to.
    match js::trim(&said) {
        "" => whole.to_owned(),
        said => said.to_owned(),
    }
}
