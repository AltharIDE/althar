//! The kit's CSS modules, as `apps/native/scripts/css.ts` compiles them (`compiled.txt`, whose head says what a
//! record is), read a sheet at a time, the first time a component asks for its own ([`Module`], [`sheet`]).
//!
//! A sheet keeps its rules in the order the module writes them, each with its selector read ([`super::select`]) and
//! the conditions it stands under (`@media`, `@container`, `@starting-style`), and finds the rules that could match
//! an element by the element's classes: a rule whose last compound names a class of the module is found by that
//! class, and the rest ([`Sheet::loose`]: `.notice > *`, `.list :is(a, b)`) are tried on every element under one
//! that has a class of the module.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Mutex, OnceLock},
};

use super::select::{self, Compound, Selector, Test};

/// The modules of `packages/ui/src` and `styles/base.css`.
const COMPILED: &str = include_str!("compiled.txt");

/// base.css, whose rules reach every element of the kit.
pub const BASE: &str = "styles/base.css";

/// A declaration, as the module writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: &'static str,
    pub value: &'static str,
    pub important: bool,
}

/// One selector of a rule, with the rule's declarations.
#[derive(Debug)]
pub struct Rule {
    pub selector: Selector,
    /// The conditions it stands under, by their place in [`Sheet::conditions`].
    pub conditions: Vec<u16>,
    /// Its declarations, in [`Sheet::declarations`].
    pub declarations: Range<u32>,
    /// The rule's place in the module: a selector list's rules share one.
    pub order: u32,
    /// Whether it says what of its element eases.
    pub eases: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmp {
    Less,
    AtMost,
    More,
    AtLeast,
}

/// One term of a media or container query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Term {
    Width(Cmp, f32),
    Height(Cmp, f32),
    /// `prefers-reduced-motion`: `reduce`, or `no-preference`.
    ReducedMotion(bool),
    /// `hover: hover`, or `none`.
    Hover(bool),
    /// `pointer: fine`, or `coarse`.
    FinePointer(bool),
    /// `prefers-color-scheme: dark`, or `light`.
    Dark(bool),
    /// What the native app never is: `forced-colors: active`, `prefers-contrast: more`.
    Never,
}

/// What a rule stands under.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    Media(Vec<Term>),
    /// `@container`, of the nearest container (of that name, where it gives one).
    Container(Option<&'static str>, Vec<Term>),
    /// `@starting-style`: what an element transitions from as it first appears.
    Starting,
}

/// One frame of a `@keyframes`.
#[derive(Debug)]
pub struct Frame {
    /// Where it is, 0 to 1; a frame written for several offsets is one for each.
    pub offset: f32,
    pub declarations: Range<u32>,
}

#[derive(Debug)]
pub struct Keyframes {
    pub name: &'static str,
    pub conditions: Vec<u16>,
    /// In the order of their offsets.
    pub frames: Vec<Frame>,
}

/// A CSS module.
#[derive(Debug)]
pub struct Sheet {
    /// Its number among the sheets read, which a class is kept with.
    pub id: u16,
    /// Its path under `packages/ui/src`.
    pub path: &'static str,
    /// Where it stands in the cascade: the order the bundle loads the web kit's CSS in, base.css first, a module
    /// before the modules of those that import its component or compose its classes (`scripts/css.ts` works it out
    /// from the imports). A sheet written without one (a story's own) stands after the kit's.
    pub rank: u32,
    pub rules: Vec<Rule>,
    pub declarations: Vec<Declaration>,
    pub conditions: Vec<Condition>,
    pub keyframes: Vec<Keyframes>,
    /// `composes`: a class, and the sheet and class an element given it has too.
    pub composes: Vec<(&'static str, &'static str, &'static str)>,
    /// Rules by a class of their last compound.
    by_class: HashMap<&'static str, Vec<u32>>,
    /// The states a selector asks of an element of a class for another's look (`.head:hover .collapse`).
    held: HashMap<&'static str, u16>,
    /// Rules whose last compound names no class of the module.
    pub loose: Vec<u32>,
    /// What it couldn't read, and why: a selector, a condition.
    pub unread: Vec<String>,
}

impl Sheet {
    /// The rules whose last compound names `class`.
    pub fn rules_of(&self, class: &str) -> &[u32] {
        self.by_class.get(class).map_or(&[], Vec::as_slice)
    }

    /// The states an element of `class` may be asked by what it holds or stands before.
    pub fn asked_for_others(&self, class: &str) -> u16 {
        self.held.get(class).copied().unwrap_or(0)
    }

    pub fn declarations_of(&self, range: &Range<u32>) -> &[Declaration] {
        &self.declarations[range.start as usize..range.end as usize]
    }

    /// The last `@keyframes` of that name that `holds`. A value's words are read in lower case, and so
    /// the name an `animation` gives is, while the rule's is as the module has it (`eventIn`).
    pub fn keyframes(&self, name: &str, holds: impl Fn(&[u16]) -> bool) -> Option<&Keyframes> {
        self.keyframes.iter().rev().find(|keyframes| {
            keyframes.name.eq_ignore_ascii_case(name) && holds(&keyframes.conditions)
        })
    }

    /// Whether the module has a class `name`.
    pub fn has_class(&self, name: &str) -> bool {
        self.by_class.contains_key(name) || self.composes.iter().any(|(class, ..)| *class == name)
    }

    fn read(id: u16, path: &'static str, rank: u32, lines: &'static str) -> Sheet {
        let mut sheet = Sheet {
            id,
            path,
            rank,
            rules: Vec::new(),
            declarations: Vec::new(),
            conditions: Vec::new(),
            keyframes: Vec::new(),
            composes: Vec::new(),
            by_class: HashMap::new(),
            held: HashMap::new(),
            loose: Vec::new(),
            unread: Vec::new(),
        };
        // What the declarations being read belong to: the rules of a selector list, or a keyframe's offsets.
        enum Open {
            Nothing,
            Rules(usize),
            Frames(usize),
        }
        let mut open = Open::Nothing;
        let mut order = 0;
        let under = |text: &str| -> Vec<u16> {
            match text {
                "-" => Vec::new(),
                text => text
                    .split(',')
                    .filter_map(|number| number.parse::<u16>().ok())
                    .map(|number| number - 1)
                    .collect(),
            }
        };
        let mut lines = lines.lines().peekable();
        while let Some(line) = lines.next() {
            let (kind, rest) = line.split_at(1);
            let rest = rest.trim_start();
            match kind {
                "Q" => {
                    let (_, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    match condition(text) {
                        Some(condition) => sheet.conditions.push(condition),
                        None => {
                            sheet.unread.push(format!("condition: {text}"));
                            sheet.conditions.push(Condition::Media(vec![Term::Never]));
                        }
                    }
                }
                "X" => {
                    if let Some((class, target)) = rest.split_once(' ')
                        && let Some((path, name)) = target.split_once('#')
                    {
                        sheet.composes.push((class, path, name));
                    }
                }
                "R" => {
                    let (conditions, selector) = rest.split_once(' ').unwrap_or((rest, ""));
                    if !matches!(open, Open::Rules(_)) {
                        order += 1;
                        open = Open::Rules(sheet.rules.len());
                    }
                    let start = sheet.declarations.len() as u32;
                    match select::parse(selector) {
                        Ok(selector) => sheet.rules.push(Rule {
                            selector,
                            conditions: under(conditions),
                            declarations: start..start,
                            order,
                            eases: false,
                        }),
                        Err(unread) => sheet.unread.push(format!("selector: {unread}")),
                    }
                }
                "K" => {
                    let (conditions, name) = rest.split_once(' ').unwrap_or((rest, ""));
                    sheet.keyframes.push(Keyframes {
                        name,
                        conditions: under(conditions),
                        frames: Vec::new(),
                    });
                    open = Open::Nothing;
                }
                "F" => {
                    let start = sheet.declarations.len() as u32;
                    let Some(keyframes) = sheet.keyframes.last_mut() else {
                        continue;
                    };
                    open = Open::Frames(keyframes.frames.len());
                    for offset in rest
                        .split(' ')
                        .filter_map(|offset| offset.parse::<f32>().ok())
                    {
                        keyframes.frames.push(Frame {
                            offset: offset / 100.,
                            declarations: start..start,
                        });
                    }
                }
                "D" => {
                    let (name, value) = rest.split_once(' ').unwrap_or((rest, ""));
                    let (name, important) = match name.strip_prefix('!') {
                        Some(name) => (name, true),
                        None => (name, false),
                    };
                    sheet.declarations.push(Declaration {
                        name,
                        value,
                        important,
                    });
                    let end = sheet.declarations.len() as u32;
                    match open {
                        Open::Rules(from) => {
                            for rule in &mut sheet.rules[from..] {
                                rule.declarations.end = end;
                            }
                        }
                        Open::Frames(from) => {
                            if let Some(keyframes) = sheet.keyframes.last_mut() {
                                for frame in &mut keyframes.frames[from..] {
                                    frame.declarations.end = end;
                                }
                            }
                        }
                        Open::Nothing => {}
                    }
                    // The declarations done, what follows is another rule, even with the same letter.
                    if lines.peek().is_some_and(|next| !next.starts_with('D')) {
                        open = Open::Nothing;
                    }
                }
                // `P`, an `@property`: its syntax is the engine's to know where it animates one.
                _ => {}
            }
        }
        for keyframes in &mut sheet.keyframes {
            keyframes
                .frames
                .sort_by(|a, b| a.offset.total_cmp(&b.offset));
        }
        for (at, rule) in sheet.rules.iter().enumerate() {
            let last = rule.selector.parts.last();
            let class = last.and_then(|compound| {
                compound.tests.iter().find_map(|test| match test {
                    Test::Class(name) => Some(*name),
                    _ => None,
                })
            });
            match class {
                Some(class) => sheet.by_class.entry(class).or_default().push(at as u32),
                None => sheet.loose.push(at as u32),
            }
        }
        // A class a selector only names further left (`.on .mark`) is still a class of the module.
        let mut named = Vec::new();
        for rule in &sheet.rules {
            classes_of(&rule.selector, &mut named);
            let last = rule.selector.parts.len().saturating_sub(1);
            for compound in &rule.selector.parts[..last] {
                let states = states_of(compound);
                if states == 0 {
                    continue;
                }
                let mut classes = Vec::new();
                classes_in(compound, &mut classes);
                for class in classes {
                    *sheet.held.entry(class).or_default() |= states;
                }
            }
        }
        for class in named {
            sheet.by_class.entry(class).or_default();
        }
        for rule in &mut sheet.rules {
            let (start, end) = (rule.declarations.start, rule.declarations.end);
            rule.eases = (sheet.declarations[start as usize..end as usize].iter())
                .any(|one| one.name == "transition" && one.value != "none");
        }
        sheet
    }
}

/// Every class of the module a selector names, wherever in it.
fn classes_of(selector: &Selector, found: &mut Vec<&'static str>) {
    for compound in &selector.parts {
        classes_in(compound, found);
    }
}

fn classes_in(compound: &Compound, found: &mut Vec<&'static str>) {
    for test in &compound.tests {
        match test {
            Test::Class(name) => found.push(name),
            Test::Is(list, _) | Test::Not(list) => {
                list.iter().for_each(|selector| classes_of(selector, found))
            }
            Test::Has(list) => list
                .iter()
                .for_each(|(_, selector)| classes_of(selector, found)),
            _ => {}
        }
    }
}

/// The states `compound` asks of its element. What `:has()` asks, it asks of others.
fn states_of(compound: &Compound) -> u16 {
    (compound.tests.iter()).fold(0, |states, test| {
        states
            | match test {
                Test::State(state) => *state as u16,
                Test::Is(list, _) | Test::Not(list) => (list.iter())
                    .filter_map(|selector| selector.parts.last())
                    .fold(0, |states, compound| states | states_of(compound)),
                _ => 0,
            }
    })
}

fn condition(text: &'static str) -> Option<Condition> {
    let terms = |text: &str| -> Option<Vec<Term>> {
        text.split(' ')
            .filter(|term| !term.is_empty())
            .map(|term| {
                for (sign, cmp) in [
                    ("<=", Cmp::AtMost),
                    (">=", Cmp::AtLeast),
                    ("<", Cmp::Less),
                    (">", Cmp::More),
                ] {
                    if let Some((feature, value)) = term.split_once(sign) {
                        let value = value.parse().ok()?;
                        return match feature {
                            "width" => Some(Term::Width(cmp, value)),
                            "height" => Some(Term::Height(cmp, value)),
                            _ => None,
                        };
                    }
                }
                Some(match term.split_once('=')? {
                    ("reduced-motion", value) => Term::ReducedMotion(value == "reduce"),
                    ("hover", value) => Term::Hover(value == "hover"),
                    ("pointer", value) => Term::FinePointer(value == "fine"),
                    ("scheme", value) => Term::Dark(value == "dark"),
                    ("forced-colors" | "prefers-contrast", _) => Term::Never,
                    _ => return None,
                })
            })
            .collect()
    };
    let (kind, rest) = text.split_once(' ').unwrap_or((text, ""));
    Some(match kind {
        "media" => Condition::Media(terms(rest)?),
        "container" => {
            let (name, rest) = rest.split_once(' ')?;
            Condition::Container((name != "-").then_some(name), terms(rest)?)
        }
        "starting" => Condition::Starting,
        _ => return None,
    })
}

struct Entry {
    path: &'static str,
    rank: u32,
    lines: &'static str,
    sheet: OnceLock<Sheet>,
}

#[derive(Default)]
struct Registry {
    entries: Vec<&'static Entry>,
    by_path: HashMap<&'static str, u16>,
}

impl Registry {
    /// Adds every sheet of a compiled file, unread.
    fn add(&mut self, compiled: &'static str) {
        let mut rest = compiled;
        // Each sheet runs from its `S` line to the next.
        while let Some(start) = find_sheet(rest) {
            let from = &rest[start..];
            let (head, body) = from.split_once('\n').unwrap_or((from, ""));
            let end = find_sheet(body).unwrap_or(body.len());
            // `S <path> <rank>`; a sheet with no rank stands after every one that has.
            let head = head[2..].trim();
            let (path, rank) = match head.rsplit_once(' ') {
                Some((path, rank)) => (path, rank.parse().unwrap_or(u32::MAX)),
                None => (head, u32::MAX),
            };
            if !self.by_path.contains_key(path) {
                self.by_path.insert(path, self.entries.len() as u16);
                self.entries.push(Box::leak(Box::new(Entry {
                    path,
                    rank,
                    lines: &body[..end],
                    sheet: OnceLock::new(),
                })));
            }
            rest = &body[end..];
        }
    }
}

/// Where the next line that starts a sheet is.
fn find_sheet(text: &str) -> Option<usize> {
    if text.starts_with("S ") {
        return Some(0);
    }
    text.find("\nS ").map(|at| at + 1)
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = Registry::default();
        registry.add(COMPILED);
        Mutex::new(registry)
    })
}

/// Adds the sheets of another compiled file: the gallery's, of the stories' own modules.
pub fn register(compiled: &'static str) {
    registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .add(compiled);
}

fn entry(find: impl FnOnce(&Registry) -> Option<u16>) -> Option<(u16, &'static Entry)> {
    let registry = registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let id = find(&registry)?;
    Some((id, *registry.entries.get(id as usize)?))
}

fn read((id, entry): (u16, &'static Entry)) -> &'static Sheet {
    entry
        .sheet
        .get_or_init(|| Sheet::read(id, entry.path, entry.rank, entry.lines))
}

/// The sheet of the module at `path` under `packages/ui/src`, where it is compiled.
pub fn sheet(path: &str) -> Option<&'static Sheet> {
    entry(|registry| registry.by_path.get(path).copied()).map(read)
}

/// The sheet numbered `id`.
pub fn by_id(id: u16) -> Option<&'static Sheet> {
    entry(|_| Some(id)).map(read)
}

/// How many sheets are compiled: another is registered as the count changes.
pub fn count() -> usize {
    (registry().lock())
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entries
        .len()
}

/// What every sheet's `@container` asks, each once, whether or not the sheet is read yet.
pub fn container_queries() -> Vec<(Option<&'static str>, Term)> {
    let registry = (registry().lock()).unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut all = Vec::new();
    for line in registry
        .entries
        .iter()
        .flat_map(|entry| entry.lines.lines())
    {
        let Some((_, text)) = (line.strip_prefix("Q ")).and_then(|line| line.split_once(' '))
        else {
            continue;
        };
        if let Some(Condition::Container(name, terms)) = condition(text) {
            for term in terms {
                if !all.contains(&(name, term)) {
                    all.push((name, term));
                }
            }
        }
    }
    all
}

/// The paths of every sheet compiled.
pub fn paths() -> Vec<&'static str> {
    registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entries
        .iter()
        .map(|entry| entry.path)
        .collect()
}

/// A component's CSS module, named once where the component is written:
/// `static STYLES: Module = Module::new("primitives/Notice/Notice.module.css");`
pub struct Module {
    path: &'static str,
    sheet: OnceLock<&'static Sheet>,
}

impl Module {
    pub const fn new(path: &'static str) -> Module {
        Module {
            path,
            sheet: OnceLock::new(),
        }
    }

    /// Its sheet. Panics where no such module is compiled: the path is wrong, or `bun run css` wasn't run.
    pub fn sheet(&self) -> &'static Sheet {
        self.sheet.get_or_init(|| {
            sheet(self.path).unwrap_or_else(|| {
                panic!(
                    "no CSS module {} in the compiled sheets (apps/native/scripts/css.ts)",
                    self.path
                )
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read as a value's word is, in lower case, a name in camel case still finds its keyframes.
    #[test]
    fn keyframes_are_found_whatever_case_their_name_is_in() {
        let picture = sheet("screens/ComingNext/RoadmapPicture.module.css").expect("its module");
        let named = |name| picture.keyframes(name, |_| true).map(|found| found.name);
        assert_eq!(named("eventin"), Some("eventIn"));
        assert_eq!(named("join"), Some("join"));
        assert_eq!(named("nothing"), None);
    }

    #[test]
    fn reads_a_module_as_it_is_written() {
        let notice = sheet("primitives/Notice/Notice.module.css").expect("Notice's module");
        assert_eq!(notice.rules.len(), 5);
        let [rule] = notice.rules_of("notice") else {
            panic!("one rule for .notice");
        };
        let rule = &notice.rules[*rule as usize];
        let declarations = notice.declarations_of(&rule.declarations);
        assert_eq!(
            declarations[0],
            Declaration {
                name: "--mark",
                value: "14px",
                important: false
            }
        );
        assert!(
            declarations
                .iter()
                .any(|declaration| declaration.name == "box-shadow"
                    && declaration.value == "inset 0 0 0 1px var(--line-2)")
        );
        assert!(notice.has_class("title") && !notice.has_class("button"));
    }

    #[test]
    fn reads_conditions_lists_and_keyframes() {
        let base = sheet(BASE).expect("base.css");
        assert!(base.unread.is_empty(), "{:?}", base.unread);
        let reduced = base
            .conditions
            .iter()
            .position(|condition| *condition == Condition::Media(vec![Term::ReducedMotion(true)]))
            .expect("the reduced-motion block") as u16;
        // `.ch-root *, .ch-root *::before, .ch-root *::after`: three rules of one order, the same declarations.
        let stilled: Vec<&Rule> = base
            .rules
            .iter()
            .filter(|rule| rule.conditions == [reduced])
            .filter(|rule| {
                base.declarations_of(&rule.declarations)
                    .iter()
                    .any(|declaration| {
                        declaration.name == "transition-duration" && declaration.important
                    })
            })
            .collect();
        assert_eq!(stilled.len(), 3);
        assert!(stilled.iter().all(|rule| rule.order == stilled[0].order));
        assert_eq!(stilled[1].selector.pseudo, Some("before"));

        let spinner = sheet("primitives/Spinner/Spinner.module.css").expect("Spinner's module");
        let spin = spinner.keyframes.first().expect("the spinner's keyframes");
        assert!(!spin.frames.is_empty());
        assert!(
            spin.frames
                .iter()
                .all(|frame| !spinner.declarations_of(&frame.declarations).is_empty())
        );
    }

    /// Every sheet the compiler wrote is read whole: each selector, each condition.
    #[test]
    fn reads_every_compiled_sheet() {
        let mut unread = Vec::new();
        let mut rules = 0;
        for path in paths() {
            let sheet = sheet(path).expect(path);
            rules += sheet.rules.len();
            unread.extend(sheet.unread.iter().map(|what| format!("{path}: {what}")));
        }
        assert!(rules > 8000, "{rules} rules");
        assert!(
            unread.is_empty(),
            "{} unread:\n{}",
            unread.len(),
            unread.join("\n")
        );
    }
}
