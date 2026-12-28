//! A command line without the text its quoted heredocs hold.

use std::cell::OnceCell;

use super::{Words, name_of};
use crate::effort::Effort;
use crate::js::{self, Pattern, pattern::patterns};

/// An assignment, `NAME=` or `NAME+=`, at a word's start.
pub static ASSIGNMENT: std::sync::LazyLock<Pattern> =
    std::sync::LazyLock::new(|| Pattern::new(r"^([A-Za-z_][A-Za-z0-9_]*)\+?="));

patterns! {
    /// An assignment to a variable that changes which program, or which configuration, a later command runs with.
    CHANGES_WHAT_RUNS = new(r"^(?:PATH|IFS|ENV|BASH_ENV|BASH_FUNC_.*|SHELL|LD_.*|DYLD_.*|GIT_.*|GH_.*|GLAB_.*|XDG_CONFIG_HOME|HOME)\+?=");
    /// Interpreters that read a script in their own language, not the shell's: `python3 - <<'EOF'`.
    SCRIPT_LANGUAGES = new(r"^(python[\d.]*|node|ruby|perl|php|bun|deno)$");
    /// Where a heredoc starts: its operator, and the word that closes it.
    OPENER = new(r#"^<<(-?)[ \t]*((?:[^\s;&|<>()'"\\]|'[^']*'|"[^"]*"|\\.)+)"#);
}

/// Programs that take what they read as text, never as a script they run (and none of them runs a program of their own from it).
const READS_TEXT_ONLY: [&str; 13] = [
    "cat", "tee", "head", "tail", "sort", "uniq", "wc", "tr", "cut", "grep", "jq", "diff", "base64",
];

/// Programs with subcommands, and the built-in ones that take text: a configured alias (`git -calias.run='!sh' run`) can
/// run anything but can never shadow a built-in, so only these are text. Anything else, or an option before the
/// subcommand, is not known to be.
fn text_subcommands(program: &str) -> Option<&'static [&'static str]> {
    match program {
        "git" => Some(&[
            "commit",
            "tag",
            "notes",
            "merge",
            "stash",
            "am",
            "apply",
            "commit-tree",
            "hash-object",
            "mktag",
        ]),
        "gh" => Some(&["pr", "issue", "release", "gist", "api", "discussion"]),
        "glab" => Some(&["mr", "issue", "release", "api"]),
        _ => None,
    }
}

/// Builtins that redefine, or may redefine, what a name runs for the commands after them.
const REDEFINES_NAMES: [&str; 15] = [
    "alias", "function", "export", "declare", "typeset", "readonly", "unalias", "hash", "set",
    "shopt", "enable", "source", ".", "eval", "exec",
];

/// Where a command's program is among its words, past the variables it sets.
fn program_at(words: &[String]) -> Option<usize> {
    words.iter().position(|word| !ASSIGNMENT.test(word))
}

/// Whether a command (as words) changes what a name runs afterwards, or what it runs with: a variable such as PATH, or a builtin that defines names.
fn changes_names(words: &[String]) -> bool {
    let at = program_at(words);
    js::part(words, 0, at.unwrap_or(words.len()))
        .iter()
        .any(|word| CHANGES_WHAT_RUNS.test(word))
        || at.is_some_and(|at| REDEFINES_NAMES.contains(&js::word(words, at)))
}

/// Whether a command's input is text to it: nothing to run, or a bare name from the list, or a built-in subcommand that takes text.
fn takes_text(words: &[String]) -> bool {
    if changes_names(words) {
        return false;
    }
    let Some(at) = program_at(words) else {
        return true;
    };
    let name = js::word(words, at);
    match text_subcommands(name) {
        None => READS_TEXT_ONLY.contains(&name),
        Some(subcommands) => subcommands.contains(&js::word(words, at + 1)),
    }
}

/// Whether a command takes a heredoc's body as text or as a script in a language other than the shell's, whose words
/// aren't commands: `python3 -`, `node`. What such a script does the rules can't read either way.
pub fn takes_script(words: &[String]) -> bool {
    if takes_text(words) {
        return true;
    }
    if changes_names(words) {
        return false;
    }
    let program = words
        .iter()
        .find(|word| !ASSIGNMENT.test(word))
        .map_or("", String::as_str);
    SCRIPT_LANGUAGES.test(name_of(program))
}

/// The commands of a pipeline, and of what is grouped with it in parentheses: the readers a heredoc's body can reach.
#[derive(Default)]
struct Group {
    commands: Vec<Words>,
    /// Whether every one of them only reads, once asked.
    reads: OnceCell<bool>,
}

struct Heredoc {
    end: String,
    tabs: bool,
    quoted: bool,
    /// Its group, among all of the line's.
    group: usize,
    /// An earlier command defined a function or alias or changed PATH or the like, so a bare name may not be the program it seems.
    shadowed: bool,
}

/// A piece of the line: as it is, or a body and its closing line, dropped at the end if its heredoc is quoted and only text readers are in its group.
enum Chunk {
    Text(String),
    Held {
        text: String,
        heredoc: Heredoc,
        closed: bool,
    },
}

/// The commands of a line as they are read, for what they say of its heredocs.
struct Readers {
    groups: Vec<Group>,
    command: Words,
    word: String,
    in_word: bool,
    /// Parentheses open outside quotes: what is in them is grouped with whatever they are redirected to.
    depth: usize,
    /// A `|` ended the last command, so a newline goes on with the same pipeline.
    piped: bool,
    /// Some command so far may have changed what a name runs.
    shadowed: bool,
}

impl Readers {
    fn end_word(&mut self) {
        if self.in_word {
            self.command.push(std::mem::take(&mut self.word));
            self.piped = false;
        }
        self.word.clear();
        self.in_word = false;
    }

    fn end_command(&mut self) {
        self.end_word();
        let command = std::mem::take(&mut self.command);
        if changes_names(&command) {
            self.shadowed = true;
        }
        if let Some(group) = self.groups.last_mut() {
            group.commands.push(command);
        }
    }

    fn end_group(&mut self) {
        self.end_command();
        if self.depth == 0 {
            self.groups.push(Group::default());
        }
    }
}

/// The word that closes a heredoc, without its quotes: `text.replace(/'([^']*)'|"([^"]*)"|\\(.)/g, '$1$2$3')`.
fn unquoted(written: &str) -> String {
    let mut out = String::with_capacity(written.len());
    let mut at = 0;
    while let Some(c) = js::char_at(written, at) {
        at += c.len_utf8();
        match c {
            '\'' | '"' => match js::find_from(written, c, at) {
                Some(close) => {
                    out.push_str(js::slice(written, at, close));
                    at = close + 1;
                }
                None => out.push(c),
            },
            '\\' => match js::char_at(written, at) {
                Some(next) if !js::ends_line(next) => {
                    out.push(next);
                    at += next.len_utf8();
                }
                _ => out.push(c),
            },
            c => out.push(c),
        }
    }
    out
}

/// A command line without the bodies of its quoted heredocs (`<<'EOF'`, `<<"EOF"`, `<<-'EOF'`, `<<\EOF`): the shell takes
/// that text literally, so it runs nothing, whatever backticks or words like `push` it holds. A body stays wherever it
/// could be more than text: an unquoted heredoc's (the shell expands `$(…)` and backticks in it), one that is never
/// closed, and one read by any command not known to take only text, anywhere in its pipeline (`sh <<'EOF'`,
/// `cat <<'EOF' | sh`, a function or script, a continued line): there the rules judge it as they would have, as a
/// command. The operator and the line it is on stay; the body and its closing line go. Comments are skipped, as
/// `# <<'EOF'` opens nothing. `reads` says which commands leave a body unread as commands: those that take only text,
/// unless the caller says more.
pub fn without_quoted_heredocs(
    text: &str,
    reads: Option<fn(&[String]) -> bool>,
    effort: &Effort,
) -> String {
    let reads = reads.unwrap_or(takes_text);
    if !text.contains("<<") {
        return text.to_owned();
    }
    if !effort.spend(text.len()) {
        return String::new();
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut out = String::new();
    let mut pending: Vec<Heredoc> = Vec::new();
    let mut line = Readers {
        groups: vec![Group::default()],
        command: Vec::new(),
        word: String::new(),
        in_word: false,
        depth: 0,
        piped: false,
        shadowed: false,
    };
    let mut quote: Option<char> = None;
    let mut index = 0;
    let mut before = '\0';
    while let Some(c) = js::char_at(text, index) {
        let last = std::mem::replace(&mut before, c);
        let after = index + c.len_utf8();
        let next = js::char_at(text, after);
        if let Some(open) = quote {
            out.push(c);
            index = after;
            if let ('\\', '"', Some(next)) = (c, open, next) {
                out.push(next);
                line.word.push(next);
                before = next;
                index += next.len_utf8();
            } else if c == open {
                quote = None;
            } else {
                line.word.push(c);
            }
            continue;
        }
        if c == '\\' {
            out.push(c);
            index = after;
            if let Some(next) = next {
                out.push(next);
                before = next;
                index += next.len_utf8();
            }
            // A backslash before a newline joins the lines: the word goes on, and so does the command.
            if next != Some('\n') {
                line.word.extend(next);
                line.in_word = true;
            }
            continue;
        }
        if c == '#' && (index == 0 || js::is_space(last) || ";&|(".contains(last)) {
            let end = js::find_from(text, '\n', index).unwrap_or(text.len());
            let comment = js::slice(text, index, end);
            out.push_str(comment);
            before = comment.chars().next_back().unwrap_or(c);
            index = end;
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            line.in_word = true;
            out.push(c);
            index = after;
            continue;
        }
        let rest = js::from(text, index);
        if rest.starts_with("<<<") {
            line.end_word();
            out.push_str("<<<");
            index += 3;
            continue;
        }
        if rest.starts_with("<<")
            && js::byte(text, index + 2) != Some(b'(')
            && let Some([Some(opener), dash, Some(written)]) = OPENER.exec::<3>(rest)
        {
            line.end_word();
            pending.push(Heredoc {
                end: unquoted(written),
                tabs: dash == Some("-"),
                quoted: written.contains(['\'', '"', '\\']),
                group: line.groups.len() - 1,
                shadowed: line.shadowed,
            });
            out.push_str(opener);
            before = opener.chars().next_back().unwrap_or(c);
            index += opener.len();
            continue;
        }
        out.push(c);
        index = after;
        // The separator's second character, where it has one.
        let mut double = |wanted: char| {
            let is = next == Some(wanted);
            if is {
                out.push(wanted);
                index += 1;
                before = wanted;
            }
            is
        };
        match c {
            ' ' | '\t' | '<' | '>' => line.end_word(),
            ';' => line.end_group(),
            '&' => {
                // `2>&1`, `>&2` and `&>` are redirects; `&&` and a lone `&` end a command list.
                if last == '>' || last == '<' || next == Some('>') {
                    line.end_word();
                } else {
                    double('&');
                    line.end_group();
                }
            }
            '|' => {
                if last == '>' {
                    line.end_word();
                } else if double('|') {
                    line.end_group();
                } else {
                    double('&');
                    line.end_command();
                    line.piped = true;
                }
            }
            '(' => {
                // A word right before `(` that is not `$(` or `<(` is a function being defined (`cat() { sh; }`).
                if line.in_word && !line.word.ends_with('$') && line.command.is_empty() {
                    line.shadowed = true;
                }
                if !line.in_word
                    && line.command.len() == 1
                    && js::trim_start(js::from(text, index)).starts_with(')')
                {
                    line.shadowed = true;
                }
                line.end_command();
                line.depth += 1;
            }
            ')' => {
                line.end_command();
                line.depth = line.depth.saturating_sub(1);
            }
            '\n' => {
                if line.piped {
                    line.end_command();
                } else {
                    line.end_group();
                }
            }
            c => {
                line.word.push(c);
                line.in_word = true;
            }
        }
        if c == '\n' {
            for heredoc in pending.drain(..) {
                // Up to and including the line that closes it, or the end of the text where nothing does.
                let (body, closed, to) = body_of(text, index, &heredoc);
                index = to;
                chunks.push(Chunk::Text(std::mem::take(&mut out)));
                chunks.push(Chunk::Held {
                    text: body,
                    heredoc,
                    closed,
                });
            }
        }
    }
    line.end_command();
    chunks.push(Chunk::Text(out));
    let only_read = |at: usize| {
        line.groups.get(at).is_some_and(|group| {
            *group
                .reads
                .get_or_init(|| group.commands.iter().all(|command| reads(command)))
        })
    };
    chunks
        .into_iter()
        .map(|chunk| match chunk {
            Chunk::Text(text) => text,
            Chunk::Held {
                heredoc, closed, ..
            } if closed && heredoc.quoted && !heredoc.shadowed && only_read(heredoc.group) => {
                String::new()
            }
            Chunk::Held { text, .. } => text,
        })
        .collect()
}

/// A heredoc's body from a place in the line, whether it is closed, and where what follows it starts.
fn body_of(text: &str, from: usize, heredoc: &Heredoc) -> (String, bool, usize) {
    let mut body = String::new();
    let mut index = from;
    while index < text.len() {
        let stop = js::find_from(text, '\n', index);
        let line = js::slice(text, index, stop.unwrap_or(text.len()));
        index = stop.map_or(text.len(), |stop| stop + 1);
        body.push_str(line);
        body.push('\n');
        let bare = if heredoc.tabs {
            line.trim_start_matches('\t')
        } else {
            line
        };
        if bare == heredoc.end {
            return (body, true, index);
        }
    }
    (js::from(text, from).to_owned(), false, index)
}
