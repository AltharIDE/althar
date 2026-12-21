//! What a play's `querySelector` reads: a CSS selector, matched against the elements the kit's CSS engine drew
//! (`althar_kit::observe::dom_element`), by their tags, their module classes (by name, as `[class*="floats"]` reads
//! the web's hashed ones) and their attributes. A selector list, descendant (` `) and child (`>`) combinators, and
//! compounds of a tag or `*`, `.class`, `[attr]`, `[attr=v]`, `[attr*=v]`, `[attr^=v]`, `[attr$=v]`, `[attr~=v]` and
//! `:not(…)` of one. Anything else (`:scope`, a sibling combinator, another pseudo-class) is said, not guessed.

use althar_kit::observe::Dom;

/// A selector list, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector(Vec<Complex>);

/// One selector of a list: its compounds, the last the element's own, each joined to the one before by `child`.
#[derive(Clone, Debug, PartialEq)]
struct Complex(Vec<(Compound, Join)>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Join {
    /// The first compound: joined to nothing.
    Start,
    Descendant,
    Child,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Compound {
    tag: Option<String>,
    tests: Vec<Test>,
}

#[derive(Clone, Debug, PartialEq)]
enum Test {
    Class(String),
    Attr {
        name: String,
        op: Option<(char, String)>,
    },
    Not(Box<Compound>),
}

impl Selector {
    pub fn read(text: &str) -> Result<Selector, String> {
        split(text, ',')
            .into_iter()
            .map(|one| complex(one.trim()))
            .collect::<Result<_, _>>()
            .map(Selector)
    }

    /// Whether the element at `at` matches.
    pub fn matches(&self, dom: &[Dom], at: usize) -> bool {
        self.0.iter().any(|complex| complex.matches(dom, at))
    }
}

impl Complex {
    fn matches(&self, dom: &[Dom], at: usize) -> bool {
        fn from(parts: &[(Compound, Join)], dom: &[Dom], at: usize) -> bool {
            let Some(((compound, join), before)) = parts.split_last() else {
                return true;
            };
            if !compound.matches(&dom[at]) {
                return false;
            }
            match join {
                Join::Start => true,
                Join::Child => dom[at]
                    .parent
                    .is_some_and(|parent| from(before, dom, parent)),
                Join::Descendant => {
                    let mut above = dom[at].parent;
                    while let Some(parent) = above {
                        if from(before, dom, parent) {
                            return true;
                        }
                        above = dom[parent].parent;
                    }
                    false
                }
            }
        }
        // Each compound carries its join to the one before it: read from the element up.
        from(&self.0, dom, at)
    }
}

impl Compound {
    fn matches(&self, element: &Dom) -> bool {
        self.tag
            .as_ref()
            .is_none_or(|tag| tag.eq_ignore_ascii_case(&element.tag))
            && self.tests.iter().all(|test| test.holds(element))
    }
}

impl Test {
    fn holds(&self, element: &Dom) -> bool {
        match self {
            Test::Class(class) => element.classes.iter().any(|one| one.as_ref() == class),
            Test::Attr { name, op } => {
                let value = match name.as_str() {
                    "class" => Some(
                        element
                            .classes
                            .iter()
                            .map(|class| class.as_ref())
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                    _ => element
                        .attrs
                        .iter()
                        .find(|(attr, _)| attr.as_ref() == name)
                        .map(|(_, value)| value.to_string()),
                };
                match (value, op) {
                    (None, _) => false,
                    (Some(_), None) => true,
                    (Some(value), Some((op, want))) => match op {
                        '=' => &value == want,
                        '*' => value.contains(want.as_str()),
                        '^' => value.starts_with(want.as_str()),
                        '$' => value.ends_with(want.as_str()),
                        '~' => value.split_whitespace().any(|word| word == want),
                        _ => false,
                    },
                }
            }
            Test::Not(compound) => !compound.matches(element),
        }
    }
}

/// `text` split at `at` where it isn't inside brackets, parentheses or quotes.
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut parts, mut start, mut depth, mut quote) = (Vec::new(), 0, 0i32, None);
    for (index, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(letter),
            (None, '[' | '(') => depth += 1,
            (None, ']' | ')') => depth -= 1,
            (None, _) if letter == at && depth == 0 => {
                parts.push(&text[start..index]);
                start = index + letter.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn complex(text: &str) -> Result<Complex, String> {
    let mut parts = Vec::new();
    let mut join = Join::Start;
    let mut rest = text.trim();
    while !rest.is_empty() {
        // The compound runs to the next space or `>` outside brackets.
        let (mut end, mut depth, mut quote) = (rest.len(), 0i32, None);
        for (index, letter) in rest.char_indices() {
            match (quote, letter) {
                (Some(open), _) if letter == open => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(letter),
                (None, '[' | '(') => depth += 1,
                (None, ']' | ')') => depth -= 1,
                (None, ' ' | '>' | '+' | '~') if depth == 0 => {
                    end = index;
                    break;
                }
                _ => {}
            }
        }
        parts.push((compound(&rest[..end])?, join));
        rest = rest[end..].trim_start();
        join = match rest.chars().next() {
            Some('>') => {
                rest = rest[1..].trim_start();
                Join::Child
            }
            Some('+' | '~') => {
                return Err(format!(
                    "a sibling combinator, which native doesn't read: {text}"
                ));
            }
            _ => Join::Descendant,
        };
    }
    if parts.is_empty() {
        return Err("an empty selector".into());
    }
    Ok(Complex(parts))
}

fn compound(text: &str) -> Result<Compound, String> {
    let mut found = Compound::default();
    let tag_end = text.find(['.', '[', ':']).unwrap_or(text.len());
    match &text[..tag_end] {
        "" | "*" => {}
        tag => found.tag = Some(tag.to_ascii_lowercase()),
    }
    let mut rest = &text[tag_end..];
    while let Some(letter) = rest.chars().next() {
        match letter {
            '.' => {
                let end = rest[1..]
                    .find(['.', '[', ':'])
                    .map_or(rest.len(), |at| at + 1);
                found.tests.push(Test::Class(rest[1..end].to_owned()));
                rest = &rest[end..];
            }
            '[' => {
                let end = rest
                    .find(']')
                    .ok_or_else(|| format!("an attribute unclosed: {text}"))?;
                found.tests.push(attribute(&rest[1..end]));
                rest = &rest[end + 1..];
            }
            ':' if rest.starts_with(":not(") => {
                let end = rest
                    .rfind(')')
                    .ok_or_else(|| format!(":not unclosed: {text}"))?;
                found
                    .tests
                    .push(Test::Not(Box::new(compound(&rest[5..end])?)));
                rest = &rest[end + 1..];
            }
            _ => return Err(format!("a part of a selector native doesn't read: {rest}")),
        }
    }
    Ok(found)
}

fn attribute(text: &str) -> Test {
    let unquote = |value: &str| value.trim().trim_matches(['"', '\'']).to_owned();
    match text.find('=') {
        None => Test::Attr {
            name: text.trim().to_owned(),
            op: None,
        },
        Some(at) => {
            let (name, op) = match text[..at].chars().last() {
                Some(op @ ('*' | '^' | '$' | '~')) => (&text[..at - 1], op),
                _ => (&text[..at], '='),
            };
            Test::Attr {
                name: name.trim().to_owned(),
                op: Some((op, unquote(&text[at + 1..]))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::observe::Dom;
    use gpui_kit::{Bounds, SharedString};

    use super::Selector;

    fn element(tag: &str, classes: &[&str], attrs: &[(&str, &str)], parent: Option<usize>) -> Dom {
        Dom {
            tag: SharedString::from(tag.to_owned()),
            classes: classes
                .iter()
                .map(|class| SharedString::from(class.to_string()))
                .collect(),
            attrs: attrs
                .iter()
                .map(|(name, value)| {
                    (
                        SharedString::from(name.to_string()),
                        SharedString::from(value.to_string()),
                    )
                })
                .collect(),
            bounds: Bounds::default(),
            parent,
            layer: 0,
            lines: 0..0,
            visible: true,
            text: SharedString::default(),
            spans: Vec::new(),
            style: Vec::new(),
            computed: Vec::new(),
        }
    }

    /// `<button class="button signal" aria-expanded="false"><svg class="ring" aria-hidden="true"><circle/></svg>
    /// </button><p class="factLinePart"><span/></p>`
    fn page() -> Vec<Dom> {
        vec![
            element(
                "button",
                &["button", "signal"],
                &[("aria-expanded", "false")],
                None,
            ),
            element("svg", &["ring"], &[("aria-hidden", "true")], Some(0)),
            element("circle", &[], &[], Some(1)),
            element("p", &["factLinePart"], &[], None),
            element("span", &[], &[], Some(3)),
        ]
    }

    fn found(selector: &str) -> Vec<usize> {
        let page = page();
        let selector = Selector::read(selector).unwrap();
        (0..page.len())
            .filter(|&at| selector.matches(&page, at))
            .collect()
    }

    #[test]
    fn finds_by_tag_class_and_attribute() {
        assert_eq!(found("svg"), [1]);
        assert_eq!(found(".ring"), [1]);
        assert_eq!(found("[aria-hidden=\"true\"]"), [1]);
        assert_eq!(found("button[aria-expanded]"), [0]);
        // A module's class read by part of its name, as the web's hashed ones are.
        assert_eq!(found("[class*=\"factLine\"]"), [3]);
        assert_eq!(
            found("button[class*=\"signal\"], span[class*=\"signal\"]"),
            [0]
        );
        assert_eq!(found("span, button"), [0, 4]);
        assert_eq!(found("svg:not([aria-hidden])"), Vec::<usize>::new());
    }

    #[test]
    fn follows_descendants_and_children() {
        assert_eq!(found("button circle"), [2]);
        assert_eq!(found("button > circle"), Vec::<usize>::new());
        assert_eq!(found("svg > circle"), [2]);
        assert_eq!(found("p > span"), [4]);
    }

    #[test]
    fn says_what_it_does_not_read() {
        assert!(Selector::read(":scope > *").is_err());
        assert!(Selector::read("li + li").is_err());
    }
}
