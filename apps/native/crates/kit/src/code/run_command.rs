//! The command a run of the project runs, read for a person (`lib/code/runCommand.ts`): the folder it runs in (its
//! leading `cd`), what it sets first (NAME=value), the program by its own name (no ../../node_modules/.bin/ in front),
//! what it is asked to do (its words before the first option), and each option with its value. Only how it reads:
//! Copy still copies the command as it ran.

use super::js;

/// An option of a command, with its value where it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOption {
    pub flag: String,
    pub value: Option<String>,
    /// Written --flag=value, not --flag value.
    pub joined: bool,
}

/// A command, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadCommand {
    pub dir: Option<String>,
    pub env: Vec<(String, String)>,
    pub program: String,
    /// Its words before the first option: dev, run dev.
    pub words: Vec<String>,
    pub options: Vec<CommandOption>,
}

/// Its words: split on whitespace outside quotes and $( ).
fn words_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    for ch in text.chars() {
        if let Some(open) = quote {
            word.push(ch);
            if ch == open {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            word.push(ch);
        } else if ch == '(' || ch == ')' {
            depth += if ch == '(' { 1 } else { -1 };
            word.push(ch);
        } else if js::is_space(ch) && depth <= 0 {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        } else {
            word.push(ch);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Its quotes off, where they hold the whole of it.
fn unquoted(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
            && !inner.contains(quote)
        {
            return inner;
        }
    }
    value
}

/// A leading `cd dir && `: `^cd\s+("[^"]*"|'[^']*'|\S+)\s*&&\s*`, as a regex finds it, giving where it ends and the
/// folder as written.
fn leading_cd(text: &str) -> Option<(usize, &str)> {
    let rest = text.strip_prefix("cd")?;
    let arg = js::trim_start(rest);
    if arg.len() == rest.len() {
        return None;
    }
    let from = text.len() - arg.len();
    // What follows the folder: `\s*&&\s*`, and where that ends.
    let joined = |end: usize| {
        let after = js::trim_start(&text[end..]);
        let after = after.strip_prefix("&&")?;
        Some(text.len() - js::trim_start(after).len())
    };
    for quote in ['"', '\''] {
        if let Some(inner) = arg.strip_prefix(quote)
            && let Some(close) = inner.find(quote)
        {
            let end = from + close + 2;
            if let Some(done) = joined(end) {
                return Some((done, &text[from..end]));
            }
        }
    }
    // `\S+`, as long as it can be with `&&` still after it.
    let word = arg.find(js::is_space).unwrap_or(arg.len());
    let mut ends: Vec<usize> = arg[..word]
        .char_indices()
        .map(|(at, c)| from + at + c.len_utf8())
        .collect();
    ends.reverse();
    ends.into_iter()
        .find_map(|end| joined(end).map(|done| (done, &text[from..end])))
}

/// Sets a variable: `^[A-Za-z_][A-Za-z0-9_]*=`.
fn sets(word: &str) -> bool {
    let Some(at) = word.find('=') else {
        return false;
    };
    let name = &word.as_bytes()[..at];
    name.first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// Where a program's path ends in `node_modules/.bin/`, through folders alone: `^(?:\.{1,2}\/)*(?:[\w.@-]+\/)*
/// node_modules\/\.bin\/`, the longest a regex matches.
fn bin_prefix(program: &str) -> usize {
    const BIN: &str = "node_modules/.bin/";
    let folder = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'-');
    let mut at = 0;
    let mut found = 0;
    loop {
        if program[at..].starts_with(BIN) {
            found = at + BIN.len();
        }
        let Some(slash) = program[at..].find('/') else {
            return found;
        };
        let name = &program.as_bytes()[at..at + slash];
        if name.is_empty() || !name.iter().all(|b| folder(*b)) {
            return found;
        }
        at += slash + 1;
    }
}

/// A run's command, read for a person.
pub fn read_command(command: &str) -> ReadCommand {
    let mut rest = js::trim(command);
    let mut dir = None;
    if let Some((end, folder)) = leading_cd(rest) {
        dir = Some(unquoted(folder).to_owned());
        rest = &rest[end..];
    }
    let mut words = words_of(rest).into_iter().peekable();
    let mut env = Vec::new();
    while let Some(word) = words.next_if(|word| sets(word)) {
        let at = word.find('=').unwrap_or(word.len());
        env.push((word[..at].to_owned(), unquoted(&word[at + 1..]).to_owned()));
    }
    let program = words.next().unwrap_or_default();
    let program = program[bin_prefix(&program)..].to_owned();
    let mut lead = Vec::new();
    while let Some(word) = words.next_if(|word| !word.starts_with('-')) {
        lead.push(word);
    }
    let mut options = Vec::new();
    while let Some(word) = words.next() {
        let at = word.starts_with("--").then(|| word.find('=')).flatten();
        match at {
            Some(at) if at > 0 => options.push(CommandOption {
                flag: word[..at].to_owned(),
                value: Some(word[at + 1..].to_owned()),
                joined: true,
            }),
            _ => {
                let value = words.next_if(|next| !next.starts_with('-'));
                options.push(CommandOption {
                    flag: word,
                    value,
                    joined: false,
                });
            }
        }
    }
    ReadCommand {
        dir,
        env,
        program,
        words: lead,
        options,
    }
}

/// What it runs, at a glance, for a run with no name: vp dev, bun run dev.
pub fn command_at_glance(command: &str) -> String {
    let read = read_command(command);
    let glance = std::iter::once(read.program.as_str())
        .chain(read.words.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    match glance.is_empty() {
        true => js::trim(command).to_owned(),
        false => glance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(flag: &str, value: Option<&str>, joined: bool) -> CommandOption {
        CommandOption {
            flag: flag.into(),
            value: value.map(Into::into),
            joined,
        }
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn takes_its_folder_settings_program_words_and_options_apart() {
        assert_eq!(
            read_command(
                "cd packages/ui && PORT=6143 ../../node_modules/.bin/vp dev --config prototypes/x/vite.config.mjs --open"
            ),
            ReadCommand {
                dir: Some("packages/ui".into()),
                env: vec![("PORT".into(), "6143".into())],
                program: "vp".into(),
                words: strings(&["dev"]),
                options: vec![
                    option("--config", Some("prototypes/x/vite.config.mjs"), false),
                    option("--open", None, false),
                ],
            }
        );
    }

    #[test]
    fn keeps_a_quoted_folder_quoted_settings_and_subshells_whole() {
        assert_eq!(
            read_command(
                r#"cd "my app" && ALTHAR_PROFILE="$(mktemp -d -t althar fresh)" bun run dev --remote-debugging-port=9222"#
            ),
            ReadCommand {
                dir: Some("my app".into()),
                env: vec![(
                    "ALTHAR_PROFILE".into(),
                    "$(mktemp -d -t althar fresh)".into()
                )],
                program: "bun".into(),
                words: strings(&["run", "dev"]),
                options: vec![option("--remote-debugging-port", Some("9222"), true)],
            }
        );
    }

    #[test]
    fn reads_a_plain_command_as_it_is() {
        assert_eq!(
            read_command("npm run dev -- --host"),
            ReadCommand {
                program: "npm".into(),
                words: strings(&["run", "dev"]),
                options: vec![option("--", None, false), option("--host", None, false)],
                ..ReadCommand::default()
            }
        );
    }

    #[test]
    fn says_what_it_runs_at_a_glance() {
        assert_eq!(
            command_at_glance("cd web && ../../node_modules/.bin/vite --port 5173"),
            "vite"
        );
        assert_eq!(command_at_glance("bun run dev"), "bun run dev");
        assert_eq!(command_at_glance("   "), "");
        assert_eq!(command_at_glance("cd web && "), "cd web &&");
    }

    #[test]
    fn keeps_a_single_quoted_folder_a_subshell_and_a_flags_value() {
        assert_eq!(
            read_command(
                "cd 'my app' && FOO='bar baz' ./node_modules/.bin/vp build app --flag value"
            ),
            ReadCommand {
                dir: Some("my app".into()),
                env: vec![("FOO".into(), "bar baz".into())],
                program: "vp".into(),
                words: strings(&["build", "app"]),
                options: vec![option("--flag", Some("value"), false)],
            }
        );
        let read = read_command("echo $(echo hi there) --ok");
        assert_eq!(read.program, "echo");
        assert_eq!(read.words, strings(&["$(echo hi there)"]));
        assert_eq!(read.options, vec![option("--ok", None, false)]);
        assert_eq!(read_command("   "), ReadCommand::default());
    }

    #[test]
    fn finds_the_cd_a_regex_finds() {
        // `\S+` gives way to the `&&` written against it.
        assert_eq!(read_command("cd web&&vite").dir.as_deref(), Some("web"));
        // A quoted folder with nothing joined after it is read as a word that never ends in `&&`: no folder.
        assert_eq!(read_command("cd \"a b\" ls").dir, None);
        assert_eq!(bin_prefix("a/node_modules/.bin/node_modules/.bin/x"), 38);
        assert_eq!(bin_prefix("a b/node_modules/.bin/x"), 0);
    }
}
