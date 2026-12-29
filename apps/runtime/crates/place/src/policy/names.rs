//! How a task's branch and its pull request's title are named by a pattern (packages/contracts/src/projects/names.ts):
//! the project's rule, or what a repository's own docs say. `{key}` is the issue's key, `{slug}` the task's name as a
//! branch has it, and `{title}` the task's title.

use std::sync::LazyLock;

use althar_kit::js;
use althar_kit::js::pattern::Pattern;

/// What a pattern names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Branch,
    Title,
}

impl NameKind {
    /// The placeholder that says which task it is, which a pattern of it needs.
    fn needs(self) -> &'static str {
        match self {
            NameKind::Branch => "slug",
            NameKind::Title => "title",
        }
    }
}

/// What a pattern's placeholders are filled with: the issue's key, where the task has one, and what it is called.
#[derive(Clone, Copy, Debug)]
pub struct Values<'a> {
    pub key: Option<&'a str>,
    /// Its name as a branch has it, or its title, by what is named.
    pub called: &'a str,
}

static PLACE: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"\{(\w+)\}"));
static ANY_PLACE: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"\{([^{}]*)\}"));
/// An issue's key among brackets, and with the separators before it.
static KEY: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"[[(]?\{key\}"));
static KEY_AFTER: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(r"[\s:/_.#-]*[[(]?\{key\}[\])]?"));

/// What separates a placeholder from what's next to it, and goes with it when it's left out.
fn separates(c: char) -> bool {
    js::is_space(c) || ":/_.#-".contains(c)
}

/// How much of what follows a key's place goes with it: a bracket that closes it and the separators, never up to a space
/// or the end; none where the key is the last there is.
fn after_key(rest: &str) -> Option<usize> {
    let closed = usize::from(rest.starts_with([']', ')']));
    let run: usize = rest[closed..]
        .chars()
        .take_while(|c| separates(*c))
        .map(char::len_utf8)
        .sum();
    if rest.len() > closed + run {
        return Some(closed + run);
    }
    let last = rest[closed..]
        .char_indices()
        .rev()
        .find(|(_, c)| !js::is_space(*c));
    match last {
        Some((at, _)) => Some(closed + at),
        // The bracket itself is what follows then.
        None => (closed > 0).then_some(0),
    }
}

/// A pattern with its key's place left out, a task with no issue's: with what holds it to its neighbours, the separators
/// after it, or before it at the end, and brackets round it.
fn without_key(pattern: &str) -> String {
    let mut kept = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some((start, end)) = KEY.find(rest) {
        let taken = after_key(&rest[end..]);
        kept.push_str(&rest[..if taken.is_some() { start } else { end }]);
        rest = &rest[end + taken.unwrap_or(0)..];
    }
    kept.push_str(rest);
    KEY_AFTER.replace_all(&kept, "")
}

/// A pattern with its placeholders filled.
pub fn fill(kind: NameKind, pattern: &str, values: Values<'_>) -> String {
    let filled = match values.key {
        Some(_) => pattern.to_owned(),
        None => without_key(pattern),
    };
    let filled = PLACE.replace_each(&filled, |[whole, name]: [Option<&str>; 2]| {
        let value = match name {
            Some("key") => values.key,
            Some(name) if name == kind.needs() => Some(values.called),
            _ => None,
        };
        value.or(whole).unwrap_or_default().to_owned()
    });
    js::trim(&filled).to_owned()
}

/// Whether git takes a name as a branch's.
pub fn branch_name_ok(name: &str) -> bool {
    let refused = |c: char| js::is_space(c) || c.is_control() || r"~^:?*[\".contains(c);
    !(name.is_empty()
        || name == "@"
        || name.contains(refused)
        || ["..", "@{", "//", "/.", ".lock/"]
            .iter()
            .any(|run| name.contains(run))
        || name.starts_with(['/', '.', '-'])
        || name.ends_with(['/', '.'])
        || name.ends_with(".lock"))
}

/// What is wrong with a pattern, in words (`words.errors.project.pattern`); none where nothing is.
pub fn problem(kind: NameKind, pattern: &str) -> Option<String> {
    let needs = kind.needs();
    let places = format!("{{key}} and {{{needs}}}");
    let mut unknown = None;
    ANY_PLACE.replace_each(pattern, |[_, name]: [Option<&str>; 2]| {
        let name = name.unwrap_or_default();
        if unknown.is_none() && name != "key" && name != needs {
            unknown = Some(name.to_owned());
        }
        String::new()
    });
    if let Some(name) = unknown {
        return Some(format!(
            "{{{name}}} isn't something Althar can fill. Use {places}."
        ));
    }
    // What's left of a brace once the placeholders are out, `{{slug}}`, would be in every name.
    if PLACE.replace_all(pattern, "").contains(['{', '}']) {
        return Some(format!("Braces go round a placeholder only: {places}."));
    }
    if !pattern.contains(&format!("{{{needs}}}")) {
        return Some(format!("It needs {{{needs}}}, so each task's is its own."));
    }
    let made = Values {
        key: Some("KEY-1"),
        called: "slug",
    };
    if kind == NameKind::Branch && !branch_name_ok(&fill(kind, pattern, made)) {
        return Some("Git doesn’t allow that branch name. Avoid spaces, “..” and ~ ^ : ? * [ \\. No part can end in “.lock”.".to_owned());
    }
    None
}
