//! The selectors storybook-addon-pseudo-states forces states on (`parameters.pseudo`), read as the gallery can match
//! them: there is no DOM natively, so a selector picks parts by its last compound alone, as each part says what it is
//! when it is made (`althar_kit::forced::Kind`).
//!
//! - `[data-force='hover']` at its start says which cells it is for: those whose stage forces that state (a `States`
//!   cell named hover, or with `force: 'hover'`). A selector without one is for the whole story.
//! - Its last compound picks the part: a tag (`button`, `a`, `li`, `article`, or none for any),
//!   `:is(button, a, input)`, attributes (`[role=tab]`, `[aria-label="Close the window"]`, `[aria-expanded]`,
//!   `[class*="more"]`), `:checked`.
//! - A position (`:first-child`, `:nth-child(3)`, `:last-of-type`), on the last compound or, where it has none, on the
//!   nearest compound before it, is the part's place among the parts it picks in the cell, in the order they are
//!   made: `li:first-child button` is the first button. The last is the last made in the frame before.
//! - The compounds between are not matched: `nav li > button` is any button.
//!
//! That is for a part the kit's CSS engine didn't draw. Of what it did, the selector is matched whole against the
//! elements the frame before drew, and those it finds are forced, whatever else is made ([`Counts::picked`]).

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use althar_kit::{
    forced::{Forced, Forcer, Kind},
    observe::Dom,
};

use crate::{data::Value, plays::selectors::Selector};

/// The states `parameters.pseudo` names, as their fields of [`Forced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Hover,
    Focus,
    FocusVisible,
    FocusWithin,
    Active,
}

impl State {
    fn of(key: &str) -> Option<State> {
        Some(match key {
            "hover" => State::Hover,
            "focus" => State::Focus,
            "focusVisible" => State::FocusVisible,
            "focusWithin" => State::FocusWithin,
            "active" => State::Active,
            _ => return None,
        })
    }

    fn forced(self) -> Forced {
        let mut forced = Forced::NONE;
        match self {
            State::Hover => forced.hover = true,
            State::Focus => forced.focus = true,
            State::FocusVisible => forced.focus_visible = true,
            State::FocusWithin => forced.focus_within = true,
            State::Active => forced.pressed = true,
        }
        forced
    }
}

/// Where in its parent a compound's element is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// `:first-child`, `:nth-child(n)` and their `-of-type`s: the nth, from 1.
    Nth(usize),
    /// `:last-child`, `:last-of-type`.
    Last,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Test {
    /// `[name]`.
    Has(String),
    /// `[name=value]`.
    Is(String, String),
    /// `[name*=value]`.
    Contains(String, String),
}

/// The last compound of a selector, which picks the part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// The tags it takes, or any.
    tags: Option<Vec<String>>,
    tests: Vec<Test>,
    place: Option<Place>,
}

impl Pick {
    /// Whether it picks an element the engine drew, wherever it is.
    fn takes_element(&self, element: &Dom) -> bool {
        let attr = |name: &str| match name {
            "class" => Some(
                (element.classes.iter().map(|class| class.as_ref()))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => (element.attrs.iter())
                .find(|(own, _)| own.as_ref() == name)
                .map(|(_, value)| value.to_string()),
        };
        self.tags
            .as_ref()
            .is_none_or(|tags| tags.iter().any(|tag| tag == element.tag.as_ref()))
            && self.tests.iter().all(|test| match test {
                Test::Has(name) => attr(name).is_some(),
                Test::Is(name, value) => attr(name).as_ref() == Some(value),
                Test::Contains(name, value) => attr(name).is_some_and(|own| own.contains(value)),
            })
    }

    /// Whether it picks `kind`, wherever the part is.
    fn takes(&self, kind: &Kind) -> bool {
        self.tags
            .as_ref()
            .is_none_or(|tags| tags.iter().any(|tag| tag == kind.tag()))
            && self.tests.iter().all(|test| match test {
                Test::Has(name) => kind.get(name).is_some(),
                Test::Is(name, value) => kind.get(name) == Some(value),
                Test::Contains(name, value) => kind
                    .get(name)
                    .is_some_and(|own| own.contains(value.as_str())),
            })
    }
}

/// One selector of `parameters.pseudo`, for one state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub state: State,
    /// The forced state of the cells it is for (`[data-force='hover']`), or none for the whole story.
    pub cell: Option<String>,
    pub pick: Pick,
    /// The selector whole, as it is matched against the elements the kit's CSS engine drew.
    pub whole: Option<Selector>,
    /// Whether it asks of an element in the cell alone (`button:last-child`), not of what is around it, which a
    /// component may draw out of the engine's sight.
    pub lone: bool,
}

/// Every rule of a story's `parameters.pseudo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pseudo {
    pub rules: Vec<Rule>,
    /// The selectors it couldn't read.
    pub unread: Vec<String>,
    /// Whether nothing is forced yet: the story's first frames, before the addon applies its states (`StoryView`).
    pub held: std::cell::Cell<bool>,
}

impl Pseudo {
    pub fn of(parameters: &Value) -> Pseudo {
        let mut pseudo = Pseudo::default();
        let Some(entries) = parameters.get("pseudo").and_then(Value::entries) else {
            return pseudo;
        };
        for (key, selectors) in entries.iter() {
            let Some(state) = State::of(key) else {
                continue;
            };
            let selectors: Vec<&str> = match selectors {
                Value::String(one) => vec![one],
                Value::Array(many) => many.iter().filter_map(Value::str).collect(),
                _ => continue,
            };
            for selector in selectors {
                for one in split_top(selector, ',') {
                    match rule(state, one.trim()) {
                        Some(rule) => pseudo.rules.push(rule),
                        None => pseudo.unread.push(one.trim().to_owned()),
                    }
                }
            }
        }
        pseudo
    }

    /// The rules for the cells forcing `cell`, or with `None` for the whole story.
    pub fn for_cell(&self, cell: Option<&str>) -> Vec<(usize, Rule)> {
        self.rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.cell.as_deref() == cell)
            .map(|(at, rule)| (at, rule.clone()))
            .collect()
    }
}

/// How many parts each rule picked in a frame, so `:last-child` knows the last, kept by the story across frames.
#[derive(Default)]
pub struct Counts {
    /// The frame before's, by where the forcing was and the rule.
    before: HashMap<(Rc<str>, usize), usize>,
    now: HashMap<(Rc<str>, usize), usize>,
    /// The elements the kit's CSS engine drew in the frame before, which the selectors are read against.
    pub dom: Vec<Dom>,
}

/// What a rule picks among the elements of the frame before.
#[derive(Default)]
struct Picked {
    /// Each element, by what it is from one frame to the next.
    kept: Vec<u64>,
    /// Which of the parts of their kind they are, in the order they stand in the page, from 1; and how many there are.
    ordinals: Vec<usize>,
    of: usize,
}

impl Counts {
    /// The elements `rule` picks where the forcing is `at`: a cell's stage, which its element is named for
    /// ([`CELL`]), or the whole story. None where the engine drew nothing the selector finds, but where it asks of the
    /// element alone ([`Rule::lone`]): then nothing is what it picks, once the engine drew any of the kind.
    fn picked(&self, at: &str, rule: &Rule) -> Option<Picked> {
        let whole = rule.whole.as_ref()?;
        let stage = |mut one: usize| loop {
            let named = (self.dom[one].attrs.iter()).find(|(name, _)| name.as_ref() == CELL);
            match (named, self.dom[one].parent) {
                (Some((_, cell)), _) => return cell.as_ref() == at,
                (None, Some(above)) => one = above,
                (None, None) => return false,
            }
        };
        let mut picked = Picked::default();
        for one in 0..self.dom.len() {
            let element = &self.dom[one];
            if (rule.cell.is_some() && !stage(one)) || !rule.pick.takes_element(element) {
                continue;
            }
            picked.of += 1;
            if whole.matches(&self.dom, one) {
                picked.ordinals.push(picked.of);
                picked.kept.extend(element.kept);
            }
        }
        (!picked.ordinals.is_empty() || rule.lone && picked.of > 0).then_some(picked)
    }
}

/// The attribute a cell's stage is named by, as what forces its states knows it.
pub const CELL: &str = "data-cell";

impl Counts {
    /// A new frame: what this one counted is the one before's.
    pub fn next_frame(&mut self) {
        self.before = std::mem::take(&mut self.now);
    }
}

/// A forcer for the parts made in one place (a cell's stage, or the whole story), by the rules for it.
pub struct CellForcer {
    /// Where it is, as the counts know it.
    pub at: Rc<str>,
    pub rules: Vec<(usize, Rule)>,
    pub counts: Rc<RefCell<Counts>>,
    /// How many parts each rule has picked so far, this frame.
    taken: RefCell<Vec<usize>>,
    /// Not yet: the rules pick their parts and count them, so the last is known the frame they first force, and
    /// force nothing.
    held: bool,
    /// What each rule picks among the elements of the frame before, where it finds any.
    picked: Vec<Option<Picked>>,
}

impl CellForcer {
    /// The forcer at `at` for `rules`: a `States` cell's stage, by the rules for its state, which are none where the
    /// story names no `pseudo` (and so, as on the web, a cell named hover shows its part at rest).
    pub fn new(at: Rc<str>, rules: Vec<(usize, Rule)>, counts: Rc<RefCell<Counts>>) -> CellForcer {
        let taken = RefCell::new(vec![0; rules.len()]);
        let picked = {
            let counts = counts.borrow();
            (rules.iter().map(|(_, rule)| counts.picked(&at, rule))).collect()
        };
        CellForcer {
            at,
            rules,
            counts,
            taken,
            held: false,
            picked,
        }
    }

    /// Whether its states are held back yet ([`Pseudo::held`]): its rules still count the parts they pick.
    pub fn held(mut self, held: bool) -> CellForcer {
        self.held = held;
        self
    }
}

impl Forcer for CellForcer {
    fn take(&self, kind: &Kind) -> Forced {
        let mut forced = Forced::NONE;
        let mut taken = self.taken.borrow_mut();
        let mut counts = self.counts.borrow_mut();
        for (slot, (index, rule)) in self.rules.iter().enumerate() {
            if !rule.pick.takes(kind) {
                continue;
            }
            taken[slot] += 1;
            let ordinal = taken[slot];
            let key = (self.at.clone(), *index);
            counts.now.insert(key.clone(), ordinal);
            // Elements each known from one frame to the next are forced themselves ([`Forcer::on`]): parts aren't always
            // made in the order they stand in the page. Where one isn't known, the parts made are the elements of
            // their kind the frame before drew, where they are as many; or the part its place among those made says.
            let known = self.picked[slot].as_ref();
            let same = known.is_some_and(|picked| counts.before.get(&key) == Some(&picked.of));
            let here = match (known, rule.pick.place) {
                (Some(picked), _) if picked.kept.len() == picked.ordinals.len() => false,
                (Some(picked), _) if same => picked.ordinals.contains(&ordinal),
                (_, None) => true,
                (_, Some(Place::Nth(nth))) => ordinal == nth,
                (_, Some(Place::Last)) => counts.before.get(&key) == Some(&ordinal),
            };
            if here && !self.held {
                forced = forced.or(rule.state.forced());
            }
        }
        forced
    }

    fn on(&self, kept: u64) -> Forced {
        if self.held {
            return Forced::NONE;
        }
        (self.rules.iter().zip(&self.picked))
            .filter(|(_, picked)| (picked.as_ref()).is_some_and(|one| one.kept.contains(&kept)))
            .fold(Forced::NONE, |forced, ((_, rule), _)| {
                forced.or(rule.state.forced())
            })
    }
}

/// Splits at `separator` outside brackets and quotes.
fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None, 0);
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(letter),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, _) if letter == separator && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + letter.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// A selector's compounds, split at its combinators (` `, `>`, `+`, `~`).
fn compounds(selector: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None, None::<usize>);
    for (at, letter) in selector.char_indices() {
        let boundary = quote.is_none() && depth == 0 && matches!(letter, ' ' | '>' | '+' | '~');
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(letter),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            _ => {}
        }
        if boundary {
            if let Some(from) = start.take() {
                found.push(&selector[from..at]);
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(from) = start {
        found.push(&selector[from..]);
    }
    found
}

fn rule(state: State, selector: &str) -> Option<Rule> {
    let mut compounds = compounds(selector);
    let cell = compounds.first().and_then(|first| {
        let inner = first.strip_prefix("[data-force=")?.strip_suffix(']')?;
        Some(
            inner
                .trim_matches(|letter| letter == '\'' || letter == '"')
                .to_owned(),
        )
    });
    if cell.is_some() {
        compounds.remove(0);
    }
    let last = compounds.pop()?;
    let lone = cell.is_some() && compounds.is_empty() && !selector.contains(['>', '+', '~']);
    let mut pick = compound(last)?;
    if pick.place.is_none() {
        pick.place = compounds
            .iter()
            .rev()
            .find_map(|before| compound(before).and_then(|before| before.place));
    }
    Some(Rule {
        state,
        cell,
        pick,
        whole: Selector::read(selector).ok(),
        lone,
    })
}

/// One compound: `button:first-child`, `[role="radio"]:nth-child(2)`, `:is(button, a)`.
fn compound(text: &str) -> Option<Pick> {
    let mut pick = Pick {
        tags: None,
        tests: Vec::new(),
        place: None,
    };
    let tag_end = text.find(['[', ':', '.']).unwrap_or(text.len());
    let tag = &text[..tag_end];
    if !tag.is_empty() && tag != "*" {
        pick.tags = Some(vec![tag.to_ascii_lowercase()]);
    }
    let mut rest = &text[tag_end..];
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']')?;
            let inside = &after[..end];
            rest = &after[end + 1..];
            let unquote = |value: &str| {
                value
                    .trim()
                    .trim_matches(|letter| letter == '"' || letter == '\'')
                    .to_owned()
            };
            pick.tests
                .push(if let Some((name, value)) = inside.split_once("*=") {
                    Test::Contains(name.trim().to_owned(), unquote(value))
                } else if let Some((name, value)) = inside.split_once('=') {
                    Test::Is(name.trim().to_owned(), unquote(value))
                } else {
                    Test::Has(inside.trim().to_owned())
                });
        } else if let Some(after) = rest.strip_prefix(':') {
            let name_end = after.find(['(', ':', '[']).unwrap_or(after.len());
            let name = &after[..name_end];
            let mut argument = None;
            rest = &after[name_end..];
            if let Some(open) = rest.strip_prefix('(') {
                let mut depth = 1;
                let end = open.char_indices().find_map(|(at, letter)| {
                    match letter {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    (depth == 0).then_some(at)
                })?;
                argument = Some(&open[..end]);
                rest = &open[end + 1..];
            }
            match (name, argument) {
                ("first-child" | "first-of-type", None) => pick.place = Some(Place::Nth(1)),
                ("last-child" | "last-of-type", None) => pick.place = Some(Place::Last),
                ("nth-child" | "nth-of-type", Some(nth)) => {
                    pick.place = Some(Place::Nth(nth.trim().parse().ok()?))
                }
                ("checked", None) => pick.tests.push(Test::Has("checked".into())),
                ("is" | "where", Some(list)) => {
                    let tags: Vec<String> = split_top(list, ',')
                        .into_iter()
                        .map(|tag| tag.trim().to_ascii_lowercase())
                        .collect();
                    if tags
                        .iter()
                        .any(|tag| !tag.chars().all(|letter| letter.is_ascii_alphanumeric()))
                    {
                        return None;
                    }
                    pick.tags = Some(match pick.tags.take() {
                        Some(own) => own.into_iter().filter(|tag| tags.contains(tag)).collect(),
                        None => tags,
                    });
                }
                _ => return None,
            }
        } else {
            // A class: the part says its class names as an attribute.
            let after = rest.strip_prefix('.')?;
            let end = after.find(['[', ':', '.']).unwrap_or(after.len());
            pick.tests
                .push(Test::Contains("class".into(), after[..end].to_owned()));
            rest = &after[end..];
        }
    }
    Some(pick)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::forced::{Forced, Forcer, Kind};

    use super::{CellForcer, Counts, Place, Pseudo, State, compounds};
    use crate::data::Value;

    fn pseudo(json: &str) -> Pseudo {
        let parameters: Value =
            serde_json::from_str(&format!(r#"{{ "pseudo": {json} }}"#)).unwrap();
        Pseudo::of(&parameters)
    }

    #[test]
    fn splits_a_selector_at_its_combinators() {
        assert_eq!(
            compounds("[data-force='hover'] > :first-child:is(button, a)"),
            ["[data-force='hover']", ":first-child:is(button, a)"]
        );
        assert_eq!(
            compounds(r#"[data-force='focus'] button[aria-label="Close the window"]"#),
            [
                "[data-force='focus']",
                r#"button[aria-label="Close the window"]"#
            ]
        );
    }

    #[test]
    fn reads_the_states_grids_selectors() {
        let read = pseudo(
            r#"{ "hover": ["[data-force='hover'] > :first-child:is(button, a, input, textarea)",
                           "[data-force='hover'] > :first-child > button:first-child"],
                 "active": ["[data-force='pressed'] li:first-child button"],
                 "focusVisible": ["[data-force='focus'] [role=\"radio\"][aria-checked=\"true\"]"],
                 "focusWithin": ["[data-force='focus'] [class*=\"actions\"]"] }"#,
        );
        assert!(read.unread.is_empty(), "{:?}", read.unread);
        assert_eq!(read.rules.len(), 5);
        let hover = &read.rules[0];
        assert_eq!(hover.state, State::Hover);
        assert_eq!(hover.cell.as_deref(), Some("hover"));
        assert_eq!(hover.pick.place, Some(Place::Nth(1)));
        let pressed = &read.rules[2];
        assert_eq!(pressed.cell.as_deref(), Some("pressed"));
        // `li:first-child button`: the position before the last compound is the button's.
        assert_eq!(pressed.pick.place, Some(Place::Nth(1)));
    }

    fn forcer(pseudo: &Pseudo, cell: Option<&str>, counts: &Rc<RefCell<Counts>>) -> CellForcer {
        CellForcer::new("cell".into(), pseudo.for_cell(cell), counts.clone())
    }

    #[test]
    fn forces_the_parts_a_selector_picks_in_the_order_they_are_made() {
        let read = pseudo(
            r#"{ "hover": ["[data-force='hover'] button:nth-of-type(2)", "[data-force='hover'] [role=tab]"],
                 "focus": ["[data-force='focus'] input"] }"#,
        );
        let counts = Rc::new(RefCell::new(Counts::default()));
        let hover = forcer(&read, Some("hover"), &counts);
        let made = [
            hover.take(&Kind::new("button")),
            hover.take(&Kind::new("a")),
            hover.take(&Kind::new("button")),
            hover.take(&Kind::new("button").role("tab")),
        ];
        assert_eq!(
            made,
            [Forced::NONE, Forced::NONE, Forced::HOVER, Forced::HOVER]
        );
        // The focus cell's rules aren't the hover cell's.
        let focus = forcer(&read, Some("focus"), &counts);
        assert!(focus.take(&Kind::new("input")).focus);
        assert_eq!(focus.take(&Kind::new("button")), Forced::NONE);
    }

    #[test]
    fn the_last_is_the_last_made_in_the_frame_before() {
        let read = pseudo(r#"{ "active": ["[data-force='pressed'] button:last-child"] }"#);
        let counts = Rc::new(RefCell::new(Counts::default()));
        let frame = || {
            let pressed = forcer(&read, Some("pressed"), &counts);
            let made: Vec<bool> = (0..3)
                .map(|_| pressed.take(&Kind::new("button")).pressed)
                .collect();
            counts.borrow_mut().next_frame();
            made
        };
        assert_eq!(frame(), [false, false, false]);
        assert_eq!(frame(), [false, false, true]);
    }

    #[test]
    fn matches_attributes_as_the_part_says_them() {
        let read = pseudo(
            r#"{ "hover": ["[data-force='hover'] button[aria-label=\"Close the window\"]", "article"],
                 "focus": ["[data-force='focus'] [aria-expanded]", "[data-force='focus'] [class*=\"more\"]"] }"#,
        );
        let counts = Rc::new(RefCell::new(Counts::default()));
        let hover = forcer(&read, Some("hover"), &counts);
        assert!(
            !hover
                .take(&Kind::new("button").attr("aria-label", "Minimise"))
                .hover
        );
        assert!(
            hover
                .take(&Kind::new("button").attr("aria-label", "Close the window"))
                .hover
        );
        let story = forcer(&read, None, &counts);
        assert!(story.take(&Kind::new("article")).hover);
        let focus = forcer(&read, Some("focus"), &counts);
        assert!(
            focus
                .take(&Kind::new("button").attr("aria-expanded", "false"))
                .focus
        );
        assert!(
            focus
                .take(&Kind::new("div").attr("class", "row more"))
                .focus
        );
        assert!(
            !focus
                .take(&Kind::new("div").attr("class", "showMore"))
                .focus
        );
    }
}
