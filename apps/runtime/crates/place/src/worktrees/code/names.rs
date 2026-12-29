//! A name as an agent writes one in what it says: a path, a path and its lines, a file's name, a name in code.

use althar_kit::js::{self, patterns};

patterns! {
    /// A sentence's stop after a name.
    STOP = new(r"[.,;:]+$");
    URL = any_case(r"^[a-z][a-z0-9+.-]*:\/\/");
    /// `:12`, `:12-30`, `:12:4`, `#L12-L30`.
    AT = new(r"^(.+?)(?::(\d+)(?::\d+)?(?:[-–](\d+))?|#L(\d+)(?:-L?(\d+))?)$");
    KIND = new(r"(^|[^.])\.[A-Za-z0-9]{1,10}$");
    WORD = new(r"^[A-Za-z_$][\w$]*$");
    CAMEL = new(r"[a-z][A-Z]");
    SNAKE = new(r"[A-Za-z0-9]_[A-Za-z]");
    EXTENSION = new(r"\.[^.]+$");
    NUMBER = new(r"^\d+[-_]?");
    FILE = new(r"\/[^/]*\.[^/]*$");
}

/// A name, and the lines of it that are meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub name: String,
    pub line: Option<i64>,
    pub end: Option<i64>,
}

/// A name as agents write one: a path or a name, then the lines it means, maybe with a sentence's stop after it. None for
/// what can't be a name, such as words with a space.
pub fn parse_name(raw: &str) -> Option<Name> {
    let text = STOP.without_first(js::trim(raw));
    // A bracket closing the sentence, not a call's.
    let text = match text.strip_suffix(')') {
        Some(bare) if !text.contains('(') => bare,
        _ => &text,
    };
    if text.is_empty() || text.contains(js::is_space) || URL.test(text) {
        return None;
    }
    let named = |name: &str, line, end| {
        Some(Name {
            name: name.to_owned(),
            line,
            end,
        })
    };
    let Some([_, name, colon, colon_end, hash, hash_end]) = AT.exec(text) else {
        return named(text, None, None);
    };
    let name = name.unwrap_or(text);
    let number = |said: &str| said.parse().unwrap_or(i64::MAX);
    let line = colon.or(hash).map(number).filter(|line| *line >= 1);
    let Some(line) = line else {
        return named(name, None, None);
    };
    let end = colon_end.or(hash_end).map(number);
    named(name, Some(line), end.filter(|end| *end > line))
}

/// A name with `/` between its folders, as git lists files: on Windows agents write `\` there too.
pub fn slashed(name: &str, windows: bool) -> String {
    if windows {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    }
}

/// Where a whole path is in `folder`, as git says it; none where it isn't in it. Windows writes either separator, and any
/// case.
pub fn within_folder(folder: &str, path: &str, windows: bool) -> Option<String> {
    let root = format!("{}/", slashed(folder, windows));
    let at = slashed(path, windows);
    if !windows {
        return at.strip_prefix(&root).map(str::to_owned);
    }
    let same = at.to_lowercase().starts_with(&root.to_lowercase());
    let units: Vec<u16> = at.encode_utf16().skip(js::length(&root)).collect();
    same.then(|| String::from_utf16_lossy(&units))
}

/// A whole path, as this system has them.
pub fn is_absolute(path: &str, windows: bool) -> bool {
    if !windows {
        return path.starts_with('/');
    }
    let drive = |bytes: &[u8]| matches!(bytes, [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
    path.starts_with(['/', '\\']) || drive(path.as_bytes())
}

/// A path, or a file's name: with a folder in it, or a kind after a dot.
pub fn looks_like_path(name: &str) -> bool {
    name.contains('/') || KIND.test(name)
}

/// Words of a language, never a name of the code's.
const NOT_NAMES: [&str; 25] = [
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

/// A name without the `()` it is called with.
pub fn uncalled(name: &str) -> &str {
    name.strip_suffix("()").unwrap_or(name)
}

/// A name in code, as one reads: camelCase, PascalCase of more than a word, snake_case or CONSTANT_CASE, or called().
pub fn looks_like_symbol(name: &str) -> bool {
    let bare = uncalled(name);
    if !WORD.test(bare) || bare.len() < 4 || NOT_NAMES.contains(&bare) {
        return false;
    }
    name.ends_with("()") || CAMEL.test(bare) || SNAKE.test(bare)
}

/// The last name of a path.
fn base_name(path: &str) -> &str {
    let parts = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    let path = path.trim_end_matches(parts);
    path.rsplit(parts).next().unwrap_or(path)
}

/// A file's name without its kind and the number before it.
fn stem_of(path: &str) -> String {
    NUMBER
        .without_first(&EXTENSION.without_first(base_name(path)))
        .to_lowercase()
}

/// The most files said to be near a name.
const NEAR: usize = 4;

/// Files of nearly a path's name, for one that isn't there: the same name elsewhere, the same words after a number, or a
/// name it starts.
pub fn near_names<'a>(files: impl Iterator<Item = &'a str> + Clone, path: &str) -> Vec<String> {
    let first = |files: &mut dyn Iterator<Item = &'a str>| -> Vec<String> {
        files.take(NEAR).map(str::to_owned).collect()
    };
    let name = base_name(path);
    let same = first(&mut files.clone().filter(|file| base_name(file) == name));
    if !same.is_empty() {
        return same;
    }
    let stem = stem_of(path);
    if js::length(&stem) < 3 {
        return Vec::new();
    }
    let stemmed = first(&mut files.clone().filter(|file| stem_of(file) == stem));
    if !stemmed.is_empty() {
        return stemmed;
    }
    first(&mut files.filter(|file| stem_of(file).starts_with(&stem)))
}

/// The folders a message names, which a file's name alone is looked for in first.
pub fn hints_of(names: &[Name]) -> Vec<String> {
    let folders = names.iter().filter(|name| name.name.contains('/'));
    let hints = folders.map(|name| {
        let folder = FILE.without_first(&name.name);
        let folder = folder.strip_prefix("./").unwrap_or(&folder);
        folder.strip_suffix('/').unwrap_or(folder).to_owned()
    });
    hints.collect()
}
