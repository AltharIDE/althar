//! How a task's branch and its pull request's title are named, by a pattern (the contract's `projects/names.ts`): the
//! project's rule, or what a repository's own docs say. `{key}` is the issue's key, `{slug}` the task's name as a branch
//! has it, and `{title}` the task's title. The runtime names with them; the rules check what the person types and show
//! what it makes.

use std::sync::LazyLock;

use althar_words::words;
use regex::Regex;

/// What a pattern names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Branch,
    Title,
}

impl NameKind {
    fn places(self) -> [&'static str; 2] {
        match self {
            NameKind::Branch => ["key", "slug"],
            NameKind::Title => ["key", "title"],
        }
    }

    fn needed(self) -> &'static str {
        match self {
            NameKind::Branch => "slug",
            NameKind::Title => "title",
        }
    }
}

/// A pattern with its placeholders filled; one with no value here stays as it is written.
pub fn fill_pattern(pattern: &str, values: &[(&str, &str)]) -> String {
    static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\w+)\}").expect("a pattern"));
    PLACE
        .replace_all(pattern, |place: &regex::Captures<'_>| {
            values
                .iter()
                .find(|(name, _)| *name == &place[1])
                .map_or_else(|| place[0].to_owned(), |(_, value)| (*value).to_owned())
        })
        .trim()
        .to_owned()
}

/// Whether git takes a name as a branch's.
pub fn branch_name_ok(name: &str) -> bool {
    static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\s~^:?*\[\\\p{Cc}]|\.\.|@\{|//|^[/.\-]|[/.]$|\.lock(?:/|$)|/\.")
            .expect("a pattern")
    });
    !name.is_empty() && name != "@" && !REFUSED.is_match(name)
}

/// What is wrong with a pattern, in words; none where nothing is.
pub fn pattern_problem(kind: NameKind, pattern: &str) -> Option<String> {
    static BRACED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{([^{}]*)\}").expect("a pattern"));
    static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\w+\}").expect("a pattern"));
    let said = &words().errors.project.pattern;
    let named = kind.places().map(|name| format!("{{{name}}}"));
    let places = [named[0].as_str(), named[1].as_str()];
    if let Some(unknown) = BRACED
        .captures_iter(pattern)
        .map(|found| found.get(1).map_or("", |name| name.as_str()))
        .find(|name| !kind.places().contains(name))
    {
        return Some(said.unknown_place(unknown, &places));
    }
    // What's left of a brace once the placeholders are out, `{{slug}}`, would be in every name.
    if PLACE.replace_all(pattern, "").contains(['{', '}']) {
        return Some(said.braces(&places));
    }
    if !pattern.contains(&format!("{{{}}}", kind.needed())) {
        return Some(said.needs(kind.needed()));
    }
    let filled = fill_pattern(pattern, &[("key", "KEY-1"), ("slug", "slug")]);
    (kind == NameKind::Branch && !branch_name_ok(&filled)).then(|| said.git_refuses.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_filled_and_says_what_is_wrong_with_it() {
        let with = [("key", "KES-1"), ("slug", "fix-login")];
        assert_eq!(fill_pattern("me/{key}-{slug}", &with), "me/KES-1-fix-login");
        assert_eq!(fill_pattern("{other}/{slug}", &with), "{other}/fix-login");
        let said = &words().errors.project.pattern;
        let problem = |pattern| pattern_problem(NameKind::Branch, pattern);
        assert_eq!(problem("me/{key}-{slug}"), None);
        assert_eq!(
            problem("me/{name}"),
            Some(said.unknown_place("name", &["{key}", "{slug}"]))
        );
        assert_eq!(problem("{{slug}}"), Some(said.braces(&["{key}", "{slug}"])));
        assert_eq!(problem("me/{key}"), Some(said.needs("slug")));
        assert_eq!(problem("me: {slug}"), Some(said.git_refuses.to_owned()));
        // A title may say what a branch can't.
        assert_eq!(pattern_problem(NameKind::Title, "{key}: {title}"), None);
    }
}
