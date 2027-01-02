//! What a play's `querySelector` reads: a CSS selector, matched against the elements the kit's CSS engine drew
//! (`althar_kit::observe::dom_element`), by their tags, their module classes (by name, as `[class*="floats"]` reads
//! the web's hashed ones) and their attributes, their inline style among them. A selector list, descendant (` `), child
//! (`>`) and sibling (`+`, `~`) combinators, and compounds of a tag or `*`, `.class`, `[attr]`, `[attr=v]`,
//! `[attr*=v]`, `[attr^=v]`, `[attr$=v]`, `[attr~=v]`, `:scope`, `:checked`, a place among its siblings
//! (`:first-child`, `:nth-child(3)`, `:last-of-type`), and `:not(…)` and `:is(…)` of compounds. Anything else (another
//! pseudo-class) is said, not guessed.

use althar_kit::observe::Dom;

/// A selector list, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector(Vec<Complex>);

/// One selector of a list: its compounds, the last the element's own, each joined to the one before by `child`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Complex(Vec<(Compound, Join)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// The first compound: joined to nothing.
    Start,
    Descendant,
    Child,
    /// The element right after it (`+`), or any after it (`~`), under the same parent.
    Next,
    After,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Compound {
    tag: Option<String>,
    tests: Vec<Test>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Test {
    Class(String),
    Attr {
        name: String,
        op: Option<(char, String)>,
    },
    Not(Box<Compound>),
    Is(Vec<Compound>),
    /// `:checked`.
    Checked,
    /// Its place among what its parent holds, from 1: from the end or the start, of its own tag alone or of all.
    Place {
        nth: usize,
        back: bool,
        typed: bool,
    },
    /// The element the query was asked of.
    Scope,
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
        self.matches_in(dom, at, None)
    }

    /// As [`Selector::matches`], asked of the element `scope`: `:scope`.
    pub fn matches_in(&self, dom: &[Dom], at: usize, scope: Option<usize>) -> bool {
        self.0.iter().any(|complex| complex.matches(dom, at, scope))
    }
}

impl Complex {
    fn matches(&self, dom: &[Dom], at: usize, scope: Option<usize>) -> bool {
        fn from(parts: &[(Compound, Join)], dom: &[Dom], at: usize, scope: Option<usize>) -> bool {
            let Some(((compound, join), before)) = parts.split_last() else {
                return true;
            };
            if !compound.matches(dom, at, scope) {
                return false;
            }
            match join {
                Join::Start => true,
                Join::Child => dom[at]
                    .parent
                    .is_some_and(|parent| from(before, dom, parent, scope)),
                Join::Descendant => {
                    let mut above = dom[at].parent;
                    while let Some(parent) = above {
                        if from(before, dom, parent, scope) {
                            return true;
                        }
                        above = dom[parent].parent;
                    }
                    false
                }
                Join::Next | Join::After => {
                    let mut siblings = (0..at)
                        .rev()
                        .filter(|one| dom[*one].parent == dom[at].parent)
                        .take(match join {
                            Join::Next => 1,
                            _ => usize::MAX,
                        });
                    siblings.any(|one| from(before, dom, one, scope))
                }
            }
        }
        // Each compound carries its join to the one before it: read from the element up.
        from(&self.0, dom, at, scope)
    }
}

impl Compound {
    fn matches(&self, dom: &[Dom], at: usize, scope: Option<usize>) -> bool {
        let element = &dom[at];
        self.tag
            .as_ref()
            .is_none_or(|tag| tag.eq_ignore_ascii_case(&element.tag))
            && self.tests.iter().all(|test| test.holds(dom, at, scope))
    }
}

impl Test {
    fn holds(&self, dom: &[Dom], at: usize, scope: Option<usize>) -> bool {
        let element = &dom[at];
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
                    "style" => (!element.style.is_empty()).then(|| {
                        (element.style.iter())
                            .map(|(name, value)| format!("{name}: {value};"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    }),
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
            Test::Not(compound) => !compound.matches(dom, at, scope),
            Test::Is(any) => any.iter().any(|compound| compound.matches(dom, at, scope)),
            Test::Checked => element.attrs.iter().any(|(name, value)| {
                (name.as_ref() == "checked" && value.as_ref() != "false")
                    || (name.as_ref() == "aria-checked" && value.as_ref() == "true")
            }),
            Test::Place { nth, back, typed } => {
                let sibling = |one: &usize| {
                    dom[*one].parent == element.parent && (!typed || dom[*one].tag == element.tag)
                };
                let before = match back {
                    false => (0..at).filter(sibling).count(),
                    true => (at + 1..dom.len()).filter(sibling).count(),
                };
                before + 1 == *nth
            }
            Test::Scope => scope == Some(at),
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
            Some(sibling @ ('+' | '~')) => {
                rest = rest[1..].trim_start();
                match sibling {
                    '+' => Join::Next,
                    _ => Join::After,
                }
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
    let tag_end = text.find(['.', '#', '[', ':']).unwrap_or(text.len());
    match &text[..tag_end] {
        "" | "*" => {}
        tag => found.tag = Some(tag.to_ascii_lowercase()),
    }
    let mut rest = &text[tag_end..];
    while let Some(letter) = rest.chars().next() {
        match letter {
            '.' => {
                let end = rest[1..]
                    .find(['.', '#', '[', ':'])
                    .map_or(rest.len(), |at| at + 1);
                found.tests.push(Test::Class(rest[1..end].to_owned()));
                rest = &rest[end..];
            }
            '#' => {
                let end = rest[1..]
                    .find(['.', '#', '[', ':'])
                    .map_or(rest.len(), |at| at + 1);
                found.tests.push(Test::Attr {
                    name: "id".into(),
                    op: Some(('=', rest[1..end].to_owned())),
                });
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
            ':' if rest.starts_with(":scope") => {
                found.tests.push(Test::Scope);
                rest = &rest[":scope".len()..];
            }
            ':' if rest.starts_with(":is(") => {
                let end = rest
                    .find(')')
                    .ok_or_else(|| format!(":is unclosed: {text}"))?;
                let any = split(&rest[4..end], ',');
                let any = any.into_iter().map(|one| compound(one.trim()));
                found.tests.push(Test::Is(any.collect::<Result<_, _>>()?));
                rest = &rest[end + 1..];
            }
            ':' => {
                let end = rest[1..]
                    .find([':', '#', '[', '.'])
                    .map_or(rest.len(), |at| at + 1);
                found.tests.push(
                    position(&rest[1..end]).ok_or_else(|| {
                        format!("a part of a selector native doesn't read: {rest}")
                    })?,
                );
                rest = &rest[end..];
            }
            _ => return Err(format!("a part of a selector native doesn't read: {rest}")),
        }
    }
    Ok(found)
}

/// `checked`, and an element's place among its siblings: `first-child`, `nth-child(3)`, `last-of-type`.
fn position(name: &str) -> Option<Test> {
    if name == "checked" {
        return Some(Test::Checked);
    }
    let (name, nth) = match name.split_once('(') {
        Some((name, nth)) => (name, nth.strip_suffix(')')?.trim().parse().ok()?),
        None => (name, 1),
    };
    let (which, of) = name
        .rsplit_once('-')
        .and_then(|(before, last)| match last {
            "child" => Some((before, false)),
            "type" => Some((before.strip_suffix("-of")?, true)),
            _ => None,
        })?;
    let back = match which {
        "first" | "nth" => false,
        "last" | "nth-last" => true,
        _ => return None,
    };
    Some(Test::Place {
        nth,
        back,
        typed: of,
    })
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
            says: Vec::new(),
            place: (0, 0),
            within: None,
            kept: None,
            node: None,
            over: false,
            interactive: None,
            spans: Vec::new(),
            style: Vec::new(),
            computed: Vec::new(),
            carried: None,
        }
    }

    #[test]
    fn reads_an_id() {
        let dom = vec![
            element("section", &["view"], &[("id", "automation-page")], None),
            element("div", &[], &[("id", "other")], Some(0)),
        ];
        let found = |text: &str| Selector::read(text).unwrap().matches(&dom, 0);
        assert!(found("#automation-page"));
        assert!(found("section#automation-page.view"));
        assert!(!found("#other"));
        assert!(
            Selector::read("#automation-page #other")
                .unwrap()
                .matches(&dom, 1)
        );
    }

    /// `<nav><ul><li><button/></li></ul><ul><li><button/></li><li><button/></li></ul></nav>`, as storybook's
    /// `parameters.pseudo` picks in it.
    #[test]
    fn reads_a_place_among_siblings() {
        let plain = |tag: &str, parent: Option<usize>| element(tag, &[], &[], parent);
        let dom = vec![
            plain("nav", None),
            plain("ul", Some(0)),
            plain("li", Some(1)),
            plain("button", Some(2)),
            plain("ul", Some(0)),
            plain("li", Some(4)),
            plain("button", Some(5)),
            plain("li", Some(4)),
            plain("button", Some(7)),
        ];
        let found = |text: &str| -> Vec<usize> {
            let selector = Selector::read(text).unwrap();
            (0..dom.len())
                .filter(|at| selector.matches(&dom, *at))
                .collect()
        };
        assert_eq!(found("nav ul:nth-child(2) li:first-child button"), [6]);
        assert_eq!(found("li:first-child button"), [3, 6]);
        assert_eq!(found("nav > ul:last-of-type li:last-child"), [7]);
        assert_eq!(found("ul:first-of-type > :is(li, a)"), [2]);
        assert!(Selector::read("li:hover").is_err());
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
    fn follows_siblings_and_the_scope() {
        assert_eq!(found("button + p"), [3]);
        assert_eq!(found("button ~ p > span"), [4]);
        assert_eq!(found("p + button"), Vec::<usize>::new());
        let page = page();
        let selector = Selector::read(":scope > *").unwrap();
        let held: Vec<usize> = (0..page.len())
            .filter(|&at| selector.matches_in(&page, at, Some(1)))
            .collect();
        assert_eq!(held, [2]);
    }

    #[test]
    fn says_what_it_does_not_read() {
        assert!(Selector::read("li:hover").is_err());
        assert!(Selector::read("li:nth-child(2n + 1)").is_err());
    }
}
