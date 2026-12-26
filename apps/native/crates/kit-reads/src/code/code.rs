//! `thread/Code/code.ts`: the code an agent names in what it says, as the host found it where the thread's agent
//! works: what a name names, how a file was read, and the small words every view of it shares. The host reads and
//! opens; the kit draws.

use std::ops::Range;
use std::sync::LazyLock;

use althar_kit::files::formats::is_written_format;
use althar_words::words;
use fancy_regex::Regex as Lookaround;
use gpui_kit::SharedString;
use regex::Regex;
use serde::Deserialize;

/// Where the lines a name named are now, where its file changed since the message was said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesNow {
    pub line: u32,
    pub end: Option<u32>,
}

/// How a file was when the message was said, where it changed since.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Since {
    pub commit: SharedString,
    /// When the message was said.
    pub said: SharedString,
    /// Where the lines named are now: `None` (absent) where the file didn't move them, `Some(None)` where they were
    /// rewritten (the web's `null`), `Some(Some(…))` where they are now.
    #[serde(default, deserialize_with = "present")]
    pub now: Option<Option<LinesNow>>,
}

/// A field that is there, even as `null`, as `Some`: so absent and `null` read apart, as the web reads them.
fn present<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

/// What a file holds, as the host read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Content {
    Text,
    Binary,
    Large,
}

/// What its task changed in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Changed {
    pub add: u32,
    pub del: u32,
}

/// A file a name named, and the lines it named.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFile {
    /// The name, as the agent wrote it.
    pub name: SharedString,
    pub path: SharedString,
    pub line: Option<u32>,
    pub end: Option<u32>,
    /// The name in code it named, where it named one rather than the file.
    pub symbol: Option<SharedString>,
    /// Found by its file's name alone.
    pub by_name: bool,
    pub bytes: u64,
    pub lines: u32,
    pub content: Content,
    /// What its task changed in it.
    pub changed: Option<Changed>,
    /// How it was when the message was said, where it changed since.
    pub since: Option<Since>,
}

/// What a name in a message names: a file and the lines it named, a path that isn't there, or a file's name several
/// files have.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FoundCode {
    File(FoundFile),
    #[serde(rename_all = "camelCase")]
    Missing {
        name: SharedString,
        path: SharedString,
        near: Vec<SharedString>,
    },
    #[serde(rename_all = "camelCase")]
    Several {
        name: SharedString,
        line: Option<u32>,
        end: Option<u32>,
        paths: Vec<SharedString>,
    },
}

impl FoundCode {
    /// The name, as the agent wrote it.
    pub fn name(&self) -> &SharedString {
        match self {
            FoundCode::File(file) => &file.name,
            FoundCode::Missing { name, .. } | FoundCode::Several { name, .. } => name,
        }
    }

    /// The file it found, where it found one.
    pub fn file(&self) -> Option<&FoundFile> {
        match self {
            FoundCode::File(file) => Some(file),
            _ => None,
        }
    }
}

/// What a name names, as one reference: its name and what it was found to be. The same name in two messages may name
/// two files, by the folders each names, or the same lines at two times; each is a reference of its own.
pub fn code_key(found: &FoundCode) -> SharedString {
    let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
    let parts: Vec<String> = match found {
        FoundCode::File(file) => vec![
            "file".into(),
            file.name.to_string(),
            file.path.to_string(),
            number(file.line),
            number(file.end),
            file.since
                .as_ref()
                .map(|since| since.commit.to_string())
                .unwrap_or_default(),
        ],
        FoundCode::Missing { name, path, .. } => {
            vec!["missing".into(), name.to_string(), path.to_string()]
        }
        FoundCode::Several { name, paths, .. } => {
            let mut parts = vec!["several".into(), name.to_string()];
            parts.extend(paths.iter().map(|path| path.to_string()));
            parts
        }
    };
    parts.join("\n").into()
}

/// A file's text as the host read it: whole, or past a size the lines around those named.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeRead {
    pub text: SharedString,
    /// Its first line's number.
    pub from: u32,
    /// How many lines the file has.
    pub total: u32,
    pub cut: bool,
}

/// Where a file was read from: the task's folder on its branch, or the default branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhereKind {
    Task,
    Default,
}

/// Where it was read from, and when the message was said, in words.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeWhere {
    pub kind: WhereKind,
    pub branch: SharedString,
    /// How long ago the message was said: "2 h ago".
    pub said: Option<SharedString>,
}

/// How a file is shown: as it is, as it was when the message was said, or what its task changed in it. A markdown
/// file is also a page (`Rendered`), `Change` is that page with what changed marked, and `Source` its source: what the
/// task changed in it, as a diff, where it changed it, else its lines as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodeMode {
    Rendered,
    Now,
    Then,
    Change,
    Source,
}

/// A path's last part: a file's name, or a folder's.
pub fn name_of(path: &str) -> &str {
    let clean = path.strip_suffix('/').unwrap_or(path);
    clean.rsplit('/').next().unwrap_or(clean)
}

/// A name without the lines it gives: all before its first `:` and digit, or `#L`.
pub fn without_lines(name: &str) -> &str {
    static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r":\d|#L").expect("a pattern"));
    match LINES.find(name) {
        Some(at) => &name[..at.start()],
        None => name,
    }
}

/// The folder a path is in, with its `/`: empty at the top.
pub fn folder_of(path: &str) -> &str {
    let clean = path.strip_suffix('/').unwrap_or(path);
    &clean[..clean.len() - name_of(clean).len()]
}

/// The lines a name gives, as an agent would write them: `:12`, `:12–30`.
pub fn lines_of(line: Option<u32>, end: Option<u32>) -> String {
    match (line, end) {
        (None, _) => String::new(),
        (Some(line), None) => format!(":{line}"),
        (Some(line), Some(end)) if end == line => format!(":{line}"),
        (Some(line), Some(end)) => format!(":{line}–{end}"),
    }
}

/// How big a file is, in words.
pub fn size_of(bytes: u64) -> String {
    let t = &words().kit.thread.file_size;
    let bytes = bytes as f64;
    if bytes >= 1024. * 1024. {
        return t.megabytes(&format!("{:.1}", bytes / 1024. / 1024.));
    }
    match bytes >= 1024. {
        // `Math.round`: halves go up.
        true => t.kilobytes((bytes / 1024. + 0.5).floor()),
        false => t.bytes(bytes),
    }
}

/// How it opens first: as it was when said, where the lines it named were rewritten since; else as it is.
pub fn first_mode(found: &FoundCode) -> CodeMode {
    match found.file().and_then(|file| file.since.as_ref()) {
        Some(Since {
            now: Some(None), ..
        }) => CodeMode::Then,
        _ => CodeMode::Now,
    }
}

/// Whether a path is a markdown file's (`Markdown/changes.ts`' `isMarkdownPath`).
pub fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// A markdown file the panel can show as a page.
pub fn is_markdown(found: &FoundCode) -> bool {
    found
        .file()
        .is_some_and(|file| file.content == Content::Text && is_markdown_path(&file.path))
}

/// A file that is text and shows as something else first, where the host shows it: a drawing, a table, a notebook.
pub fn is_written(found: &FoundCode) -> bool {
    found
        .file()
        .is_some_and(|file| file.content == Content::Text && is_written_format(&file.path))
}

/// How the panel first shows a file: a markdown file as a page, with what the task changed in it marked where it
/// changed it, unless the lines named in it are what was asked for; a drawing, a table or a notebook as what it is.
pub fn panel_mode(found: &FoundCode) -> CodeMode {
    let Some(file) = found.file().filter(|file| file.line.is_none()) else {
        return first_mode(found);
    };
    if is_markdown(found) {
        return match file.changed {
            None => CodeMode::Rendered,
            Some(_) => CodeMode::Change,
        };
    }
    match is_written(found) {
        true => CodeMode::Rendered,
        false => first_mode(found),
    }
}

/// The lines to mark in what is shown, first and last: those named, followed to where they are now; none past the
/// file's end, nor rewritten.
pub fn mark_of(found: &FoundFile, mode: CodeMode) -> Option<(u32, u32)> {
    let line = found.line?;
    if found.since.is_none() && line > found.lines {
        return None;
    }
    let named = (line, found.end.unwrap_or(line));
    let Some(since) = found.since.as_ref().filter(|_| mode != CodeMode::Then) else {
        return Some(named);
    };
    match since.now {
        None => Some(named),
        Some(None) => None,
        Some(Some(now)) => Some((now.line, now.end.unwrap_or(now.line))),
    }
}

/// The line to open the file at in an editor: where the lines named are now.
pub fn line_to_open(found: &FoundFile) -> Option<u32> {
    if let Some(Since {
        now: Some(Some(now)),
        ..
    }) = &found.since
    {
        return Some(now.line);
    }
    found.line.filter(|line| *line <= found.lines)
}

/// What Copy path copies: the path, and the line it opens at.
pub fn copy_of(found: &FoundCode) -> String {
    match found {
        FoundCode::Several { name, .. } => name.to_string(),
        FoundCode::Missing { path, .. } => path.to_string(),
        FoundCode::File(file) => match line_to_open(file) {
            Some(line) => format!("{}:{line}", file.path),
            None => file.path.to_string(),
        },
    }
}

const NOT_NAMES: &[&str] = &[
    "true",
    "false",
    "null",
    "undefined",
    "void",
    "never",
    "string",
    "number",
    "boolean",
    "object",
    "const",
    "let",
    "var",
    "function",
    "return",
    "import",
    "export",
    "async",
    "await",
    "this",
    "new",
    "type",
    "interface",
    "enum",
    "class",
];

/// Whether what an agent put in backticks may name code, to ask the host: a path, a file's name, a path and its
/// lines, or a name in code as one reads (camelCase, PascalCase of more than a word, snake_case, called()). Never a
/// command, a value, or a word.
pub fn may_be_code(raw: &str) -> bool {
    static LINES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(:\d+([-–:]\d+)?|#L\d+(-L?\d+)?)$").expect("a pattern"));
    static OPENS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^[-$#@'"{\[<(]"#).expect("a pattern"));
    static SCHEME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").expect("a pattern"));
    static KIND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|[^.])\.[A-Za-z0-9]{1,10}$").expect("a pattern"));
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d+(\.\d+)+$").expect("a pattern"));
    static IDENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z_$][A-Za-z0-9_$]*$").expect("a pattern"));
    static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z][A-Z]").expect("a pattern"));
    static SNAKE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[A-Za-z0-9]_[A-Za-z]").expect("a pattern"));

    let trimmed = js_trim(raw);
    let text = LINES.replace(trimmed, "");
    // JavaScript's length counts UTF-16 units.
    let length = text.encode_utf16().count();
    if !(2..=300).contains(&length)
        || trimmed.chars().any(js_space)
        || OPENS.is_match(&text)
        || SCHEME.is_match(&text)
    {
        return false;
    }
    if text.contains('/') || KIND.is_match(&text) {
        return !VERSION.is_match(&text);
    }
    let bare = text.strip_suffix("()").unwrap_or(&text);
    if !IDENT.is_match(bare) || bare.len() < 4 || NOT_NAMES.contains(&bare) {
        return false;
    }
    text.ends_with("()") || CAMEL.is_match(bare) || SNAKE.is_match(bare)
}

/// JavaScript's `\s` and `trim()`'s white space: Unicode's spaces and line ends, and the byte-order mark.
fn js_space(letter: char) -> bool {
    letter.is_whitespace() || letter == '\u{feff}'
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// A path written into the words without backticks: with a folder and a kind after the dot, or a file's name of a
/// kind code is often in (not `.js`, which names Node.js as often as a file), with its lines, if any.
///
/// The web's `PLAIN_PATH`, whose look-behind and look-ahead, and the backtracking they make, `fancy-regex` matches as
/// JavaScript's engine does. Its `\w` is ASCII's, as JavaScript's.
static PLAIN_PATH: LazyLock<Lookaround> = LazyLock::new(|| {
    Lookaround::new(concat!(
        r"(?<![A-Za-z0-9_/.@~-])((?:[A-Za-z0-9_@.-]+/)+[A-Za-z0-9_@.-]*[A-Za-z0-9_-]\.[A-Za-z][A-Za-z0-9]{0,6}",
        r"|[A-Za-z0-9_-]+\.(?:tsx?|mts|cts|jsx|mjs|cjs|json|md|mdx|css|scss|sql|ya?ml|toml|py|rs|go|swift|kt|sh))",
        r"(?::\d+(?:[-–]\d+)?)?(?![A-Za-z0-9_/])",
    ))
    .expect("a pattern")
});

/// The longest path looked for in a word: as long as a system takes.
const LONGEST_PATH: usize = 4_096;

/// Where the paths written into a text's words are, in order. A path is a part of one run of the letters it may have, with a dot
/// in it, so only those are matched: over a whole text, the pattern goes on from each letter to the end of it.
pub fn paths_in(text: &str) -> impl Iterator<Item = Range<usize>> {
    let of_a_path = |letter: char| {
        letter.is_ascii_alphanumeric()
            || matches!(letter, '_' | '@' | '.' | '-' | '/' | ':' | '~' | '–')
    };
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find(of_a_path)?;
        let end =
            (text[start..].find(|letter| !of_a_path(letter))).map_or(text.len(), |at| start + at);
        from = end;
        Some(start..end)
    })
    .filter(|run| run.len() <= LONGEST_PATH && text[run.clone()].contains('.'))
    .flat_map(|run| {
        PLAIN_PATH
            .find_iter(&text[run.clone()])
            .filter_map(Result::ok)
            .map(move |found| run.start + found.start()..run.start + found.end())
    })
}

/// The paths written into a text's words, in order (`plainPaths`).
pub fn plain_paths(text: &str) -> Vec<&str> {
    paths_in(text).map(|at| &text[at]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(json: &str) -> FoundCode {
        serde_json::from_str(json).expect("a found file")
    }

    #[test]
    fn names_and_folders() {
        assert_eq!(name_of("src/app/main.ts"), "main.ts");
        assert_eq!(name_of("src/app/"), "app");
        assert_eq!(folder_of("src/app/main.ts"), "src/app/");
        assert_eq!(folder_of("main.ts"), "");
        assert_eq!(without_lines("main.ts:12-30"), "main.ts");
        assert_eq!(without_lines("main.ts#L4"), "main.ts");
        assert_eq!(without_lines("main.ts"), "main.ts");
        assert_eq!(lines_of(Some(12), None), ":12");
        assert_eq!(lines_of(Some(12), Some(12)), ":12");
        assert_eq!(lines_of(Some(12), Some(30)), ":12–30");
        assert_eq!(lines_of(None, Some(30)), "");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_of(512), words().kit.thread.file_size.bytes(512.));
        assert_eq!(size_of(1536), words().kit.thread.file_size.kilobytes(2.));
        assert_eq!(
            size_of(3 * 1024 * 1024),
            words().kit.thread.file_size.megabytes("3.0")
        );
    }

    #[test]
    fn what_may_be_code() {
        for code in [
            "src/main.ts",
            "main.ts:12",
            "useThreadShell",
            "codeKey()",
            "snake_case",
            "Markdown.tsx#L4-L9",
        ] {
            assert!(may_be_code(code), "{code}");
        }
        for not in [
            "npm install",
            "1.2.3",
            "true",
            "x",
            "https://example.com/a.ts",
            "$HOME",
            "Markdown",
            "value",
        ] {
            assert!(!may_be_code(not), "{not}");
        }
    }

    #[test]
    fn plain_paths_as_the_web_finds_them() {
        assert_eq!(
            plain_paths(
                "See src/thread/Markdown.tsx:12-30 and notes.md, not Node.js or a/b.c.d/e."
            ),
            vec!["src/thread/Markdown.tsx:12-30", "notes.md", "a/b.c"]
        );
        assert_eq!(plain_paths("x.tsx:12x"), vec!["x.tsx"]);
        assert_eq!(
            plain_paths("(a/b.ts), «c.md»—d/e.rs"),
            vec!["a/b.ts", "c.md", "d/e.rs"]
        );
        // A megabyte of words is gone over once; matched whole, it took more than half a minute.
        let long = format!("{} src/a.ts", "words that say something ".repeat(40_000));
        assert_eq!(plain_paths(&long), vec!["src/a.ts"]);
        assert!(plain_paths(&"a".repeat(1_000_000)).is_empty());
    }

    #[test]
    fn modes_and_marks() {
        let rewritten = file(
            r#"{"kind":"file","name":"a.ts:3","path":"a.ts","line":3,"byName":false,"bytes":10,"lines":9,
                "content":"text","changed":null,"since":{"commit":"abc","said":"x","now":null}}"#,
        );
        assert_eq!(first_mode(&rewritten), CodeMode::Then);
        let FoundCode::File(found) = &rewritten else {
            unreachable!()
        };
        assert_eq!(mark_of(found, CodeMode::Now), None);
        assert_eq!(mark_of(found, CodeMode::Then), Some((3, 3)));
        assert_eq!(line_to_open(found), Some(3));
        let page = file(
            r#"{"kind":"file","name":"README.md","path":"README.md","byName":true,"bytes":10,"lines":9,
                "content":"text","changed":{"add":1,"del":0},"since":null}"#,
        );
        assert_eq!(panel_mode(&page), CodeMode::Change);
        assert_eq!(copy_of(&page), "README.md");
    }

    /// The web's `thread/code` fixtures, as exported for the gallery: read as the test runs, since they are generated
    /// (`bun run stories`) and not kept in the repository.
    fn fixture(name: &str) -> FoundCode {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../gallery/data/fixtures/thread/code.json"
        );
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{path}: {error} (`bun run stories` writes it)"));
        let all: serde_json::Value = serde_json::from_str(&text).expect("the fixtures");
        serde_json::from_value(all[name].clone()).expect("a found code")
    }

    fn found_file(found: &FoundCode) -> &FoundFile {
        let FoundCode::File(file) = found else {
            panic!("a file")
        };
        file
    }

    #[test]
    fn asks_about_a_path_a_files_name_its_lines_and_a_name_in_code() {
        for name in [
            "packages/runtime/src/Runs.ts:359",
            "Runs.ts",
            "src/a.ts#L3-L9",
            "listEditors()",
            "CodeHost",
            "DOCUMENT_READ",
            "default_base_ref",
            ".gitignore",
            "apps/desktop",
        ] {
            assert!(may_be_code(name), "{name}");
        }
    }

    #[test]
    fn never_asks_about_a_command_a_value_or_a_word() {
        for word in [
            "npm test",
            "main",
            "API",
            "1.2.3",
            "--force",
            "https://github.com/a/b.ts",
            "\"quoted\"",
            "{a: 1}",
            "void()",
            "x",
        ] {
            assert!(!may_be_code(word), "{word}");
        }
    }

    #[test]
    fn finds_paths_in_the_words_with_their_lines() {
        assert_eq!(
            plain_paths("See packages/ui/src/index.ts:12 and README.md, then retry.ts."),
            vec!["packages/ui/src/index.ts:12", "README.md", "retry.ts"]
        );
    }

    #[test]
    fn finds_no_path_inside_an_address_or_a_word_that_is_not_one() {
        assert!(
            plain_paths("It is at https://github.com/althar/althar/blob/main/a.ts today")
                .is_empty()
        );
        assert!(plain_paths("Node.js, e.g. this, or 1.2.3 and ~/notes/a.md").is_empty());
    }

    #[test]
    fn marks_the_lines_named_where_they_are_now_as_they_were_when_rewritten_and_none_past_the_end()
    {
        let (found, moved, rewritten) = (
            fixture("limitsFound"),
            fixture("limitsMoved"),
            fixture("limitsRewritten"),
        );
        assert_eq!(mark_of(found_file(&found), CodeMode::Now), Some((22, 33)));
        assert_eq!(mark_of(found_file(&moved), CodeMode::Now), Some((17, 17)));
        assert_eq!(mark_of(found_file(&moved), CodeMode::Then), Some((13, 13)));
        assert_eq!(mark_of(found_file(&rewritten), CodeMode::Now), None);
        assert_eq!(
            mark_of(found_file(&rewritten), CodeMode::Then),
            Some((30, 30))
        );
        let mut past = found_file(&found).clone();
        past.line = Some(400);
        assert_eq!(mark_of(&past, CodeMode::Now), None);
        // no lines named, none marked
        assert_eq!(
            mark_of(found_file(&fixture("decisionFound")), CodeMode::Now),
            None
        );
    }

    #[test]
    fn opens_a_file_first_as_it_was_where_the_lines_named_were_rewritten() {
        assert_eq!(first_mode(&fixture("limitsRewritten")), CodeMode::Then);
        assert_eq!(first_mode(&fixture("limitsMoved")), CodeMode::Now);
        assert_eq!(first_mode(&fixture("modelSeveral")), CodeMode::Now);
    }

    #[test]
    fn opens_and_copies_a_file_at_the_line_named_where_it_is_now() {
        let found = fixture("limitsFound");
        let mut past = found_file(&found).clone();
        past.line = Some(400);
        assert_eq!(line_to_open(found_file(&found)), Some(22));
        assert_eq!(line_to_open(found_file(&fixture("limitsMoved"))), Some(17));
        assert_eq!(
            line_to_open(found_file(&fixture("limitsRewritten"))),
            Some(30)
        );
        assert_eq!(line_to_open(&past), None);
        assert_eq!(copy_of(&fixture("limitsMoved")), "src/refunds/limits.ts:17");
        assert_eq!(copy_of(&fixture("limitsMissing")), "src/refund/limit.ts");
        assert_eq!(copy_of(&fixture("modelSeveral")), "model.ts");
        assert_eq!(
            copy_of(&fixture("decisionFound")),
            "docs/decisions/012-refund-limits.md"
        );
    }

    #[test]
    fn keeps_what_comes_before_the_lines_a_name_gives_however_it_gives_them() {
        assert_eq!(without_lines("src/runs/Runs.ts:359"), "src/runs/Runs.ts");
        assert_eq!(without_lines("model.ts:12-30"), "model.ts");
        assert_eq!(without_lines("model.ts#L12-L30"), "model.ts");
        assert_eq!(without_lines("model.ts"), "model.ts");
    }

    #[test]
    fn reads_a_long_run_of_what_looks_like_lines() {
        let run = format!("a{}\n!", ":9".repeat(40_000));
        assert_eq!(without_lines(&run), "a");
        let colons = format!("a{}", ":".repeat(100_000));
        assert_eq!(without_lines(&colons), colons);
        let hashes = format!("a{}", "#".repeat(100_000));
        assert_eq!(without_lines(&hashes), hashes);
    }
}
