//! Selectors, as the kit's modules write them, and whether one matches an element.
//!
//! A selector is read once, when its sheet is ([`parse`]): compounds joined by combinators, each compound a tag and
//! its tests (classes, attributes, states, where it stands among its siblings, `:is()`, `:where()`, `:not()` and
//! `:has()`), with its pseudo-element and its specificity. It reads strictly: a pseudo-class it doesn't know is an
//! error, which the tests of the compiled sheets would find.
//!
//! Matching ([`Selector::matches`]) reads an element through [`Element`]: what it is, and its parent, siblings and
//! children. A class is its sheet's own (a CSS module's class means nothing in another module), unless the module
//! wrote it `:global(.name)`.

use std::fmt;

/// A state of an element that a pseudo-class reads, and that changes without the element being made again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum State {
    Hover = 1,
    Active = 1 << 1,
    Focus = 1 << 2,
    FocusVisible = 1 << 3,
    FocusWithin = 1 << 4,
    Disabled = 1 << 5,
    Checked = 1 << 6,
    Indeterminate = 1 << 7,
    PlaceholderShown = 1 << 8,
    /// `:root`, which no element of the kit is: the tokens are the theme's.
    Root = 1 << 9,
    ReadOnly = 1 << 10,
}

/// A set of [`State`]s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct States(pub u16);

impl States {
    pub const NONE: States = States(0);

    pub fn has(self, state: State) -> bool {
        self.0 & state as u16 != 0
    }

    #[must_use]
    pub fn with(self, state: State, on: bool) -> States {
        if on {
            States(self.0 | state as u16)
        } else {
            States(self.0 & !(state as u16))
        }
    }

    #[must_use]
    pub fn or(self, other: States) -> States {
        States(self.0 | other.0)
    }
}

/// What joins two compounds: the element the right one matches is the left one's descendant, child, next sibling or
/// a later sibling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    Descendant,
    Child,
    Next,
    Later,
}

/// How an attribute selector compares the attribute with its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrOp {
    /// `[name]`
    Set,
    /// `[name=value]`
    Is,
    /// `[name~=value]`: one of its words.
    Word,
    /// `[name|=value]`: it, or it and a hyphen at the start.
    Dash,
    /// `[name^=value]`
    Starts,
    /// `[name$=value]`
    Ends,
    /// `[name*=value]`
    Holds,
}

/// One test of a compound.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// A class of the selector's own module.
    Class(&'static str),
    /// A class written `:global(.name)`.
    Global(&'static str),
    Id(&'static str),
    Attr {
        name: &'static str,
        op: AttrOp,
        value: &'static str,
        /// `[name=value i]`
        any_case: bool,
    },
    State(State),
    /// `:enabled`
    Enabled,
    /// `:nth-child(an+b)`, and `:first-child`, `:last-child`, `:nth-last-child()`, the `-of-type` forms.
    Nth {
        a: i32,
        b: i32,
        from_end: bool,
        of_type: bool,
    },
    Empty,
    /// `:is()` and `:where()`: `counts` is whether it adds to the specificity.
    Is(Vec<Selector>, bool),
    Not(Vec<Selector>),
    /// `:has()`: each selector with the combinator it starts with.
    Has(Vec<(Combinator, Selector)>),
}

/// A tag and tests that one element passes together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compound {
    /// `None` for `*` or no tag.
    pub tag: Option<&'static str>,
    pub tests: Vec<Test>,
}

/// A selector: its compounds from left to right, `joins[i]` between `parts[i]` and `parts[i + 1]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub parts: Vec<Compound>,
    pub joins: Vec<Combinator>,
    /// `::before`, as `before`; a pseudo-element with an argument keeps it (`highlight(find)`).
    pub pseudo: Option<&'static str>,
    /// Ids, then classes, then tags, ten bits each.
    pub specificity: u32,
}

/// What a selector matches against. `'a` is how long its tag and attributes are lent for.
pub trait Element<'a>: Copy {
    fn tag(self) -> &'a str;
    /// Whether it has the class `name` of the module `sheet`.
    fn class(self, sheet: u16, name: &str) -> bool;
    /// Whether it has the global class `name`.
    fn global(self, name: &str) -> bool;
    fn id(self) -> Option<&'a str>;
    fn attr(self, name: &str) -> Option<&'a str>;
    /// Whether it is in `state`. An implementation may note that it was asked: the state matters to how it looks.
    fn state(self, state: State) -> bool;
    fn parent(self) -> Option<Self>;
    /// The element before it among its parent's children.
    fn prev(self) -> Option<Self>;
    fn next(self) -> Option<Self>;
    /// How many of its siblings before it aren't known here, or, `after`, after it: a component's own element stands
    /// among its consumer's others.
    fn unseen(self, after: bool) -> i32 {
        let _ = after;
        0
    }
    fn first_child(self) -> Option<Self>;
    /// Whether it is the element `other`.
    fn same(self, other: Self) -> bool;
    /// `:empty`: no element and no text in it.
    fn empty(self) -> bool;
}

/// The sheet a class without `:global` is of, for [`Element::class`].
#[derive(Clone, Copy)]
pub struct Of(pub u16);

impl Selector {
    /// Whether `element` is what the selector's last compound matches, with the rest matched around it.
    pub fn matches<'a, E: Element<'a>>(&self, element: E, of: Of) -> bool {
        self.matches_from(self.parts.len() - 1, element, of, None)
    }

    /// Matches `parts[..=at]` leftwards from `element`; `anchor`, for a `:has()`, is the element the leftmost
    /// compound's element must stand in `anchor.0` to.
    fn matches_from<'a, E: Element<'a>>(
        &self,
        at: usize,
        element: E,
        of: Of,
        anchor: Option<(Combinator, E)>,
    ) -> bool {
        if !self.parts[at].matches(element, of) {
            return false;
        }
        let Some(join) = (match at {
            0 => anchor.map(|(join, _)| join),
            _ => Some(self.joins[at - 1]),
        }) else {
            return true;
        };
        let reaches = |other: E| match (at, anchor) {
            (0, Some((_, anchor))) => other.same(anchor),
            (0, None) => true,
            _ => self.matches_from(at - 1, other, of, anchor),
        };
        match join {
            Combinator::Child => element.parent().is_some_and(reaches),
            Combinator::Next => element.prev().is_some_and(reaches),
            Combinator::Descendant => {
                let mut above = element.parent();
                while let Some(parent) = above {
                    if reaches(parent) {
                        return true;
                    }
                    above = parent.parent();
                }
                false
            }
            Combinator::Later => {
                let mut before = element.prev();
                while let Some(sibling) = before {
                    if reaches(sibling) {
                        return true;
                    }
                    before = sibling.prev();
                }
                false
            }
        }
    }

    /// `:has()`: whether something `join` of `anchor` matches.
    fn found_from<'a, E: Element<'a>>(&self, join: Combinator, anchor: E, of: Of) -> bool {
        let last = self.parts.len() - 1;
        let try_at = |element: E| self.matches_from(last, element, of, Some((join, anchor)));
        // Everything under `top`, itself too.
        fn under<'a, E: Element<'a>>(top: E, try_at: &dyn Fn(E) -> bool) -> bool {
            if try_at(top) {
                return true;
            }
            let mut child = top.first_child();
            while let Some(own) = child {
                if under(own, try_at) {
                    return true;
                }
                child = own.next();
            }
            false
        }
        let mut candidate = match join {
            Combinator::Descendant | Combinator::Child => anchor.first_child(),
            Combinator::Next | Combinator::Later => anchor.next(),
        };
        while let Some(element) = candidate {
            if under(element, &try_at) {
                return true;
            }
            candidate = element.next();
        }
        false
    }
}

impl Compound {
    /// Whether `element` passes every test. What an element is (its tag, classes, attributes and place) is tested
    /// before its states, so a state is only asked of an element the compound could match.
    pub fn matches<'a, E: Element<'a>>(&self, element: E, of: Of) -> bool {
        if let Some(tag) = self.tag
            && !element.tag().eq_ignore_ascii_case(tag)
        {
            return false;
        }
        self.tests
            .iter()
            .filter(|test| !test.dynamic())
            .all(|test| test.passes(element, of))
            && self
                .tests
                .iter()
                .filter(|test| test.dynamic())
                .all(|test| test.passes(element, of))
    }
}

impl Test {
    fn dynamic(&self) -> bool {
        matches!(
            self,
            Test::State(_)
                | Test::Enabled
                | Test::Is(..)
                | Test::Not(_)
                | Test::Has(_)
                | Test::Empty
        )
    }

    fn passes<'a, E: Element<'a>>(&self, element: E, of: Of) -> bool {
        match self {
            Test::Class(name) => element.class(of.0, name),
            Test::Global(name) => element.global(name),
            Test::Id(id) => element.id() == Some(id),
            Test::Attr {
                name,
                op,
                value,
                any_case,
            } => element.attr(name).is_some_and(|own| {
                let (own, value) = match any_case {
                    true => (own.to_ascii_lowercase(), value.to_ascii_lowercase()),
                    false => (own.to_owned(), (*value).to_owned()),
                };
                match op {
                    AttrOp::Set => true,
                    AttrOp::Is => own == value,
                    AttrOp::Word => own.split_ascii_whitespace().any(|word| word == value),
                    AttrOp::Dash => {
                        own == value
                            || own
                                .strip_prefix(&value)
                                .is_some_and(|rest| rest.starts_with('-'))
                    }
                    AttrOp::Starts => !value.is_empty() && own.starts_with(&value),
                    AttrOp::Ends => !value.is_empty() && own.ends_with(&value),
                    AttrOp::Holds => !value.is_empty() && own.contains(&value),
                }
            }),
            Test::State(state) => element.state(*state),
            Test::Enabled => !element.state(State::Disabled),
            Test::Nth {
                a,
                b,
                from_end,
                of_type,
            } => {
                let step = |element: E| match from_end {
                    true => element.next(),
                    false => element.prev(),
                };
                let mut index = 1 + element.unseen(*from_end);
                let mut other = step(element);
                while let Some(sibling) = other {
                    if !of_type || sibling.tag().eq_ignore_ascii_case(element.tag()) {
                        index += 1;
                    }
                    // Past the one place it names, it is not the one, however many more there are: `:last-child` asked of each of
                    // a list's items would count them all for each.
                    if *a == 0 && index > *b {
                        return false;
                    }
                    other = step(sibling);
                }
                // index = a·n + b for some n ≥ 0.
                match a {
                    0 => index == *b,
                    a => (index - b) % a == 0 && (index - b) / a >= 0,
                }
            }
            Test::Empty => element.empty(),
            Test::Is(list, _) => list.iter().any(|selector| selector.matches(element, of)),
            Test::Not(list) => !list.iter().any(|selector| selector.matches(element, of)),
            Test::Has(list) => list
                .iter()
                .any(|(join, selector)| selector.found_from(*join, element, of)),
        }
    }

    fn specificity(&self) -> u32 {
        let most = |list: &[Selector]| {
            list.iter()
                .map(|selector| selector.specificity)
                .max()
                .unwrap_or(0)
        };
        match self {
            Test::Id(_) => ID,
            Test::Is(list, true) | Test::Not(list) => most(list),
            Test::Is(_, false) => 0,
            Test::Has(list) => list
                .iter()
                .map(|(_, selector)| selector.specificity)
                .max()
                .unwrap_or(0),
            _ => CLASS,
        }
    }
}

pub(crate) const ID: u32 = 1 << 20;
pub(crate) const CLASS: u32 = 1 << 10;
pub(crate) const TAG: u32 = 1;

/// Why a selector wasn't read.
#[derive(Debug, PartialEq, Eq)]
pub struct Unread(pub String);

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reads one selector (not a list: the compiler writes a rule's selectors one by one).
pub fn parse(text: &'static str) -> Result<Selector, Unread> {
    let mut reader = Reader { text, at: 0 };
    let selector = reader.selector()?;
    match reader.at == text.len() {
        true => Ok(selector),
        false => Err(reader.unread("what follows")),
    }
}

/// A list of selectors, as `:is()` takes one.
fn parse_list(text: &'static str) -> Result<Vec<Selector>, Unread> {
    split_top(text).into_iter().map(parse).collect()
}

/// `text` at each comma outside brackets, trimmed.
fn split_top(text: &'static str) -> Vec<&'static str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0, 0);
    let mut quote = None;
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(letter),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

struct Reader {
    text: &'static str,
    at: usize,
}

impl Reader {
    fn unread(&self, what: &str) -> Unread {
        Unread(format!(
            "{what} at `{}` in `{}`",
            &self.text[self.at.min(self.text.len())..],
            self.text
        ))
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn eat(&mut self, letter: char) -> bool {
        let found = self.peek() == Some(letter);
        if found {
            self.at += letter.len_utf8();
        }
        found
    }

    fn spaces(&mut self) -> bool {
        let before = self.at;
        while self.eat(' ') {}
        self.at > before
    }

    fn ident(&mut self) -> Result<&'static str, Unread> {
        let rest = &self.text[self.at..];
        let end = rest
            .find(|letter: char| !(letter.is_alphanumeric() || letter == '-' || letter == '_'))
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(self.unread("a name expected"));
        }
        self.at += end;
        Ok(&rest[..end])
    }

    /// What is in the brackets that open here, `(` to its `)`.
    fn bracketed(&mut self) -> Result<&'static str, Unread> {
        let rest = &self.text[self.at..];
        let (mut depth, mut quote) = (0, None);
        for (at, letter) in rest.char_indices() {
            match (quote, letter) {
                (Some(open), _) if letter == open => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(letter),
                (None, '(' | '[') => depth += 1,
                (None, ')' | ']') => {
                    depth -= 1;
                    if depth == 0 {
                        self.at += at + 1;
                        return Ok(rest[1..at].trim());
                    }
                }
                _ => {}
            }
        }
        Err(self.unread("a bracket left open"))
    }

    fn selector(&mut self) -> Result<Selector, Unread> {
        let mut selector = Selector {
            parts: Vec::new(),
            joins: Vec::new(),
            pseudo: None,
            specificity: 0,
        };
        self.spaces();
        loop {
            if selector.pseudo.is_some() {
                return Err(self.unread("a compound after a pseudo-element"));
            }
            let ((parts, joins), compound, pseudo, specificity) = self.compound()?;
            selector.parts.extend(parts);
            selector.joins.extend(joins);
            selector.parts.push(compound);
            selector.pseudo = pseudo;
            selector.specificity += specificity;
            let spaced = self.spaces();
            let join = match self.peek() {
                None => break,
                Some('>') => Combinator::Child,
                Some('+') => Combinator::Next,
                Some('~') => Combinator::Later,
                Some(_) if spaced => {
                    selector.joins.push(Combinator::Descendant);
                    continue;
                }
                Some(_) => return Err(self.unread("a combinator expected")),
            };
            self.at += 1;
            self.spaces();
            selector.joins.push(join);
        }
        Ok(selector)
    }

    /// Whether the pseudo-class whose name starts at `name` is the first thing of the compound that starts at
    /// `start`.
    fn at_start_of_compound(&self, start: usize, name: usize) -> bool {
        self.text[start..name].trim_start_matches(':').is_empty()
    }

    /// A compound, its pseudo-element if it ends in one, and its specificity; and the compounds and joins a
    /// `:global()` of several compounds puts before it.
    #[allow(clippy::type_complexity)]
    fn compound(
        &mut self,
    ) -> Result<
        (
            (Vec<Compound>, Vec<Combinator>),
            Compound,
            Option<&'static str>,
            u32,
        ),
        Unread,
    > {
        let mut before = (Vec::new(), Vec::new());
        let mut compound = Compound::default();
        let mut specificity = 0;
        let mut pseudo = None;
        let start = self.at;
        if self.eat('*') {
        } else if self.peek().is_some_and(char::is_alphabetic) {
            compound.tag = Some(self.ident()?);
            specificity += TAG;
        }
        loop {
            let test = match self.peek() {
                Some('.') => {
                    self.at += 1;
                    Test::Class(self.ident()?)
                }
                Some('#') => {
                    self.at += 1;
                    Test::Id(self.ident()?)
                }
                Some('[') => self.attr()?,
                Some(':') => {
                    self.at += 1;
                    let element = self.eat(':');
                    let from = self.at;
                    let name = self.ident()?;
                    let inner = match self.peek() {
                        Some('(') => Some(self.bracketed()?),
                        _ => None,
                    };
                    if element || matches!(name, "before" | "after") {
                        // With its argument, as written: `highlight(find)`.
                        pseudo = Some(&self.text[from..self.at]);
                        specificity += TAG;
                        break;
                    }
                    if name == "global" {
                        // `:global(.name)`, `:global([data-term='dark'])`, `:global(code + code)`: a selector
                        // whose classes are the page's. Its last compound is this one, which may go on
                        // (`:global(.a).b`); what it has before that comes before this.
                        let inner = inner.ok_or_else(|| self.unread(":global without brackets"))?;
                        let mut reader = Reader { text: inner, at: 0 };
                        let mut global = reader.selector()?;
                        if reader.at != inner.len() {
                            return Err(reader.unread(":global of more than a selector"));
                        }
                        globalise(&mut global);
                        let last = global.parts.pop().unwrap_or_default();
                        if !global.parts.is_empty() {
                            if self.at_start_of_compound(start, from) && before.0.is_empty() {
                                before = (global.parts, global.joins);
                            } else {
                                return Err(
                                    self.unread(":global of several compounds inside a compound")
                                );
                            }
                        }
                        if last.tag.is_some() {
                            compound.tag = last.tag;
                        }
                        compound.tests.extend(last.tests);
                        specificity += global.specificity;
                        // `:global(::highlight(found))`: the pseudo-element ends the compound, as written.
                        if global.pseudo.is_some() {
                            pseudo = global.pseudo;
                            break;
                        }
                        continue;
                    }
                    self.pseudo_class(name, inner)?
                }
                _ => break,
            };
            specificity += test.specificity();
            compound.tests.push(test);
        }
        if self.at == start {
            return Err(self.unread("a compound expected"));
        }
        Ok((before, compound, pseudo, specificity))
    }

    fn attr(&mut self) -> Result<Test, Unread> {
        let inner = self.bracketed()?;
        let name_end = inner
            .find(|letter: char| !(letter.is_alphanumeric() || letter == '-' || letter == '_'))
            .unwrap_or(inner.len());
        let (name, rest) = inner.split_at(name_end);
        let rest = rest.trim();
        if rest.is_empty() {
            return Ok(Test::Attr {
                name,
                op: AttrOp::Set,
                value: "",
                any_case: false,
            });
        }
        let (op, rest) = [
            ("~=", AttrOp::Word),
            ("|=", AttrOp::Dash),
            ("^=", AttrOp::Starts),
            ("$=", AttrOp::Ends),
            ("*=", AttrOp::Holds),
            ("=", AttrOp::Is),
        ]
        .into_iter()
        .find_map(|(sign, op)| rest.strip_prefix(sign).map(|rest| (op, rest.trim())))
        .ok_or_else(|| self.unread("an attribute's comparison"))?;
        let (rest, any_case) = match rest.strip_suffix(" i") {
            Some(rest) => (rest.trim(), true),
            None => (rest, false),
        };
        let value = rest
            .strip_prefix(['"', '\''])
            .and_then(|rest| rest.strip_suffix(['"', '\'']))
            .unwrap_or(rest);
        Ok(Test::Attr {
            name,
            op,
            value,
            any_case,
        })
    }

    fn pseudo_class(&mut self, name: &str, inner: Option<&'static str>) -> Result<Test, Unread> {
        let nth = |a, b, from_end, of_type| Test::Nth {
            a,
            b,
            from_end,
            of_type,
        };
        Ok(match (name, inner) {
            ("hover", None) => Test::State(State::Hover),
            ("active", None) => Test::State(State::Active),
            ("focus", None) => Test::State(State::Focus),
            ("focus-visible", None) => Test::State(State::FocusVisible),
            ("focus-within", None) => Test::State(State::FocusWithin),
            ("disabled", None) => Test::State(State::Disabled),
            ("enabled", None) => Test::Enabled,
            ("checked", None) => Test::State(State::Checked),
            ("indeterminate", None) => Test::State(State::Indeterminate),
            ("placeholder-shown", None) => Test::State(State::PlaceholderShown),
            ("read-only", None) => Test::State(State::ReadOnly),
            ("root", None) => Test::State(State::Root),
            ("empty", None) => Test::Empty,
            ("first-child", None) => nth(0, 1, false, false),
            ("last-child", None) => nth(0, 1, true, false),
            ("first-of-type", None) => nth(0, 1, false, true),
            ("last-of-type", None) => nth(0, 1, true, true),
            ("only-child", None) => Test::Is(
                vec![Selector {
                    parts: vec![Compound {
                        tag: None,
                        tests: vec![nth(0, 1, false, false), nth(0, 1, true, false)],
                    }],
                    joins: Vec::new(),
                    pseudo: None,
                    specificity: CLASS,
                }],
                true,
            ),
            ("nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type", Some(inner)) => {
                let (a, b) = an_plus_b(inner).ok_or_else(|| self.unread("an+b"))?;
                nth(a, b, name.contains("last"), name.ends_with("of-type"))
            }
            ("is", Some(inner)) => Test::Is(parse_list(inner)?, true),
            ("where", Some(inner)) => Test::Is(parse_list(inner)?, false),
            ("not", Some(inner)) => Test::Not(parse_list(inner)?),
            ("has", Some(inner)) => Test::Has(
                split_top(inner)
                    .into_iter()
                    .map(|relative| {
                        let (join, rest) = match relative.chars().next() {
                            Some('>') => (Combinator::Child, &relative[1..]),
                            Some('+') => (Combinator::Next, &relative[1..]),
                            Some('~') => (Combinator::Later, &relative[1..]),
                            _ => (Combinator::Descendant, relative),
                        };
                        parse(rest.trim()).map(|selector| (join, selector))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            _ => return Err(self.unread(&format!("the pseudo-class :{name}"))),
        })
    }
}

/// Makes every class of `selector` the page's, as `:global()` does.
fn globalise(selector: &mut Selector) {
    for compound in &mut selector.parts {
        for test in &mut compound.tests {
            match test {
                Test::Class(name) => *test = Test::Global(name),
                Test::Is(list, _) | Test::Not(list) => list.iter_mut().for_each(globalise),
                Test::Has(list) => list
                    .iter_mut()
                    .for_each(|(_, selector)| globalise(selector)),
                _ => {}
            }
        }
    }
}

/// `2n+1`, `odd`, `-n+3`, `4`: its a and b.
fn an_plus_b(text: &str) -> Option<(i32, i32)> {
    let text: String = text.chars().filter(|letter| *letter != ' ').collect();
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((a, b)) = text.split_once('n') else {
        return text.parse().ok().map(|b| (0, b));
    };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        a => a.parse().ok()?,
    };
    let b = match b {
        "" => 0,
        b => b.strip_prefix('+').unwrap_or(b).parse().ok()?,
    };
    Some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree for tests.
    #[derive(Default)]
    struct Tree {
        nodes: Vec<Node>,
    }

    #[derive(Default)]
    struct Node {
        tag: &'static str,
        classes: Vec<&'static str>,
        attrs: Vec<(&'static str, &'static str)>,
        states: States,
        parent: Option<usize>,
        children: Vec<usize>,
    }

    #[derive(Clone, Copy)]
    struct At<'a>(&'a Tree, usize);

    impl Tree {
        fn add(
            &mut self,
            parent: Option<usize>,
            tag: &'static str,
            classes: &[&'static str],
            attrs: &[(&'static str, &'static str)],
            states: States,
        ) -> usize {
            let id = self.nodes.len();
            self.nodes.push(Node {
                tag,
                classes: classes.to_vec(),
                attrs: attrs.to_vec(),
                states,
                parent,
                children: Vec::new(),
            });
            if let Some(parent) = parent {
                self.nodes[parent].children.push(id);
            }
            id
        }
    }

    impl<'a> At<'a> {
        fn sibling(self, by: isize) -> Option<At<'a>> {
            let siblings = &self.0.nodes[self.0.nodes[self.1].parent?].children;
            let at = siblings.iter().position(|id| *id == self.1)? as isize + by;
            siblings
                .get(usize::try_from(at).ok()?)
                .map(|id| At(self.0, *id))
        }
    }

    impl<'a> Element<'a> for At<'a> {
        fn tag(self) -> &'a str {
            self.0.nodes[self.1].tag
        }
        fn class(self, _: u16, name: &str) -> bool {
            self.0.nodes[self.1].classes.contains(&name)
        }
        fn global(self, name: &str) -> bool {
            self.0.nodes[self.1]
                .classes
                .iter()
                .any(|own| own.strip_prefix('!') == Some(name))
        }
        fn id(self) -> Option<&'a str> {
            self.attr("id")
        }
        fn attr(self, name: &str) -> Option<&'a str> {
            self.0.nodes[self.1]
                .attrs
                .iter()
                .find(|(own, _)| *own == name)
                .map(|(_, value)| *value)
        }
        fn state(self, state: State) -> bool {
            self.0.nodes[self.1].states.has(state)
        }
        fn parent(self) -> Option<Self> {
            self.0.nodes[self.1].parent.map(|id| At(self.0, id))
        }
        fn prev(self) -> Option<Self> {
            self.sibling(-1)
        }
        fn next(self) -> Option<Self> {
            self.sibling(1)
        }
        fn first_child(self) -> Option<Self> {
            self.0.nodes[self.1]
                .children
                .first()
                .map(|id| At(self.0, *id))
        }
        fn same(self, other: Self) -> bool {
            self.1 == other.1
        }
        fn empty(self) -> bool {
            self.0.nodes[self.1].children.is_empty()
        }
    }

    /// A list of rows, the second hovered and selected, each with a label and an action.
    fn list() -> (Tree, [usize; 8]) {
        let mut tree = Tree::default();
        let none = States::NONE;
        let root = tree.add(None, "div", &["!ch-root"], &[], none);
        let list = tree.add(Some(root), "ul", &["list"], &[("data-size", "sm")], none);
        let first = tree.add(Some(list), "li", &["row"], &[], none);
        let label = tree.add(Some(first), "span", &["label"], &[], none);
        let action = tree.add(Some(first), "button", &["action"], &[], none);
        let second = tree.add(
            Some(list),
            "li",
            &["row", "on"],
            &[("aria-selected", "true"), ("data-tone", "attention quiet")],
            none.with(State::Hover, true),
        );
        let second_action = tree.add(
            Some(second),
            "button",
            &["action"],
            &[],
            none.with(State::Disabled, true),
        );
        let third = tree.add(Some(list), "li", &["row"], &[], none);
        (
            tree,
            [
                root,
                list,
                first,
                label,
                action,
                second,
                second_action,
                third,
            ],
        )
    }

    fn matches(selector: &'static str, tree: &Tree, node: usize) -> bool {
        parse(selector)
            .unwrap_or_else(|unread| panic!("{unread}"))
            .matches(At(tree, node), Of(0))
    }

    #[test]
    fn matches_compounds_and_combinators() {
        let (tree, [_, list, first, _, action, second, second_action, third]) = list();
        assert!(matches(".row", &tree, first));
        assert!(matches("li.row.on", &tree, second));
        assert!(!matches("li.row.on", &tree, first));
        assert!(matches(".list .action", &tree, action));
        assert!(matches(".list > .row > .action", &tree, action));
        assert!(!matches(".list > .action", &tree, action));
        assert!(matches(".label + .action", &tree, action));
        assert!(!matches(".label + .action", &tree, second_action));
        assert!(matches(".row ~ .row", &tree, third));
        assert!(!matches(".row ~ .row", &tree, first));
        assert!(matches(".row:hover .action", &tree, second_action));
        assert!(!matches(".row:hover .action", &tree, action));
        assert!(matches("*", &tree, list));
        assert!(matches(".list > *", &tree, third));
        assert!(matches("ul .row .action", &tree, action));
    }

    #[test]
    fn matches_attributes_states_and_places() {
        let (
            tree,
            [
                root,
                list,
                first,
                label,
                action,
                second,
                second_action,
                third,
            ],
        ) = list();
        assert!(matches("[data-size]", &tree, list));
        assert!(matches("[data-size='sm']", &tree, list));
        assert!(matches("[data-size=sm]", &tree, list));
        assert!(!matches("[data-size='md']", &tree, list));
        assert!(matches("[data-tone~='quiet']", &tree, second));
        assert!(matches("[data-tone^='att']", &tree, second));
        assert!(matches("[data-tone$='quiet']", &tree, second));
        assert!(matches("[data-tone*='n q']", &tree, second));
        assert!(matches("[aria-selected='TRUE' i]", &tree, second));
        assert!(matches(".action:disabled", &tree, second_action));
        assert!(matches(".action:not(:disabled)", &tree, action));
        assert!(matches(".action:enabled", &tree, action));
        assert!(matches(".row:first-child", &tree, first));
        assert!(matches(".row:last-child", &tree, third));
        assert!(matches(".row:nth-child(2)", &tree, second));
        assert!(matches(".row:nth-child(odd)", &tree, third));
        assert!(!matches(".row:nth-child(odd)", &tree, second));
        assert!(matches(".row:nth-child(-n+2)", &tree, second));
        assert!(!matches(".row:nth-child(-n+2)", &tree, third));
        assert!(matches(".row:nth-last-child(2)", &tree, second));
        assert!(matches("button:first-of-type", &tree, action));
        assert!(!matches("button:first-child", &tree, action));
        assert!(matches(":only-child", &tree, second_action));
        assert!(!matches(":only-child", &tree, action));
        assert!(matches(".row:empty", &tree, third));
        assert!(matches(":global(.ch-root) .label", &tree, label));
        assert!(!matches(".ch-root .label", &tree, label));
        assert!(matches(
            ":where(:global(.ch-root)) :where(button:disabled)",
            &tree,
            second_action
        ));
        assert!(matches(":is(.label, .action)", &tree, label));
        assert!(matches(
            ".list :is(.row.on > *, [data-fade])",
            &tree,
            second_action
        ));
        assert!(!matches(":root", &tree, root));
    }

    #[test]
    fn matches_has() {
        let (tree, [_, list, first, _, _, second, _, third]) = list();
        assert!(matches(".row:has(.action)", &tree, first));
        assert!(!matches(".row:has(.action)", &tree, third));
        assert!(matches(".row:has(> .label)", &tree, first));
        assert!(!matches(".row:has(> .label)", &tree, second));
        assert!(matches(".list:has(.action:disabled)", &tree, list));
        assert!(!matches(".list:has(> .action)", &tree, list));
        assert!(matches(".list:has(.row > .label + .action)", &tree, list));
        assert!(matches(".row:has(+ .row.on)", &tree, first));
        assert!(!matches(".row:has(+ .row.on)", &tree, second));
        assert!(matches(".row:has(~ .row:empty)", &tree, first));
        assert!(matches(".row:not(:has(.label))", &tree, second));
    }

    #[test]
    fn reads_pseudo_elements_and_specificity() {
        let read = |text| parse(text).unwrap();
        assert_eq!(read(".a::before").pseudo, Some("before"));
        assert_eq!(read(".a:after").pseudo, Some("after"));
        assert_eq!(read(".a::highlight(find)").pseudo, Some("highlight(find)"));
        assert_eq!(read("*::after").specificity, TAG);
        assert_eq!(read(".a").specificity, CLASS);
        assert_eq!(read("li.a:hover > b").specificity, 2 * CLASS + 2 * TAG);
        assert_eq!(read(":where(.a) :where(button)").specificity, 0);
        assert_eq!(read(".a:is(.b, #c d)").specificity, CLASS + ID + TAG);
        assert_eq!(read(".a:not(.b)").specificity, 2 * CLASS);
        assert_eq!(read(".a:has(> img)").specificity, CLASS + TAG);
        assert_eq!(read(".a:nth-child(2n + 1)").specificity, 2 * CLASS);
        assert_eq!(read("[data-x='a b']").specificity, CLASS);
        assert_eq!(
            read(":global([data-term='dark']) .term").specificity,
            2 * CLASS
        );
        let spliced = read(":global(.xterm .helper) > .term");
        assert_eq!(spliced.parts.len(), 3);
        assert_eq!(spliced.joins, [Combinator::Descendant, Combinator::Child]);
        assert_eq!(spliced.parts[1].tests, [Test::Global("helper")]);
        assert_eq!(spliced.specificity, 3 * CLASS);
        assert!(parse(".a:unknown").is_err());
        assert!(parse(".a >").is_err());
        assert!(parse(".a::before .b").is_err());
    }

    #[test]
    fn reads_an_plus_b() {
        assert_eq!(an_plus_b("2n+1"), Some((2, 1)));
        assert_eq!(an_plus_b("2n + 1"), Some((2, 1)));
        assert_eq!(an_plus_b("-n+3"), Some((-1, 3)));
        assert_eq!(an_plus_b("n"), Some((1, 0)));
        assert_eq!(an_plus_b("3"), Some((0, 3)));
        assert_eq!(an_plus_b("even"), Some((2, 0)));
        assert_eq!(an_plus_b("3n-2"), Some((3, -2)));
    }
}
