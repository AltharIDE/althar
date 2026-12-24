//! A play's script as `bun run plays` writes it (`data/README.md`, "Plays"): its steps, the targets they find, the
//! texts they match and the measures they take, read from the JSON into what the driver runs.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use regex::Regex;
use serde_json::Value;

/// A script: its steps, and whether the translator left some unsaid (`unported`), so it isn't the whole play.
#[derive(Clone, Debug)]
pub struct Script {
    pub steps: Vec<Step>,
    pub unported: bool,
}

impl Script {
    pub fn read(play: &Value) -> Result<Script> {
        Ok(Script {
            steps: steps(play.get("steps").context("a play has its steps")?)?,
            unported: play.get("unported").and_then(Value::as_bool) == Some(true),
        })
    }
}

/// One step, with the JSON it was read from: a failure says the step as the web runner says it.
#[derive(Clone, Debug)]
pub struct Step {
    pub kind: Kind,
    pub said: Value,
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// An element found and kept under a name; `optional` may find nothing (`queryBy…`).
    Find {
        target: Target,
        keep: Option<String>,
        optional: bool,
    },
    Do(Action),
    Assert(Check),
    Called(Called),
    /// Testing Library's `waitFor`: the steps again until they all hold.
    WaitFor {
        steps: Vec<Step>,
        timeout: Duration,
    },
    /// Storybook's `step()`: its steps, under a label.
    Group(Vec<Step>),
    /// The play branched on what the page shows.
    If {
        asked: Asked,
        then: Vec<Step>,
        otherwise: Vec<Step>,
    },
    /// The steps for each element a query finds, each kept under `keep` in turn.
    Each {
        target: Target,
        keep: String,
        steps: Vec<Step>,
    },
    /// What an expression comes to, kept under a name.
    Let {
        name: String,
        said: Value,
    },
    /// expect of what an expression comes to.
    Expect(Value),
    /// The steps for each of what an expression comes to, kept under `name` in turn.
    Loop {
        name: String,
        of: Value,
        steps: Vec<Step>,
    },
    /// A number, or a whole box (`rect`), kept under a name.
    Measure {
        measure: Kept,
        keep: String,
    },
    /// A check the play makes of values it has without the page.
    Known {
        said: String,
        holds: bool,
    },
    /// The play throws here.
    Fail(String),
    /// What the translator couldn't say.
    Unported {
        source: String,
        why: String,
    },
}

/// What an `if` asks: a check of the page, or expect of an expression.
#[derive(Clone, Debug)]
pub enum Asked {
    Check(Box<Check>),
    Expect(Value),
}

/// What a `measure` step keeps.
#[derive(Clone, Debug)]
pub enum Kept {
    Number(Measure),
    Rect(Box<Target>),
}

/// An action, as user-event (or Testing Library) makes it: `data/README.md`, "Actions".
#[derive(Clone, Debug)]
pub enum Action {
    /// A press, pressed `count` times (a double press, a triple).
    Click {
        target: Target,
        count: usize,
    },
    Hover(Target),
    Unhover(Target),
    Type {
        target: Target,
        text: String,
        skip_click: bool,
        /// Where the caret starts, where the play says (`initialSelectionStart`); else at the end of what it holds.
        selection: Option<(usize, usize)>,
    },
    Keyboard(String),
    Clear(Target),
    Tab {
        shift: bool,
    },
    Paste(String),
    /// Options of a select, by their values or as targets to press.
    Select {
        options: Vec<Choice>,
    },
    /// `upload`: the files a file input is given, as `userEvent.upload` gives them.
    Upload {
        target: Target,
        files: Value,
    },
    Focus(Target),
    Blur(Target),
    Fire {
        event: String,
        target: Target,
        init: Value,
    },
    Scroll {
        target: Target,
        top: Option<Measure>,
        left: Option<Measure>,
        into: bool,
        /// Into the middle of what scrolls it, not to its top (`block: 'center'`).
        centre: bool,
    },
    /// The pointer moved, pressed and let go, a button held from one to the next (`user.pointer([…])`).
    Pointer(Vec<Pointing>),
    /// The words an element holds selected, as dragging over them selects them.
    SelectWords(Target),
    /// A picture's own size, one side of it, as the play tells its page.
    Natural {
        target: Target,
        width: Option<f64>,
        height: Option<f64>,
    },
    Caret {
        target: Target,
        start: Caret,
        end: Caret,
    },
    /// The play waited: that long on the clock, or that many frames.
    Wait {
        ms: Option<u64>,
        frames: Option<u32>,
    },
    ClearCalls(Spy),
}

/// One thing the pointer does: to an element, or to a place in the window (`coords`, an expression).
#[derive(Clone, Debug)]
pub struct Pointing {
    pub target: Option<Target>,
    pub coords: Option<Value>,
    pub down: bool,
    pub up: bool,
}

#[derive(Clone, Debug)]
pub enum Choice {
    Value(String),
    Target(Box<Target>),
}

/// Where a caret goes: a place in a field's value, or its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caret {
    At(usize),
    End,
}

/// A check of the page (`assert`), turned round by `not`.
#[derive(Clone, Debug)]
pub struct Check {
    pub what: Assert,
    pub target: Option<Target>,
    pub not: bool,
}

#[derive(Clone, Debug)]
pub enum Assert {
    Present,
    Absent,
    Visible,
    Focused,
    Disabled,
    Checked,
    Mixed,
    Required,
    Invalid,
    Empty,
    /// `toHaveTextContent(text)`, or its text content exactly (`equals`), or how many times a pattern is found in it
    /// (`times`: `text.match(/done/g)` has that length).
    Text {
        times: Option<usize>,
        text: Option<Text>,
        equals: Option<String>,
    },
    Attribute {
        name: String,
        value: Option<Text>,
    },
    /// A property of its style: its inline style (`el.style`), or as computed (`toHaveStyle`).
    Style {
        property: String,
        value: String,
        inline: bool,
    },
    Value(Value),
    DisplayValue(Vec<Text>),
    Name(Option<Text>),
    Description(Option<Text>),
    Count {
        count: Option<usize>,
        min: Option<usize>,
        max: Option<usize>,
    },
    Texts(Value),
    FocusWithin,
    Same(Target),
    Contains(Target),
    Role(String),
    Before(Target),
    Measure {
        left: Measure,
        is: String,
        right: Box<Measure>,
        digits: i32,
    },
}

/// A mock handler of the story's: by the arg it is (`question.onAnswer`, `needs.1.onOpen`, `run.props.onRun`), or,
/// `local`, one a runner can't surely read by that: the stories file's own, whose calls are those of the prop the
/// story hands it on as (`prop`) where it says one, or one of several functions the args have under one key.
#[derive(Clone, Debug)]
pub struct Spy {
    pub path: String,
    pub local: bool,
    pub prop: Option<String>,
}

impl Spy {
    pub fn read(value: &Value, key: &str) -> Result<Spy> {
        Ok(Spy {
            path: text_at(value, key)?,
            local: value.get("local").and_then(Value::as_bool) == Some(true),
            prop: value.get("prop").and_then(Value::as_str).map(str::to_owned),
        })
    }
}

/// A `called` step: a check of a mock handler's calls.
#[derive(Clone, Debug)]
pub struct Called {
    pub spy: Spy,
    pub not: bool,
    pub with: Option<Vec<Value>>,
    pub last: bool,
    pub nth: Option<usize>,
    pub times: Option<usize>,
}

/// A number a play measures (`data/README.md`, "A measure").
#[derive(Clone, Debug)]
pub enum Measure {
    Number(f64),
    /// An edge or size of an element's box now, or of one kept.
    Box {
        side: String,
        of: BoxOf,
    },
    /// Its scroll, client or offset size or position (`scrollWidth`).
    Element {
        kind: String,
        side: String,
        of: Box<Target>,
    },
    Kept(String),
    Op {
        op: String,
        of: Vec<Measure>,
    },
    /// The number an expression comes to.
    Js(Value),
}

#[derive(Clone, Debug)]
pub enum BoxOf {
    Target(Box<Target>),
    Kept(String),
}

/// An element found as Testing Library finds it (`data/README.md`, "Targets").
#[derive(Clone, Debug)]
pub struct Target {
    pub by: By,
    /// Where it is looked for.
    pub scope: Scope,
    /// Every match (`getAllBy…`), or with `index` the one at that place (from the end when negative).
    pub all: bool,
    pub index: Option<i64>,
    /// How long it may take to come (`findBy…`).
    pub wait: Option<Duration>,
    /// `getByText`'s `selector`: only an element matching it is found by its text.
    pub matching: Option<String>,
    /// `getByText`'s `ignore`: an element matching it isn't found by its text.
    pub ignore: Option<String>,
}

#[derive(Clone, Debug)]
pub enum By {
    Role {
        role: String,
        name: Option<Text>,
        description: Option<Text>,
        states: RoleStates,
    },
    Text(Text),
    Label(Text),
    Placeholder(Text),
    Title(Text),
    DisplayValue(Text),
    AltText(Text),
    TestId(String),
    Ref(String),
    Focused,
    Root,
    Body,
    /// The nearest element holding `of`, or `of` itself, with a role (`closest('li')`) or matching a CSS selector
    /// (`closest('[data-status]')`).
    Closest {
        nearest: Nearest,
        of: Box<Target>,
    },
    /// An element next to `of` in the document, among those the kit's CSS engine drew (`parentElement`, …).
    Walk {
        walk: Walk,
        of: Box<Target>,
    },
    /// The elements a CSS selector matches (`querySelector`), among those the kit's CSS engine drew.
    Selector(String),
    /// What an expression comes to, once worked out ([`By::Given`]).
    Js(Value),
    Given(super::targets::Found),
}

/// What `closest` looks for.
#[derive(Clone, Debug)]
pub enum Nearest {
    Role(String),
    Selector(String),
}

impl Nearest {
    /// The CSS selector that finds it among the elements the kit's CSS engine drew: a role's is the tags that have
    /// it and the attribute that gives it.
    pub fn selector(&self) -> String {
        match self {
            Nearest::Selector(selector) => selector.clone(),
            Nearest::Role(role) => {
                let tags: &[&str] = match role.as_str() {
                    "listitem" => &["li"],
                    "paragraph" => &["p"],
                    "article" => &["article"],
                    "button" => &["button"],
                    "list" => &["ul", "ol"],
                    "navigation" => &["nav"],
                    "dialog" => &["dialog"],
                    "table" => &["table"],
                    "row" => &["tr"],
                    "code" => &["code"],
                    "blockquote" => &["blockquote"],
                    "strong" => &["strong"],
                    "emphasis" => &["em"],
                    "deletion" => &["del"],
                    "insertion" => &["ins"],
                    _ => &[],
                };
                let mut all: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
                all.push(format!("[role=\"{role}\"]"));
                all.join(", ")
            }
        }
    }
}

/// A step through the document from an element: to its parent, the element before or after it, or its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    Parent,
    Previous,
    Next,
    Children,
}

/// `getByRole`'s filters of a node's states, where the target gives them.
#[derive(Clone, Debug, Default)]
pub struct RoleStates {
    pub level: Option<u64>,
    pub selected: Option<bool>,
    pub checked: Option<bool>,
    pub pressed: Option<bool>,
    pub expanded: Option<bool>,
    pub busy: Option<bool>,
    pub current: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum Scope {
    /// The story's root (`within(canvasElement)`): the page, not what floats over it.
    Root,
    /// The whole document, overlays and all (`screen`).
    Document,
    Within(Box<Target>),
}

/// Text matched as Testing Library matches it: a whole string (whitespace collapsed), any part of one in any case
/// (`exact: false`), or a pattern.
#[derive(Clone, Debug)]
pub enum Text {
    Exact(String),
    Loose(String),
    Pattern(Regex),
}

impl Text {
    fn read(value: &Value, exact: bool) -> Result<Text> {
        match value {
            Value::String(text) if exact => Ok(Text::Exact(text.clone())),
            Value::String(text) => Ok(Text::Loose(text.clone())),
            Value::Object(pattern) => {
                let source = pattern
                    .get("regexp")
                    .and_then(Value::as_str)
                    .context("a pattern has its regexp")?;
                Ok(Text::Pattern(pattern_of(
                    source,
                    pattern
                        .get("flags")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                )?))
            }
            Value::Number(number) => Ok(Text::Exact(number.to_string())),
            _ => bail!("a text is a string or a pattern, not {value}"),
        }
    }

    /// Whether `text` matches, as Testing Library's `matches` (or `fuzzyMatches` where loose), its whitespace
    /// collapsed first.
    pub fn matches(&self, text: &str) -> bool {
        let text = collapse(text);
        match self {
            Text::Exact(want) => text == *want,
            Text::Loose(want) => text.to_lowercase().contains(&want.to_lowercase()),
            Text::Pattern(pattern) => pattern.is_match(&text),
        }
    }

    /// Whether an accessible name is it, as Testing Library computes names from the DOM: where `text-transform`
    /// drew it in capitals, Chromium's name (the tree's) is in capitals too, and the DOM's words are what the play
    /// asked for.
    ///
    /// And where a block of hidden words follows inline ones (`Artifacts<VisuallyHidden>, new</VisuallyHidden>`),
    /// Chromium's name has a space between the two that the DOM's words don't, before the punctuation that starts
    /// the hidden ones.
    pub fn names(&self, name: &str) -> bool {
        self.matches(name)
            || matches!(self, Text::Exact(want)
                if name.chars().any(char::is_alphabetic)
                    && name == name.to_uppercase()
                    && collapse(name) == want.to_uppercase())
            || matches!(self, Text::Exact(want) if joined(&collapse(name)) == *want)
    }

    /// Whether any part of `text` is it: jest-dom's `toHaveTextContent`, which a string matches anywhere in.
    /// How many times it is found in `text`, one after another, as `text.match(/…/g)` finds a pattern.
    pub fn times_in(&self, text: &str) -> usize {
        match self {
            Text::Exact(want) | Text::Loose(want) if want.is_empty() => 0,
            Text::Exact(want) | Text::Loose(want) => text.matches(want.as_str()).count(),
            Text::Pattern(pattern) => pattern.find_iter(text).count(),
        }
    }

    pub fn found_in(&self, text: &str) -> bool {
        let text = collapse(text);
        match self {
            Text::Exact(want) | Text::Loose(want) => text.contains(&collapse(want)),
            Text::Pattern(pattern) => pattern.is_match(&text),
        }
    }
}

/// Words with no space before the punctuation that follows them: "Artifacts , new" as "Artifacts, new".
fn joined(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for c in words.chars() {
        if matches!(c, ',' | '.' | ';' | ':' | '!' | '?') && out.ends_with(' ') {
            out.pop();
        }
        out.push(c);
    }
    out
}

/// A JavaScript pattern as the `regex` crate reads it: its flags inline.
pub fn pattern_of(source: &str, flags: &str) -> Result<Regex> {
    let inline: String = flags.chars().filter(|flag| "ims".contains(*flag)).collect();
    let source = match inline.is_empty() {
        true => source.to_owned(),
        false => format!("(?{inline}){source}"),
    };
    Regex::new(&source).with_context(|| format!("the pattern /{source}/"))
}

/// Whitespace collapsed and trimmed, as Testing Library's default normaliser does.
pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn steps(value: &Value) -> Result<Vec<Step>> {
    value
        .as_array()
        .context("steps are a list")?
        .iter()
        .map(step)
        .collect()
}

fn text_at(value: &Value, key: &str) -> Result<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .with_context(|| format!("a step has its {key}"))
}

fn step(value: &Value) -> Result<Step> {
    let flag = |key: &str| value.get(key).and_then(Value::as_bool) == Some(true);
    let kind = if let Some(target) = value.get("find") {
        Kind::Find {
            target: Target::read(target)?,
            keep: value.get("as").and_then(Value::as_str).map(str::to_owned),
            optional: flag("optional"),
        }
    } else if value.get("do").is_some() {
        Kind::Do(action(value)?)
    } else if value.get("assert").is_some() {
        Kind::Assert(check(value)?)
    } else if value.get("called").is_some() {
        Kind::Called(Called {
            spy: Spy::read(value, "called")?,
            not: flag("not"),
            with: value.get("with").and_then(Value::as_array).cloned(),
            last: flag("last"),
            nth: value
                .get("nth")
                .and_then(Value::as_u64)
                .map(|nth| nth as usize),
            times: value
                .get("times")
                .and_then(Value::as_u64)
                .map(|times| times as usize),
        })
    } else if let Some(inner) = value.get("waitFor") {
        Kind::WaitFor {
            steps: steps(inner)?,
            timeout: Duration::from_millis(
                value.get("timeout").and_then(Value::as_u64).unwrap_or(1000),
            ),
        }
    } else if value.get("step").is_some() {
        Kind::Group(steps(
            value.get("steps").context("a step() has its steps")?,
        )?)
    } else if let Some(asked) = value.get("if") {
        Kind::If {
            asked: match asked.get("expect") {
                Some(_) => Asked::Expect(asked.clone()),
                None => Asked::Check(Box::new(check(asked)?)),
            },
            then: steps(value.get("steps").unwrap_or(&Value::Array(Vec::new())))?,
            otherwise: steps(value.get("else").unwrap_or(&Value::Array(Vec::new())))?,
        }
    } else if let Some(target) = value.get("each") {
        Kind::Each {
            target: Target::read(target)?,
            keep: text_at(value, "as")?,
            steps: steps(value.get("steps").context("an each has its steps")?)?,
        }
    } else if value.get("let").is_some() {
        Kind::Let {
            name: text_at(value, "let")?,
            said: value["js"].clone(),
        }
    } else if value.get("expect").is_some() {
        Kind::Expect(value.clone())
    } else if value.get("loop").is_some() {
        Kind::Loop {
            name: text_at(value, "loop")?,
            of: value["of"].clone(),
            steps: steps(value.get("steps").context("a loop has its steps")?)?,
        }
    } else if let Some(said) = value.get("measure") {
        Kind::Measure {
            measure: match said.get("rect") {
                Some(target) => Kept::Rect(Box::new(Target::read(target)?)),
                None => Kept::Number(measure(said)?),
            },
            keep: text_at(value, "as")?,
        }
    } else if let Some(said) = value.get("known") {
        Kind::Known {
            said: said.as_str().unwrap_or_default().to_owned(),
            holds: flag("holds"),
        }
    } else if let Some(said) = value.get("fail") {
        Kind::Fail(said.as_str().unwrap_or_default().to_owned())
    } else if let Some(source) = value.get("unported") {
        Kind::Unported {
            source: source.as_str().unwrap_or_default().to_owned(),
            why: value
                .get("why")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    } else {
        bail!("a step the driver doesn't know: {value}");
    };
    Ok(Step {
        kind,
        said: value.clone(),
    })
}

fn target_at(value: &Value, key: &str) -> Result<Target> {
    Target::read(
        value
            .get(key)
            .with_context(|| format!("a step has its {key}"))?,
    )
}

fn action(value: &Value) -> Result<Action> {
    let target = || target_at(value, "target");
    let number = |key: &str| value.get(key).and_then(Value::as_f64);
    let caret = |key: &str| -> Result<Caret> {
        match value.get(key) {
            Some(Value::String(end)) if end == "end" => Ok(Caret::End),
            Some(at) => Ok(Caret::At(
                at.as_u64()
                    .with_context(|| format!("a caret's {key} is a place or end"))?
                    as usize,
            )),
            None => Ok(Caret::End),
        }
    };
    let did = text_at(value, "do")?;
    Ok(match did.as_str() {
        "click" => Action::Click {
            target: target()?,
            count: 1,
        },
        "dblClick" => Action::Click {
            target: target()?,
            count: 2,
        },
        "tripleClick" => Action::Click {
            target: target()?,
            count: 3,
        },
        "hover" => Action::Hover(target()?),
        "unhover" => Action::Unhover(target()?),
        "type" => Action::Type {
            target: target()?,
            text: text_at(value, "text")?,
            skip_click: value.get("skipClick").and_then(Value::as_bool) == Some(true),
            selection: number("initialSelectionStart").map(|start| {
                (
                    start as usize,
                    number("initialSelectionEnd").unwrap_or(start) as usize,
                )
            }),
        },
        "keyboard" => Action::Keyboard(text_at(value, "keys")?),
        "clear" => Action::Clear(target()?),
        "tab" => Action::Tab {
            shift: value.get("shift").and_then(Value::as_bool) == Some(true),
        },
        "paste" => Action::Paste(text_at(value, "text")?),
        "select" | "deselect" => Action::Select {
            options: value
                .get("options")
                .and_then(Value::as_array)
                .context("a select has its options")?
                .iter()
                .map(|option| match option {
                    Value::String(value) => Ok(Choice::Value(value.clone())),
                    target => Ok(Choice::Target(Box::new(Target::read(target)?))),
                })
                .collect::<Result<_>>()?,
        },
        "upload" => Action::Upload {
            target: target()?,
            files: value.get("files").cloned().unwrap_or(Value::Null),
        },
        "focus" => Action::Focus(target()?),
        "blur" => Action::Blur(target()?),
        "fire" => Action::Fire {
            event: text_at(value, "event")?,
            target: target()?,
            init: value.get("init").cloned().unwrap_or(Value::Null),
        },
        "scroll" => Action::Scroll {
            target: target()?,
            top: value.get("top").map(measure).transpose()?,
            left: value.get("left").map(measure).transpose()?,
            into: value.get("into").and_then(Value::as_bool) == Some(true),
            centre: value.get("centre").and_then(Value::as_bool) == Some(true),
        },
        "pointer" => Action::Pointer(
            (value["actions"].as_array())
                .context("a pointer has its actions")?
                .iter()
                .map(|one| {
                    let keys = one["keys"].as_str().unwrap_or_default();
                    Ok(Pointing {
                        target: one.get("target").map(Target::read).transpose()?,
                        coords: one.get("coords").cloned(),
                        down: matches!(keys, "[MouseLeft>]" | "[MouseLeft]"),
                        up: matches!(keys, "[/MouseLeft]" | "[MouseLeft]"),
                    })
                })
                .collect::<Result<_>>()?,
        ),
        "selectWords" => Action::SelectWords(target()?),
        "natural" => Action::Natural {
            target: target()?,
            width: value.get("width").and_then(Value::as_f64),
            height: value.get("height").and_then(Value::as_f64),
        },
        "caret" => Action::Caret {
            target: target()?,
            start: caret("start")?,
            end: caret("end")?,
        },
        "wait" | "frames" => Action::Wait {
            ms: value.get("ms").and_then(Value::as_u64),
            frames: value
                .get("frames")
                .and_then(Value::as_u64)
                .map(|frames| frames as u32),
        },
        "clearCalls" => Action::ClearCalls(Spy::read(value, "spy")?),
        other => bail!("an action the driver doesn't know: {other}"),
    })
}

fn optional_text(value: &Value, key: &str) -> Result<Option<Text>> {
    value
        .get(key)
        .map(|text| Text::read(text, true))
        .transpose()
}

fn check(value: &Value) -> Result<Check> {
    let other = || target_at(value, "other");
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .map(|count| count as usize)
    };
    let what = match text_at(value, "assert")?.as_str() {
        "present" => Assert::Present,
        "absent" => Assert::Absent,
        "visible" => Assert::Visible,
        "focused" => Assert::Focused,
        "disabled" => Assert::Disabled,
        "checked" => Assert::Checked,
        "mixed" => Assert::Mixed,
        "required" => Assert::Required,
        "invalid" => Assert::Invalid,
        "empty" => Assert::Empty,
        "text" => Assert::Text {
            times: value
                .get("times")
                .and_then(Value::as_u64)
                .map(|times| times as usize),
            text: optional_text(value, "text")?,
            equals: value
                .get("equals")
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        "style" => Assert::Style {
            property: text_at(value, "property")?,
            value: text_at(value, "value")?,
            inline: value
                .get("inline")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "attribute" => Assert::Attribute {
            name: text_at(value, "name")?,
            value: optional_text(value, "value")?,
        },
        "value" => Assert::Value(value.get("value").cloned().unwrap_or(Value::Null)),
        "displayValue" => Assert::DisplayValue(
            value
                .get("value")
                .and_then(Value::as_array)
                .context("a displayValue check has its values")?
                .iter()
                .map(|text| Text::read(text, true))
                .collect::<Result<_>>()?,
        ),
        "name" => Assert::Name(optional_text(value, "text")?),
        "description" => Assert::Description(optional_text(value, "text")?),
        "count" => Assert::Count {
            count: count("count"),
            min: count("min"),
            max: count("max"),
        },
        "texts" => Assert::Texts(value.get("texts").cloned().unwrap_or(Value::Null)),
        "focusWithin" => Assert::FocusWithin,
        "same" => Assert::Same(other()?),
        "contains" => Assert::Contains(other()?),
        "role" => Assert::Role(text_at(value, "role")?),
        "before" => Assert::Before(other()?),
        "measure" => Assert::Measure {
            left: measure(value.get("left").context("a measure has its left")?)?,
            is: text_at(value, "is")?,
            right: Box::new(measure(
                value.get("right").context("a measure has its right")?,
            )?),
            digits: value.get("digits").and_then(Value::as_i64).unwrap_or(2) as i32,
        },
        other => bail!("a check the driver doesn't know: {other}"),
    };
    Ok(Check {
        what,
        target: value.get("target").map(Target::read).transpose()?,
        not: value.get("not").and_then(Value::as_bool) == Some(true),
    })
}

pub(super) fn measure(value: &Value) -> Result<Measure> {
    if let Some(said) = value.get("js") {
        return Ok(Measure::Js(said.clone()));
    }
    if let Some(number) = value.as_f64() {
        return Ok(Measure::Number(number));
    }
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    if let Some(op) = text("op") {
        return Ok(Measure::Op {
            op: op.to_owned(),
            of: value
                .get("of")
                .and_then(Value::as_array)
                .context("a worked-out measure has what it is of")?
                .iter()
                .map(measure)
                .collect::<Result<_>>()?,
        });
    }
    if let Some(side) = text("box") {
        return Ok(Measure::Box {
            side: side.to_owned(),
            of: match text("measured") {
                Some(kept) => BoxOf::Kept(kept.to_owned()),
                None => BoxOf::Target(Box::new(target_at(value, "of")?)),
            },
        });
    }
    for kind in ["scroll", "client", "offset"] {
        if let Some(side) = text(kind) {
            return Ok(Measure::Element {
                kind: kind.to_owned(),
                side: side.to_owned(),
                of: Box::new(target_at(value, "of")?),
            });
        }
    }
    match text("measured") {
        Some(kept) => Ok(Measure::Kept(kept.to_owned())),
        None => bail!("a measure the driver doesn't know: {value}"),
    }
}

impl Target {
    pub fn read(value: &Value) -> Result<Target> {
        let exact = value.get("exact").and_then(Value::as_bool) != Some(false);
        let text = |key: &str| -> Result<Option<Text>> {
            value
                .get(key)
                .map(|text| Text::read(text, exact))
                .transpose()
        };
        let flag = |key: &str| value.get(key).and_then(Value::as_bool);
        let by = if let Some(role) = value.get("role").and_then(Value::as_str) {
            By::Role {
                role: role.to_owned(),
                // A role's name and description match as Testing Library's `name` does: the whole of it.
                name: optional_text(value, "name")?,
                description: optional_text(value, "description")?,
                states: RoleStates {
                    level: value.get("level").and_then(Value::as_u64),
                    selected: flag("selected"),
                    checked: flag("checked"),
                    pressed: flag("pressed"),
                    expanded: flag("expanded"),
                    busy: flag("busy"),
                    current: value.get("current").cloned(),
                },
            }
        } else if let Some(found) = text("text")? {
            By::Text(found)
        } else if let Some(found) = text("label")? {
            By::Label(found)
        } else if let Some(found) = text("placeholder")? {
            By::Placeholder(found)
        } else if let Some(found) = text("title")? {
            By::Title(found)
        } else if let Some(found) = text("displayValue")? {
            By::DisplayValue(found)
        } else if let Some(found) = text("altText")? {
            By::AltText(found)
        } else if let Some(id) = value.get("testId").and_then(Value::as_str) {
            By::TestId(id.to_owned())
        } else if let Some(name) = value.get("ref").and_then(Value::as_str) {
            By::Ref(name.to_owned())
        } else if flag("focused") == Some(true) {
            By::Focused
        } else if flag("root") == Some(true) {
            By::Root
        } else if flag("body") == Some(true) {
            By::Body
        } else if let Some(selector) = value.get("selector").and_then(Value::as_str) {
            By::Selector(selector.to_owned())
        } else if let Some(said) = value.get("js") {
            By::Js(said.clone())
        } else if let Some(walk) = value.get("walk").and_then(Value::as_str) {
            By::Walk {
                walk: match walk {
                    "parent" => Walk::Parent,
                    "previous" => Walk::Previous,
                    "next" => Walk::Next,
                    "children" => Walk::Children,
                    other => bail!("no walk of the document is {other}"),
                },
                of: Box::new(target_at(value, "of")?),
            }
        } else if let Some(closest) = value.get("closest") {
            let nearest = match (closest.as_str(), closest["selector"].as_str()) {
                (Some(role), _) => Nearest::Role(role.to_owned()),
                (None, Some(selector)) => Nearest::Selector(selector.to_owned()),
                (None, None) => bail!("closest is a role or a selector: {closest}"),
            };
            By::Closest {
                nearest,
                of: Box::new(target_at(value, "of")?),
            }
        } else {
            bail!("a target that says nothing of how it's found: {value}");
        };
        let scope = match value.get("in") {
            None => Scope::Root,
            Some(Value::String(document)) if document == "document" => Scope::Document,
            Some(within) => Scope::Within(Box::new(Target::read(within)?)),
        };
        let wait = match value.get("wait") {
            Some(Value::Bool(true)) => Some(Duration::from_millis(1000)),
            Some(Value::Number(ms)) => ms.as_u64().map(Duration::from_millis),
            _ => None,
        };
        Ok(Target {
            by,
            scope,
            all: flag("all") == Some(true),
            index: value.get("index").and_then(Value::as_i64),
            wait,
            matching: value
                .get("matching")
                .and_then(Value::as_str)
                .map(str::to_owned),
            ignore: value
                .get("ignore")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    /// A target that stands for none, while another is worked out in its place.
    pub fn nothing() -> Target {
        Target {
            by: By::Given(super::targets::Found::One(None)),
            scope: Scope::Root,
            all: false,
            index: None,
            wait: None,
            matching: None,
            ignore: None,
        }
    }

    /// The targets it is found by: what it is looked for in, and what a walk starts from.
    pub fn inside(&mut self) -> Vec<&mut Target> {
        let mut inside: Vec<&mut Target> = Vec::new();
        if let Scope::Within(within) = &mut self.scope {
            inside.push(within);
        }
        if let By::Closest { of, .. } | By::Walk { of, .. } = &mut self.by {
            inside.push(of);
        }
        inside
    }

    /// The expression it is, where it is one.
    pub fn expression(&self) -> Option<Value> {
        match &self.by {
            By::Js(said) => Some(said.clone()),
            _ => None,
        }
    }

    /// Whether it, or a target it is found by, is an expression to work out.
    pub fn works(&self) -> bool {
        let inside = |target: &Target| target.works();
        matches!(self.by, By::Js(_))
            || matches!(&self.scope, Scope::Within(within) if inside(within))
            || matches!(&self.by, By::Closest { of, .. } | By::Walk { of, .. } if inside(of))
    }

    /// Makes it what its expression came to.
    pub fn found(&mut self, found: super::targets::Found) {
        self.by = By::Given(found);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Action, Assert, By, Kind, Scope, Script, Text};

    #[test]
    fn reads_a_script_of_every_kind_of_step() {
        let script = Script::read(&json!({ "steps": [
            { "find": { "role": "button", "name": "Save", "in": "document", "wait": true }, "as": "save" },
            { "do": "click", "target": { "ref": "save" } },
            { "assert": "text", "target": { "text": "Saved", "exact": false }, "text": { "regexp": "^saved$", "flags": "i" } },
            { "called": "onSave", "with": ["draft"], "last": true },
            { "waitFor": [{ "assert": "absent", "target": { "role": "dialog", "in": "document" } }], "timeout": 2000 },
            { "if": { "assert": "present", "target": { "text": "More" } }, "steps": [], "else": [{ "fail": "none" }] },
            { "measure": { "rect": { "role": "list" } }, "as": "from" },
            { "unported": "canvas.querySelector('svg')", "why": "a walk of the DOM by CSS" }
        ] }))
        .unwrap();
        assert_eq!(script.steps.len(), 8);
        let Kind::Find { target, keep, .. } = &script.steps[0].kind else {
            panic!("a find");
        };
        assert_eq!(keep.as_deref(), Some("save"));
        assert!(matches!(target.scope, Scope::Document));
        assert!(target.wait.is_some());
        assert!(matches!(&target.by, By::Role { role, .. } if role == "button"));
        let Kind::Assert(check) = &script.steps[2].kind else {
            panic!("a check");
        };
        let Assert::Text {
            text: Some(text), ..
        } = &check.what
        else {
            panic!("a text check");
        };
        assert!(text.matches("Saved"));
        assert!(matches!(
            &check.target.as_ref().unwrap().by,
            By::Text(Text::Loose(_))
        ));
        assert!(matches!(script.steps[4].kind, Kind::WaitFor { .. }));
        assert!(matches!(script.steps[7].kind, Kind::Unported { .. }));
    }

    #[test]
    fn reads_how_a_mock_is_reached() {
        let script = Script::read(&json!({ "steps": [
            { "do": "clearCalls", "spy": "opened", "local": true, "prop": "onOpen" },
            { "called": "opened", "local": true, "prop": "onOpen", "with": ["t414"] },
            { "called": "needs.1.onOpen", "local": true, "times": 1 },
            { "called": "run.props.onRun", "times": 0 }
        ] }))
        .unwrap();
        let Kind::Do(Action::ClearCalls(spy)) = &script.steps[0].kind else {
            panic!("a mock's calls forgotten");
        };
        assert!(spy.local && spy.prop.as_deref() == Some("onOpen"));
        let spies: Vec<_> = script.steps[1..]
            .iter()
            .map(|step| match &step.kind {
                Kind::Called(called) => (
                    called.spy.path.as_str(),
                    called.spy.local,
                    called.spy.prop.as_deref(),
                ),
                _ => panic!("a called step"),
            })
            .collect();
        assert_eq!(
            spies,
            [
                ("opened", true, Some("onOpen")),
                ("needs.1.onOpen", true, None),
                ("run.props.onRun", false, None)
            ]
        );
    }

    #[test]
    fn reads_what_closest_looks_for() {
        let script = Script::read(&json!({ "steps": [
            { "find": { "closest": "paragraph", "of": { "text": "Started by" } }, "as": "line" },
            { "find": { "closest": { "selector": "[data-status]" }, "of": { "text": "Finished" } }, "as": "chip", "optional": true }
        ] }))
        .unwrap();
        let selectors: Vec<String> = script
            .steps
            .iter()
            .map(|step| match &step.kind {
                Kind::Find { target, .. } => match &target.by {
                    By::Closest { nearest, .. } => nearest.selector(),
                    _ => panic!("a closest"),
                },
                _ => panic!("a find"),
            })
            .collect();
        assert_eq!(selectors, ["p, [role=\"paragraph\"]", "[data-status]"]);
    }

    #[test]
    fn matches_text_as_testing_library_does() {
        assert!(Text::Exact("Save changes".into()).matches("  Save\n changes "));
        assert!(!Text::Exact("Save".into()).matches("Save changes"));
        assert!(Text::Loose("save".into()).matches("Save changes"));
        assert!(
            Text::Pattern(super::pattern_of("^Connect ", "i").unwrap()).matches("connect GitHub")
        );
        assert!(Text::Exact("done".into()).found_in("Implement done"));
        // A name drawn in capitals by `text-transform` is the words the DOM has.
        assert!(Text::Exact("Running".into()).names("RUNNING"));
        assert!(!Text::Exact("Running".into()).names("Running now"));
        assert!(!Text::Exact("Running".into()).names("running"));
        // A hidden block after the words: Chromium's name has a space before its comma.
        assert!(Text::Exact("Artifacts, new to you".into()).names("Artifacts , new to you"));
        assert!(!Text::Exact("Artifacts, new".into()).names("Artifacts new"));
    }
}
