//! What a run a task kept needs of its repository (packages/runtime/src/workspace/launches/keptRuns.ts;
//! docs/decisions/folders-and-runs.md, "What a project runs"): the files its command names, as the repository holds them,
//! from where it runs.

use std::collections::BTreeSet;

use althar_kit::js::{self, patterns};
use althar_rules::paths::{Paths, normalize_posix};

patterns! {
    /// A setting before a command: `PATH="…" vp dev`.
    SETTING = new(r"^[A-Za-z_][A-Za-z0-9_]*=");
    /// A file's extension.
    EXTENSION = any_case(r"\.[a-z][a-z0-9]*$");
}

/// A shell word, its quotes taken off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Word {
    text: String,
    /// It holds what the shell works out (`$x`, `` `x` ``, `*`).
    dynamic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(Word),
    /// Between commands (`&&`, `;`, `|`).
    Between,
    /// A redirection (`>`, `2>&1`); the next word is where it goes, or isn't.
    Redirect(bool),
}

/// The word being read, once one is begun.
#[derive(Default)]
struct Reading {
    tokens: Vec<Token>,
    word: Option<Word>,
}

impl Reading {
    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_default()
    }

    fn end(&mut self) {
        self.tokens.extend(self.word.take().map(Token::Word));
    }
}

/// A command's words and operators as a POSIX shell reads them, quotes and backslashes respected; none where it can't be
/// read (a quote never closed).
fn shell_words(command: &str) -> Option<Vec<Token>> {
    let mut read = Reading::default();
    let mut rest = command.chars().peekable();
    while let Some(char) = rest.next() {
        match char {
            '\'' => {
                let word = read.word();
                loop {
                    match rest.next()? {
                        '\'' => break,
                        inner => word.text.push(inner),
                    }
                }
            }
            '"' => {
                let word = read.word();
                loop {
                    match rest.next()? {
                        '"' => break,
                        '\\' if rest.peek().is_some_and(|next| "$`\"\\\n".contains(*next)) => {
                            word.text.extend(rest.next());
                        }
                        inner => {
                            word.dynamic |= matches!(inner, '$' | '`');
                            word.text.push(inner);
                        }
                    }
                }
            }
            '\\' => {
                let next = rest.next();
                read.word().text.extend(next);
            }
            char if js::is_space(char) => read.end(),
            '&' | '|' | ';' => {
                read.end();
                if char != ';' {
                    rest.next_if_eq(&char);
                }
                read.tokens.push(Token::Between);
            }
            '<' | '>' => {
                // A word of digits just before it is the stream it redirects (`2>`).
                let word = read.word.as_ref();
                let stream = word.is_none_or(|word| {
                    !word.text.is_empty() && word.text.chars().all(|one| one.is_ascii_digit())
                });
                if stream {
                    read.word = None;
                } else {
                    read.end();
                }
                rest.next_if_eq(&char);
                let to_stream = rest.next_if_eq(&'&').is_some();
                if to_stream {
                    while rest
                        .next_if(|one| one.is_ascii_digit() || *one == '-')
                        .is_some()
                    {}
                }
                read.tokens.push(Token::Redirect(!to_stream));
            }
            char => {
                let word = read.word();
                word.dynamic |= "$`*?[".contains(char);
                word.text.push(char);
            }
        }
    }
    read.end();
    Some(read.tokens)
}

/// A word that names a file: with a folder in it, or a file's extension; never an option, an address, a package or an
/// install's own tool.
fn is_like_a_file(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with(['-', '~', '@'])
        && !word.contains("://")
        && !word.split('/').any(|part| part == "node_modules")
        && (word.contains('/') || EXTENSION.test(word))
}

/// What a command needs of where it runs: the files it names in its repository, and the folders outside it it changes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    pub files: Vec<String>,
    pub outside: Vec<String>,
}

/// The files a command names, as paths from the repository's root, from `within` (the folder in it the project is about),
/// following each `cd` before them, sorted, each once; and the folders outside the repository it changes to. None where they
/// can't be told for sure: what the shell works out, a quote never closed, or a `cd` that leaves the repository by a
/// relative path.
pub fn files_named(command: &str, within: Option<&str>) -> Option<Named> {
    let mut commands: Vec<Vec<Word>> = vec![Vec::new()];
    let mut target = false;
    for token in shell_words(command)? {
        match token {
            Token::Between => commands.push(Vec::new()),
            Token::Redirect(to) => target = to,
            // Where it writes (`> run.log`) isn't what it needs.
            Token::Word(_) if target => target = false,
            Token::Word(word) => commands.last_mut()?.push(word),
        }
    }
    let leaves = |path: &str| path == ".." || path.starts_with("../");
    let paths = Paths::posix("/");
    let mut folder = normalize_posix(within.unwrap_or("."));
    let mut outside_at: Option<String> = None;
    let (mut files, mut outside) = (BTreeSet::new(), BTreeSet::new());
    for words in &commands {
        // Settings before the command name nothing of the repository's.
        let settings = words.iter().take_while(|word| SETTING.test(&word.text));
        let words = &words[settings.count()..];
        let Some(first) = words.first() else {
            continue;
        };
        if first.text == "cd" {
            let to = words.get(1).filter(|to| !to.dynamic)?;
            if to.text.starts_with('/') {
                let at = normalize_posix(&to.text);
                outside.insert(at.clone());
                outside_at = Some(at);
            } else if let Some(at) = &mut outside_at {
                *at = paths.join(&[at, &to.text]);
            } else {
                folder = paths.join(&[&folder, &to.text]);
                if leaves(&folder) {
                    return None;
                }
            }
            continue;
        }
        // In a folder outside the repository, what it names there is that folder's.
        if outside_at.is_some() {
            continue;
        }
        for word in words {
            // What the shell works out (`"$CONFIG"`, `lab/*.ts`) may be any file, whatever it looks like unexpanded.
            if word.dynamic {
                return None;
            }
            // `--config=lab/x.ts` names what follows the `=`.
            let text = word.text.as_str();
            let named = text.split_once('=').filter(|_| text.starts_with('-'));
            let value = named.map_or(text, |(_, value)| value);
            if !is_like_a_file(value) || value.starts_with('/') {
                continue;
            }
            let path = paths.join(&[&folder, value]);
            if !leaves(&path) {
                files.insert(path);
            }
        }
    }
    let sorted = |all: BTreeSet<String>| {
        let mut all: Vec<String> = all.into_iter().collect();
        all.sort_by(|a, b| js::by_units(a, b));
        all
    };
    Some(Named {
        files: sorted(files),
        outside: sorted(outside),
    })
}
