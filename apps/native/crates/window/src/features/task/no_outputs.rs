//! A task's outputs before it has made anything (the renderer's `outputs/NoOutputsView.tsx`): what is true, by how the
//! task stands, and the files its lead has looked at, the latest first.

use althar_contract::{TaskPhase, ThreadItem, ThreadSnapshot};
use althar_words::words;

/// Commands that read the files they are given, each with those of its options that take a value, which isn't a file.
const READERS: [(&str, &[&str]); 8] = [
    ("cat", &[]),
    ("nl", &["-b", "-s", "-w", "-v", "-i"]),
    ("head", &["-n", "-c"]),
    ("tail", &["-n", "-c"]),
    ("less", &[]),
    ("bat", &["-r", "--line-range", "-l", "--language"]),
    ("wc", &[]),
    ("sed", &["-e", "-f"]),
];

/// A line's commands, as `;`, `&&`, `||`, `|` and new lines part them, outside quotes.
fn commands_of(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            }
            part.push(c);
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            part.push(c);
        } else if matches!(c, ';' | '|' | '\n') || (c == '&' && chars.peek() == Some(&'&')) {
            if chars.peek() == Some(&c) {
                chars.next();
            }
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(c);
        }
    }
    parts.push(part);
    parts
}

/// Words as a shell splits them, near enough: quotes kept together, not expanded.
fn words_of(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while let Some(first) = rest.chars().next() {
        let quoted = (first == '\'' || first == '"')
            .then(|| rest[1..].find(first))
            .flatten();
        let end = match quoted {
            Some(end) => {
                words.push(rest[1..=end].to_owned());
                end + 2
            }
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                words.push(rest[..end].to_owned());
                end
            }
        };
        rest = rest[end..].trim_start();
    }
    words
}

/// What a shell is given to run (`zsh -lc "…"`), else the command itself.
fn inner_of(command: &str) -> &str {
    let shell = || {
        let (name, rest) = command.trim().split_once(char::is_whitespace)?;
        let name = name.strip_prefix('/').unwrap_or(name);
        let name = name.strip_prefix("bin/").unwrap_or(name);
        let rest = rest.trim_start();
        let rest = rest
            .strip_prefix("-lc")
            .or_else(|| rest.strip_prefix("-c"))
            .filter(|_| matches!(name, "sh" | "bash" | "zsh"))?;
        let rest = rest.trim();
        let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        rest[1..].strip_suffix(quote)
    };
    shell().unwrap_or(command)
}

/// A redirect, whose file is written, or fed in, rather than read by name.
fn redirects(word: &str) -> bool {
    let word = word.trim_start_matches(|c: char| c.is_ascii_digit());
    matches!(word, ">" | ">>" | "<" | "&>")
}

/// The files a shell command reads, as an agent runs them to look at code: `cat a b`, `sed -n '1,80p' a`, `head -n 20 a`,
/// one after another with `;`, `&&` or `|`, and inside `zsh -lc "…"`. Anything else (a script, a glob, a variable) says
/// nothing.
pub fn reads_of(command: &str) -> Vec<String> {
    let mut files = Vec::new();
    // After a `cd`, a relative path is from somewhere this can't follow.
    let mut moved = false;
    for part in commands_of(inner_of(command)) {
        let words = words_of(&part);
        let Some((name, args)) = words.split_first() else {
            continue;
        };
        if name == "cd" || name == "pushd" {
            moved = true;
        }
        let Some((_, valued)) = READERS.iter().find(|(reader, _)| reader == name) else {
            continue;
        };
        // sed told to edit in place writes, rather than reads.
        let in_place = |arg: &String| {
            arg.starts_with("--in-place")
                || arg.strip_prefix('-').is_some_and(|flags| {
                    flags
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .next()
                        .is_some_and(|flags| flags.contains('i'))
                })
        };
        if name == "sed" && args.iter().any(in_place) {
            continue;
        }
        // sed's first word that isn't an option is its script, unless -e gave it one.
        let mut script = name == "sed" && !args.iter().any(|arg| arg == "-e");
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if redirects(arg) {
                args.next();
                continue;
            }
            if arg.starts_with('-') {
                if valued.contains(&arg.as_str()) {
                    args.next();
                }
                continue;
            }
            if script {
                script = false;
                continue;
            }
            let expands = arg.contains(['*', '?', '{', '}', '$', '<', '>', '(', ')', '`']);
            let path = arg.contains(['.', '/']) && !arg.starts_with(|c: char| c.is_ascii_digit());
            if !expands && path && (!moved || arg.starts_with('/')) {
                files.push(arg.clone());
            }
        }
    }
    files
}

/// A path with its `.` and `..` resolved as far as it says: `src/../a.ts` is `a.ts`, `../a.ts` stays outside.
fn normal(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        if segment == "." || (segment.is_empty() && !out.is_empty()) {
            continue;
        }
        if segment == ".."
            && out
                .last()
                .is_some_and(|last| *last != ".." && !last.is_empty())
        {
            out.pop();
        } else {
            out.push(segment);
        }
    }
    out.join("/")
}

/// The files a task's lead has looked at, the latest first, each once, as paths in the task's folder. Its own files
/// elsewhere (an agent's memory, its settings) aren't the task's, and aren't listed.
pub fn looked_of(worktree: Option<&str>, items: &[ThreadItem]) -> Vec<String> {
    let root = worktree.unwrap_or_default();
    let root = root.strip_suffix('/').unwrap_or(root);
    let inside = |path: &str| {
        let path = normal(path);
        if path.starts_with('/') {
            return path
                .strip_prefix(root)
                .filter(|_| !root.is_empty())
                .and_then(|rest| rest.strip_prefix('/'))
                .map(str::to_owned);
        }
        (!path.starts_with("../") && path != ".." && !path.starts_with('~')).then_some(path)
    };
    let mut seen: Vec<String> = Vec::new();
    for item in items.iter().rev() {
        let ThreadItem::ToolCallItem(item) = item else {
            continue;
        };
        let read = item
            .content
            .command
            .as_deref()
            .map(reads_of)
            .unwrap_or_default();
        let paths = item
            .content
            .locations
            .iter()
            .map(|location| location.path.as_str())
            .chain(read.iter().rev().map(String::as_str));
        for path in paths.filter_map(inside).filter(|path| !path.is_empty()) {
            if !seen.contains(&path) {
                seen.push(path);
            }
        }
    }
    seen
}

/// What it says and shows, by how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nothing {
    pub title: &'static str,
    pub note: String,
    pub working: bool,
}

pub fn nothing_of(head: &ThreadSnapshot, lead: &str) -> Nothing {
    let t = &words().app.task.no_outputs;
    let working = head
        .session
        .as_ref()
        .is_some_and(|session| session.turn_running);
    let (title, note) = match head.task.phase {
        Some(TaskPhase::Ready | TaskPhase::Settled) => (t.none, t.ended.to_owned()),
        Some(TaskPhase::Running | TaskPhase::Waiting) => (t.yet, t.working(lead)),
        _ if working => (t.yet, t.working(lead)),
        Some(TaskPhase::Planned | TaskPhase::Held) => (t.yet, t.planned.to_owned()),
        _ => (t.yet, t.stopped(lead)),
    };
    Nothing {
        title,
        note,
        working,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files_a_command_looks_at() {
        assert_eq!(reads_of("cat src/a.ts src/b.ts"), ["src/a.ts", "src/b.ts"]);
        assert_eq!(reads_of("sed -n '1,80p' src/a.ts"), ["src/a.ts"]);
        assert_eq!(
            reads_of("nl -ba src/a.ts | sed -n '1,40p' && head -n 20 src/b.ts"),
            ["src/a.ts", "src/b.ts"]
        );
        assert_eq!(reads_of("/bin/zsh -lc \"cat src/a.ts\""), ["src/a.ts"]);
    }

    #[test]
    fn says_nothing_of_what_it_cannot_follow() {
        assert!(reads_of("sed -i 's/a/b/' src/a.ts").is_empty());
        assert!(reads_of("cat src/*.ts $FILE").is_empty());
        assert!(reads_of("bun test src/a.ts").is_empty());
        assert_eq!(
            reads_of("cd web && cat src/a.ts /w/kestrel/b.ts"),
            ["/w/kestrel/b.ts"]
        );
        assert_eq!(reads_of("cat src/a.ts > out/b.ts"), ["src/a.ts"]);
    }

    #[test]
    fn resolves_a_path_as_far_as_it_says() {
        assert_eq!(normal("src/../a.ts"), "a.ts");
        assert_eq!(normal("../a.ts"), "../a.ts");
        assert_eq!(normal("/w//kestrel/./a.ts"), "/w/kestrel/a.ts");
    }
}
