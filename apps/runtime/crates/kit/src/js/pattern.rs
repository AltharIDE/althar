//! JavaScript's regular expressions, as the TypeScript writes them, on the `regex` crate: each pattern here is the
//! TypeScript's own text, so the two read side by side, and what a class, `.`, `\b` or `$` means is written out as
//! JavaScript has it before the crate reads it. The crate's searches take time in proportion to the text, whatever the
//! text, where JavaScript's own can go back over it again and again.
//!
//! What the crate can't do (a lookahead, a backreference) is written by hand where it is met, never here. A pattern
//! with a part of its text worked out as it runs is by hand too.

use regex::Regex;

/// What `\s` matches, inside a class.
pub const SPACES: &str = r"\t\n\x0B\x0C\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// A pattern of the TypeScript's, made once: `static LOOKS: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"…"))`.
#[derive(Debug)]
pub struct Pattern(Option<Regex>);

impl Pattern {
    /// The pattern JavaScript writes `/source/`.
    pub fn new(source: &str) -> Self {
        Self::of(source, false)
    }

    /// The pattern JavaScript writes `/source/i`.
    pub fn any_case(source: &str) -> Self {
        Self::of(source, true)
    }

    /// The pattern JavaScript writes `/source/m`, its `^` at the start of each line that follows a `\n`. Its `$` is still
    /// the text's end alone: one that needs a line's is written another way.
    pub fn by_lines(source: &str) -> Self {
        let made = Regex::new(&format!("(?m){}", translated(source, false)));
        debug_assert!(made.is_ok(), "{source}: {made:?}");
        Self(made.ok())
    }

    fn of(source: &str, any_case: bool) -> Self {
        let made = Regex::new(&translated(source, any_case));
        debug_assert!(made.is_ok(), "{source}: {made:?}");
        Self(made.ok())
    }

    /// Whether it was read at all: a test holds every pattern of the crate to it.
    pub fn is_read(&self) -> bool {
        self.0.is_some()
    }

    /// `pattern.test(text)`.
    pub fn test(&self, text: &str) -> bool {
        self.0.as_ref().is_some_and(|regex| regex.is_match(text))
    }

    /// `pattern.exec(text)`'s groups, the whole match first: none where it doesn't match.
    pub fn exec<'a, const N: usize>(&self, text: &'a str) -> Option<[Option<&'a str>; N]> {
        let found = self.0.as_ref()?.captures(text)?;
        Some(std::array::from_fn(|at| {
            found.get(at).map(|group| group.as_str())
        }))
    }

    /// Where it first matches: `text.search(pattern)`, and to where.
    pub fn find(&self, text: &str) -> Option<(usize, usize)> {
        self.0
            .as_ref()?
            .find(text)
            .map(|found| (found.start(), found.end()))
    }

    /// Every match, in order: `text.match(/…/g)`.
    pub fn all<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.0.as_ref().map_or_else(Vec::new, |regex| {
            regex.find_iter(text).map(|found| found.as_str()).collect()
        })
    }

    /// `text.replace(/…/g, with)`, for a replacement that names no group.
    pub fn replace_all(&self, text: &str, with: &str) -> String {
        match &self.0 {
            Some(regex) => regex.replace_all(text, regex::NoExpand(with)).into_owned(),
            None => text.to_owned(),
        }
    }

    /// `text.replace(/…/g, (…groups) => with)`, the whole match first.
    pub fn replace_each<const N: usize>(
        &self,
        text: &str,
        mut with: impl FnMut([Option<&str>; N]) -> String,
    ) -> String {
        let Some(regex) = &self.0 else {
            return text.to_owned();
        };
        let each = |found: &regex::Captures<'_>| {
            with(std::array::from_fn(|at| {
                found.get(at).map(|group| group.as_str())
            }))
        };
        regex.replace_all(text, each).into_owned()
    }

    /// `text.replace(/…/, '')`.
    pub fn without_first(&self, text: &str) -> String {
        match &self.0 {
            Some(regex) => regex.replace(text, regex::NoExpand("")).into_owned(),
            None => text.to_owned(),
        }
    }
}

/// A JavaScript pattern as the `regex` crate writes it.
fn translated(source: &str, any_case: bool) -> String {
    let mut out = String::with_capacity(source.len() * 2);
    let mut class = false;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match (chars.next(), class) {
                (Some('s'), true) => out.push_str(SPACES),
                (Some('s'), false) => out.extend(["[", SPACES, "]"]),
                (Some('S'), _) => out.extend(["[^", SPACES, "]"]),
                (Some('w'), true) => out.push_str("0-9A-Za-z_"),
                (Some('w'), false) => out.push_str("[0-9A-Za-z_]"),
                (Some('W'), _) => out.push_str("[^0-9A-Za-z_]"),
                (Some('d'), true) => out.push_str("0-9"),
                (Some('d'), false) => out.push_str("[0-9]"),
                (Some('b'), false) => out.push_str(r"(?-u:\b)"),
                (Some('/'), _) => out.push('/'),
                (Some(other), _) => {
                    out.push('\\');
                    out.push(other);
                }
                (None, _) => out.push_str(r"\\"),
            },
            '[' if !class => {
                class = true;
                out.push('[');
                if chars.next_if_eq(&'^').is_some() {
                    out.push('^');
                }
            }
            ']' if class => {
                class = false;
                out.push(']');
            }
            // The crate reads a set within a set, an intersection and a difference in a class; JavaScript, without the
            // `v` flag, only these characters.
            '[' | '&' | '~' if class => {
                out.push('\\');
                out.push(c);
            }
            '.' if !class => out.push_str(r"[^\n\r\u{2028}\u{2029}]"),
            // Without the `m` flag, only the text's very end.
            '$' if !class => out.push_str(r"\z"),
            c if any_case && c.is_ascii_alphabetic() => {
                let (lower, upper) = (c.to_ascii_lowercase(), c.to_ascii_uppercase());
                if class && chars.next_if_eq(&'-').is_some() {
                    // A range of letters, in both cases.
                    match chars.next() {
                        Some(to) if to.is_ascii_alphabetic() => {
                            let (to_lower, to_upper) =
                                (to.to_ascii_lowercase(), to.to_ascii_uppercase());
                            out.push_str(&format!("{lower}-{to_lower}{upper}-{to_upper}"));
                        }
                        other => {
                            out.push_str(&format!("{lower}{upper}\\-"));
                            out.extend(other);
                        }
                    }
                } else if class {
                    out.extend([lower, upper]);
                } else {
                    out.extend(['[', lower, upper, ']']);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Patterns of the TypeScript's under a name each, made when it is first met, and a test that every one is read.
#[macro_export]
macro_rules! patterns {
    ($($(#[$about:meta])* $name:ident = $make:ident($source:literal);)*) => {
        $($(#[$about])* static $name: std::sync::LazyLock<$crate::js::Pattern> =
            std::sync::LazyLock::new(|| $crate::js::Pattern::$make($source));)*

        #[cfg(test)]
        #[test]
        fn every_pattern_is_read() {
            $(assert!($name.is_read(), "{}", stringify!($name));)*
        }
    };
}
pub use patterns;

#[cfg(test)]
mod tests {
    use super::Pattern;

    #[test]
    fn reads_classes_as_javascript_does() {
        assert!(Pattern::new(r"^\s$").test("\u{FEFF}"));
        assert!(!Pattern::new(r"^\s$").test("\u{85}"));
        assert!(!Pattern::new(r"^\w$").test("é"));
        assert!(!Pattern::new(r"^\d$").test("٣"));
        assert!(!Pattern::new(r"^.$").test("\u{2028}"));
        assert!(Pattern::new(r"^.$").test("\u{85}"));
        // A letter that isn't ASCII is no word to `\b`.
        assert!(Pattern::new(r"\bpush\b").test("épushé"));
        assert!(Pattern::new(r"^[^\s;&|<>()']+$").test("a[b]~"));
        assert!(Pattern::new(r"^[[&&~]+$").test("[&~"));
        assert!(!Pattern::new(r"^a$").test("a\n"));
    }

    #[test]
    fn reads_line_by_line() {
        let quoted = Pattern::by_lines(r"^\s*>.*");
        assert_eq!(
            quoted.replace_all("a\r\n\n > b\nc > d", " "),
            "a\r\n \nc > d"
        );
    }

    #[test]
    fn ignores_the_case_of_ascii_letters_alone() {
        assert!(Pattern::any_case(r"^(ask|[a-f/]+)$").test("ASK"));
        assert!(Pattern::any_case(r"^(ask|[a-f/]+)$").test("A/f"));
        assert!(!Pattern::any_case(r"^ask$").test("a\u{17F}k"));
        assert!(!Pattern::any_case(r"^ask$").test("as\u{212A}"));
        assert!(Pattern::any_case(r"^\S\d$").test("K1"));
    }
}
