//! An element's style, as a browser's cascade comes to it: the rules of the modules that reach the element whose
//! selectors match it and whose conditions hold, by specificity, then by where their module stands, then in the order
//! they are written; `!important` over the rest; the element's inline style between the two.
//!
//! Where a module stands is the order the bundle loads the web kit's CSS in ([`Sheet::rank`]): base.css first, then
//! a component's own module before the module of a component that imports it, so a class a consumer puts on a part
//! (`<Button className={styles.action}>`) wins a tie with the part's own, wherever the two stand in the tree.
//!
//! Custom properties are inherited as CSS inherits them ([`Vars`]): a value is worked out where it is declared, with
//! the properties in reach there (a token of the theme's too, which a property of its name set further down doesn't
//! change), and read below through `var()`, before the theme's tokens. One set to `initial`, in a cycle, or with a
//! `var()` of nothing and no fallback is guaranteed-invalid: a `var()` of it takes its fallback, and a property
//! whose `var()` can't be worked out is as if `unset`.
//!
//! What a set of rules comes to is kept ([`resolve`] finds it by the rules, the inline style, the custom properties
//! above and the theme), so an element whose state hasn't changed costs its selectors and one lookup a frame.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use althar_tokens as tokens;

use super::{
    Css, Reading,
    lately::Lately,
    select::Of,
    sheet::{self, Cmp, Condition, Declaration, Sheet, Term},
    tree::{GLOBAL, Tree},
    value::{CONTAINER, CURRENT, INVALID, TOKEN, by_viewport, viewport_read, written},
};

/// What the window is, as `@media` asks.
#[derive(Clone, Copy, Debug)]
pub struct Media {
    pub theme: &'static tokens::Theme,
    /// Whether it is the dark one, whatever is set again in it.
    pub dark: bool,
    /// The window's size, in px.
    pub viewport: (f32, f32),
    /// `prefers-reduced-motion: reduce`.
    pub reduced_motion: bool,
    /// `hover: hover`: the pointer can hover.
    pub hover: bool,
    /// `pointer: fine`.
    pub fine_pointer: bool,
}

impl Media {
    /// A desktop's: a mouse, all the motion.
    pub fn desktop(theme: &'static tokens::Theme, viewport: (f32, f32)) -> Media {
        Media {
            theme,
            dark: std::ptr::eq(theme, tokens::Theme::dark()),
            viewport,
            reduced_motion: false,
            hover: true,
            fine_pointer: true,
        }
    }
}

/// The custom properties in reach of an element: its own and those set above it, the nearest first.
#[derive(Clone, Default)]
pub struct Vars(Option<Rc<Var>>);

struct Var {
    name: Rc<str>,
    value: Rc<str>,
    /// Of this property and every one above it.
    hash: u64,
    above: Option<Rc<Var>>,
}

impl Vars {
    /// The value of `name` in reach; `None` where nothing sets it, or it is guaranteed-invalid.
    pub fn get(&self, name: &str) -> Option<Rc<str>> {
        self.read(name).filter(|value| &**value != INVALID)
    }

    /// The value of `name` as `var()` reads it: [`INVALID`] where it is guaranteed-invalid.
    pub fn read(&self, name: &str) -> Option<Rc<str>> {
        let mut at = &self.0;
        while let Some(var) = at {
            if &*var.name == name {
                return Some(var.value.clone());
            }
            at = &var.above;
        }
        None
    }

    /// `name` guaranteed-invalid from here down: what a `var()` of it reads is its fallback.
    #[must_use]
    pub fn invalid(&self, name: Rc<str>) -> Vars {
        self.with(name, INVALID.into())
    }

    #[must_use]
    pub fn with(&self, name: Rc<str>, value: Rc<str>) -> Vars {
        let mut hasher = DefaultHasher::new();
        (self.hash(), &*name, &*value).hash(&mut hasher);
        Vars(Some(Rc::new(Var {
            name,
            value,
            hash: hasher.finish(),
            above: self.0.clone(),
        })))
    }

    /// The same for the same properties set in the same order.
    pub fn hash(&self) -> u64 {
        self.0.as_ref().map_or(0, |var| var.hash)
    }
}

/// A rule that applies to an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub sheet: u16,
    pub rule: u32,
}

fn compare(cmp: Cmp, value: f32, to: f32) -> bool {
    match cmp {
        Cmp::Less => value < to,
        Cmp::AtMost => value <= to,
        Cmp::More => value > to,
        Cmp::AtLeast => value >= to,
    }
}

type Classes = Vec<(u16, &'static str)>;

thread_local! {
    /// What the `@container`s of what is in a container have asked of it, by the container's classes.
    static ASKED: RefCell<HashMap<Classes, Vec<Term>>> = RefCell::default();
    /// The containers, by their classes, whose size itself something in them has read (`cqw`).
    static MEASURED: RefCell<HashSet<Classes>> = RefCell::default();
}

/// What the size of a container of the `classes` is to what is in it, for a part there to be told it changed: what each
/// query asked in one of its classes answers, and the size itself only where something in one reads it. One a few pixels
/// wider is mostly the same to all it holds, and one past a width that another screen's queries go by is too.
pub fn as_container(classes: &[(u16, &'static str)], size: (f32, f32), hasher: &mut impl Hasher) {
    ASKED.with_borrow(|all| {
        for term in all.get(classes).into_iter().flatten() {
            match *term {
                Term::Width(cmp, to) => compare(cmp, size.0, to).hash(hasher),
                Term::Height(cmp, to) => compare(cmp, size.1, to).hash(hasher),
                _ => {}
            }
        }
    });
    if MEASURED.with_borrow(|all| all.contains(classes)) {
        size_key(size).hash(hasher);
    }
}

/// Says that `terms` are asked of a container of the `classes`.
fn asks(classes: &[(u16, &'static str)], terms: &[Term]) {
    ASKED.with_borrow_mut(|all| {
        let had = all.get(classes);
        if had.is_some_and(|had| terms.iter().all(|term| had.contains(term))) {
            return;
        }
        let had = all.entry(classes.to_vec()).or_default();
        for term in terms {
            if !had.contains(term) {
                had.push(*term);
            }
        }
    });
}

/// Says that the size itself of a container of the `classes` is read, not only what its queries answer.
pub fn reads_size(classes: &[(u16, &'static str)]) {
    MEASURED.with_borrow_mut(|all| {
        if !all.contains(classes) {
            all.insert(classes.to_vec());
        }
    });
}

fn holds(
    sheet: &Sheet,
    conditions: &[u16],
    tree: &Tree,
    node: u32,
    media: &Media,
    starting: bool,
) -> bool {
    let term = |term: &Term, size: &dyn Fn() -> (f32, f32)| match *term {
        Term::Width(cmp, to) => compare(cmp, size().0, to),
        Term::Height(cmp, to) => compare(cmp, size().1, to),
        Term::ReducedMotion(reduce) => media.reduced_motion == reduce,
        Term::Hover(hover) => media.hover == hover,
        Term::FinePointer(fine) => media.fine_pointer == fine,
        Term::Dark(dark) => media.dark == dark,
        Term::Never => false,
    };
    conditions
        .iter()
        .all(|condition| match &sheet.conditions[*condition as usize] {
            Condition::Media(terms) => {
                (terms.iter()).all(|own| term(own, &|| viewport_read(media.viewport)))
            }
            Condition::Starting => starting,
            Condition::Container(name, terms) => {
                // The nearest container above it, of that name where the query gives one; none, and it doesn't hold.
                let mut above = tree.node(node).parent;
                while let Some(parent) = above {
                    let parent = tree.node(parent);
                    if let Some((own, size)) = &parent.container
                        && name.is_none_or(|name| own.as_deref() == Some(name))
                    {
                        asks(&parent.classes, terms);
                        return terms.iter().all(|own| term(own, &|| size.get()));
                    }
                    above = parent.parent;
                }
                false
            }
        })
}

/// The rules that apply to `node` (to its pseudo-element, where `pseudo` names one), the weakest first; then those of
/// its classes that say what eases, and would apply in another state or place.
/// `starting` is whether `@starting-style` holds: the element is being shown for the first time.
pub fn cascade(
    tree: &Tree,
    node: u32,
    pseudo: Option<&str>,
    media: &Media,
    starting: bool,
) -> (Vec<Applied>, Vec<Applied>) {
    let own = tree.node(node);
    let mut awaited: Vec<Applied> = Vec::new();
    let mut found: Vec<(u32, (u32, u16), u32, Applied)> = Vec::new();
    let mut try_rules = |sheet: &'static Sheet, rules: &[u32]| {
        // Where the module stands: the order the bundle loads it in, the same wherever it is in the tree.
        let rank = (sheet.rank, sheet.id);
        for index in rules {
            let rule = &sheet.rules[*index as usize];
            if rule.selector.pseudo != pseudo
                || !holds(sheet, &rule.conditions, tree, node, media, starting)
            {
                continue;
            }
            if !rule.selector.matches(tree.at(node), Of(sheet.id)) {
                if rule.eases {
                    awaited.push(Applied {
                        sheet: sheet.id,
                        rule: *index,
                    });
                }
                continue;
            }
            found.push((
                rule.selector.specificity,
                rank,
                rule.order,
                Applied {
                    sheet: sheet.id,
                    rule: *index,
                },
            ));
        }
    };
    for id in &own.scope {
        let Some(sheet) = sheet::by_id(*id) else {
            continue;
        };
        try_rules(sheet, &sheet.loose);
        for (of, class) in &own.classes {
            if of == id {
                try_rules(sheet, sheet.rules_of(class));
            }
        }
    }
    found.sort_by_key(|(specificity, rank, order, _)| (*specificity, *rank, *order));
    // A selector list two of whose selectors match is one rule.
    found.dedup_by_key(|(_, _, order, applied)| (applied.sheet, *order));
    let found = found.into_iter().map(|(.., applied)| applied).collect();
    (found, awaited)
}

type Key = Box<[u64]>;

/// A style kept, or that it goes by a size, which it is then kept by as well.
#[derive(Clone)]
enum Kept {
    Style(Rc<Css>, Vars),
    By(Sizes),
}

/// The sizes a style goes by: its container's (`cqw`), and the window's (`vw`).
#[derive(Clone, Copy)]
struct Sizes {
    container: bool,
    viewport: bool,
}

/// A size exactly, for a key.
fn size_key((across, down): (f32, f32)) -> u64 {
    u64::from(across.to_bits()) << 32 | u64::from(down.to_bits())
}

thread_local! {
    static STYLES: RefCell<Lately<Key, Kept>> = RefCell::new(Lately::new(KEPT));
}

/// The size of the container `node` is in (its pseudo-element is in `node` itself), as [`CONTAINER`] says it: the
/// width of the nearest container above it, and the height of the nearest that is one down the page too, each
/// the viewport's where there is none. A part drawn inside another's foreign element finds the other's.
fn container_size(tree: &Tree, node: u32, pseudo: bool, media: &Media) -> (f32, f32) {
    let (mut across, mut down) = (None, None);
    let mut above = match pseudo {
        true => Some(node),
        false => tree.node(node).parent,
    };
    while let Some(at) = above {
        let at = tree.node(at);
        if let Some((_, size)) = &at.container {
            let (width, height) = size.get();
            if across.is_none() || (at.container_block && down.is_none()) {
                reads_size(&at.classes);
            }
            across = across.or(Some(width));
            if at.container_block {
                down = down.or(Some(height));
            }
        }
        if across.is_some() && down.is_some() {
            break;
        }
        above = at.parent;
    }
    (
        across.unwrap_or_else(|| viewport_read(media.viewport).0),
        down.unwrap_or_else(|| viewport_read(media.viewport).1),
    )
}

/// How many styles are kept, at some 2 KB each: more than a window of the app shows, and what the screens left lately use.
const KEPT: usize = 4096;

/// `node`'s style (its pseudo-element's, where `pseudo` names one), with the custom properties above it in `above`;
/// and the custom properties in its reach, for what is under it.
pub fn resolve(
    tree: &Tree,
    node: u32,
    pseudo: Option<&str>,
    above: &Vars,
    media: &Media,
    starting: bool,
) -> (Rc<Css>, Vars) {
    let (applied, awaited) = cascade(tree, node, pseudo, media, starting);
    let inline: &[_] = match pseudo {
        Some(_) => &[],
        None => &tree.node(node).inline,
    };
    let agent = match pseudo {
        Some(_) => &[][..],
        None => agent(tree, node, media),
    };
    // The colour it inherits: its parent's, and its own for its pseudo-element.
    let inherited = match pseudo {
        Some(_) => tree.node(node).colour,
        None => tree
            .node(node)
            .parent
            .and_then(|parent| tree.node(parent).colour),
    };
    let mut key = Vec::with_capacity(applied.len() + 8);
    key.extend(colour_key(inherited));
    key.push(std::ptr::from_ref(media.theme) as u64);
    key.push(above.hash());
    let mut hasher = DefaultHasher::new();
    inline.hash(&mut hasher);
    agent.hash(&mut hasher);
    key.push(hasher.finish());
    key.extend(
        applied
            .iter()
            .map(|applied| u64::from(applied.sheet) << 32 | u64::from(applied.rule)),
    );
    key.push(u64::MAX);
    key.extend(
        awaited
            .iter()
            .map(|applied| u64::from(applied.sheet) << 32 | u64::from(applied.rule)),
    );
    // A style that reads its container's size, or the window's, is kept by that size too; whether it does is known once it is
    // read.
    let container = || container_size(tree, node, pseudo.is_some(), media);
    let sized = |key: &[u64], by: Sizes| -> Key {
        let mut key = key.to_vec();
        if by.container {
            key.push(size_key(container()));
        }
        if by.viewport {
            key.push(size_key(viewport_read(media.viewport)));
        }
        key.into()
    };
    let mut key: Key = key.into();
    let mut by_size = false;
    match STYLES.with_borrow_mut(|styles| styles.used(&key)) {
        Some(Kept::Style(css, vars)) => return (css, vars),
        Some(Kept::By(sizes)) => {
            by_size = true;
            key = sized(&key, sizes);
            if let Some(Kept::Style(css, vars)) = STYLES.with_borrow_mut(|styles| styles.used(&key))
            {
                return (css, vars);
            }
        }
        None => {}
    }
    let asked = std::cell::Cell::new(false);
    let said = || {
        asked.set(true);
        let (across, down) = container();
        Rc::from(format!("{across} {down}"))
    };
    let ((css, vars), viewport) = by_viewport(|| {
        compute(
            &applied, &awaited, agent, inline, above, inherited, media, &said,
        )
    });
    if viewport {
        viewport_read(media.viewport);
    }
    let found = (Rc::new(css), vars);
    let sizes = Sizes {
        container: asked.get(),
        viewport,
    };
    STYLES.with_borrow_mut(|styles| {
        if (sizes.container || sizes.viewport) && !by_size {
            let by_size = sized(&key, sizes);
            styles.keep(std::mem::replace(&mut key, by_size), Kept::By(sizes));
        }
        styles.keep(key, Kept::Style(found.0.clone(), found.1.clone()));
    });
    found
}

/// What the browser's own sheet declares of `node`, weaker than every rule: the lists' (`html.css`): a list's
/// margins (none in another list), its padding for its markers and its markers' type, by how deep it is in lists,
/// and its items' `display: list-item`. And a link's: `-webkit-link` and its line, the colour lighter where the page's
/// `color-scheme` is dark, as the kit's dark theme sets it.
fn agent(tree: &Tree, node: u32, media: &Media) -> &'static [(&'static str, &'static str)] {
    let lists = |tag: &str| matches!(tag, "ul" | "ol" | "menu" | "dir");
    let tag = &*tree.node(node).tag;
    if tag == "li" {
        return &[("display", "list-item")];
    }
    if tag == "a" && tree.node(node).attr("href").is_some() {
        return match media.dark {
            true => &[("color", "#9e9eff"), ("text-decoration", "underline")],
            false => &[("color", "#0000ee"), ("text-decoration", "underline")],
        };
    }
    if !lists(tag) {
        return &[];
    }
    let mut deep = 0;
    let mut at = tree.node(node).parent;
    while let Some(above) = at {
        deep += usize::from(lists(&tree.node(above).tag));
        at = tree.node(above).parent;
    }
    match (tag == "ol", deep) {
        (true, 0) => &[
            ("display", "block"),
            ("margin-top", "1em"),
            ("margin-bottom", "1em"),
            ("padding-left", "40px"),
            ("list-style-type", "decimal"),
        ],
        (true, _) => &[
            ("display", "block"),
            ("padding-left", "40px"),
            ("list-style-type", "decimal"),
        ],
        (false, 0) => &[
            ("display", "block"),
            ("margin-top", "1em"),
            ("margin-bottom", "1em"),
            ("padding-left", "40px"),
            ("list-style-type", "disc"),
        ],
        (false, 1) => &[
            ("display", "block"),
            ("padding-left", "40px"),
            ("list-style-type", "circle"),
        ],
        (false, _) => &[
            ("display", "block"),
            ("padding-left", "40px"),
            ("list-style-type", "square"),
        ],
    }
}

/// What `applied` and an inline style come to.
#[allow(clippy::too_many_arguments)]
fn compute(
    applied: &[Applied],
    awaited: &[Applied],
    agent: &[(&'static str, &'static str)],
    inline: &[(gpui_kit::SharedString, gpui_kit::SharedString)],
    above: &Vars,
    inherited: Option<gpui_kit::Hsla>,
    media: &Media,
    container: &dyn Fn() -> Rc<str>,
) -> (Css, Vars) {
    // Every declaration, the weakest first: the rules', the inline style's, then the rules' `!important` ones.
    let rules: Vec<&'static [Declaration]> = applied
        .iter()
        .filter_map(|applied| {
            let sheet = sheet::by_id(applied.sheet)?;
            Some(sheet.declarations_of(&sheet.rules[applied.rule as usize].declarations))
        })
        .collect();
    let declared = |important: bool| {
        rules
            .iter()
            .flat_map(|declarations| declarations.iter())
            .filter(move |declaration| declaration.important == important)
            .map(|declaration| (declaration.name, declaration.value))
    };
    let all: Vec<(&str, &str)> = (agent.iter().copied())
        .chain(declared(false))
        .chain(inline.iter().map(|(name, value)| (&**name, &**value)))
        .chain(declared(true))
        .collect();

    // Its own custom properties, the last declaration of each, worked out with those in reach here.
    let mut own: Vec<(&str, &str)> = Vec::new();
    for (name, value) in all.iter().filter(|(name, _)| name.starts_with("--")) {
        own.retain(|(other, _)| other != name);
        own.push((name, value));
    }
    let mut vars = above.clone();
    let mut settled: Vec<(Rc<str>, Rc<str>)> = Vec::new();
    let mut work = Work {
        own: &own,
        above,
        media,
        reading: Vec::new(),
        cyclic: Vec::new(),
    };
    for (name, _) in &own {
        match custom(name, &mut work) {
            Some(value) => settled.push(((*name).into(), value.into())),
            None => vars = vars.invalid((*name).into()),
        }
    }
    for (name, value) in &settled {
        vars = vars.with(name.clone(), value.clone());
    }

    // `currentColor`: its own `color`, itself read with the colour it inherits, or that colour.
    let above_colour = inherited.map(written);
    let var = |name: &str| match name {
        CURRENT => above_colour.clone(),
        CONTAINER => Some(container()),
        _ => vars.read(name),
    };
    let own_colour = all
        .iter()
        .rev()
        .find(|(name, _)| *name == "color")
        .and_then(|(_, value)| {
            let mut css = Css::default();
            css.declare(
                "color",
                value,
                &Reading {
                    theme: media.theme,
                    var: &var,
                    viewport: media.viewport,
                },
            );
            css.colour
        });
    let current = own_colour.map(written).or(above_colour.clone());
    let var = |name: &str| match name {
        CURRENT => current.clone(),
        CONTAINER => Some(container()),
        _ => vars.read(name),
    };
    let reading = Reading {
        theme: media.theme,
        var: &var,
        viewport: media.viewport,
    };
    let mut css = Css::default();
    for (name, value) in all.iter().filter(|(name, _)| !name.starts_with("--")) {
        css.declare(name, value, &reading);
    }
    let eased = |applied: &Applied| {
        let sheet = sheet::by_id(applied.sheet)?;
        let mut css = Css::default();
        for one in sheet.declarations_of(&sheet.rules[applied.rule as usize].declarations) {
            if one.name == "transition" {
                css.declare(one.name, one.value, &reading);
            }
        }
        css.extra.transitions
    };
    css.extra.awaited = awaited.iter().filter_map(eased).flatten().collect();
    css.vars = settled;
    css.current = own_colour.or(inherited);
    (css, vars)
}

/// What the element's own custom properties are worked out with.
struct Work<'a> {
    /// Its own, the last declaration of each.
    own: &'a [(&'a str, &'a str)],
    above: &'a Vars,
    media: &'a Media,
    /// Those being worked out, the outermost first.
    reading: Vec<&'a str>,
    /// Those found in a cycle, each of which is guaranteed-invalid whatever fallbacks it gives.
    cyclic: Vec<&'a str>,
}

/// The value of the element's own custom property `name`, each `var()` in it put in as the value of the property it
/// names (its own, or one in reach; a token of the theme's as itself, [`TOKEN`]). `None` where it is
/// guaranteed-invalid: `initial`, in a cycle, or with a `var()` of nothing and no fallback.
fn custom<'a>(name: &'a str, work: &mut Work<'a>) -> Option<String> {
    if let Some(at) = work.reading.iter().position(|other| *other == name) {
        for each in &work.reading[at..] {
            if !work.cyclic.contains(each) {
                work.cyclic.push(each);
            }
        }
        return None;
    }
    let (_, value) = work.own.iter().find(|(other, _)| *other == name)?;
    match value.trim() {
        "initial" => return None,
        "inherit" | "unset" | "revert" | "revert-layer" => return inherited(name, work),
        _ => {}
    }
    work.reading.push(name);
    let found = substitute(value, work);
    work.reading.pop();
    match work.cyclic.contains(&name) {
        true => None,
        false => found,
    }
}

/// `name` as the element inherits it: its parent's value, or the theme's token of that name where nothing above sets
/// it. `None` where it is guaranteed-invalid there.
fn inherited(name: &str, work: &Work) -> Option<String> {
    match work.above.read(name) {
        Some(value) if &*value == INVALID => None,
        Some(value) => Some(value.to_string()),
        None => work
            .media
            .theme
            .get(name)
            .map(|_| format!("{TOKEN}({name})")),
    }
}

fn substitute<'a>(value: &'a str, work: &mut Work<'a>) -> Option<String> {
    let Some(start) = value.find("var(") else {
        return Some(value.to_owned());
    };
    // To the bracket that closes it.
    let mut depth = 0;
    let mut end = None;
    for (at, letter) in value[start..].char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(start + at);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end?;
    let inner = &value[start + 4..end];
    let (variable, fallback) = match inner.split_once(',') {
        Some((variable, fallback)) => (variable.trim(), Some(fallback.trim())),
        None => (inner.trim(), None),
    };
    let put = match work.own.iter().any(|(other, _)| *other == variable) {
        true => custom(variable, work),
        false => inherited(variable, work),
    };
    let put = match put {
        Some(put) => put,
        None => substitute(fallback?, work)?,
    };
    let rest = substitute(&value[end + 1..], work)?;
    Some(format!("{}{put}{rest}", &value[..start]))
}

/// A colour exactly, for a key: whether there is one, and its four channels' bits.
fn colour_key(colour: Option<gpui_kit::Hsla>) -> [u64; 3] {
    match colour {
        None => [0; 3],
        Some(colour) => {
            let bits =
                |high: f32, low: f32| u64::from(high.to_bits()) << 32 | u64::from(low.to_bits());
            [1, bits(colour.h, colour.s), bits(colour.l, colour.a)]
        }
    }
}

type Frames = Rc<Vec<(f32, Css)>>;

/// The frames of an animation, and the window's size where they go by it.
type FramesBy = (Frames, Option<(f32, f32)>);

thread_local! {
    static FRAMES: RefCell<Lately<[u64; 6], FramesBy>> = RefCell::new(Lately::new(KEPT));
}

/// The frames of the `@keyframes` an `animation` of `node`'s names, each with what it declares, read with the custom
/// properties in `node`'s reach: its own module's first (a module's keyframes are its own), then those of the
/// modules above it, then base.css's. `None` where no module in reach has one whose conditions hold.
pub fn keyframes(tree: &Tree, node: u32, name: &str, media: &Media) -> Option<Frames> {
    let own = tree.node(node);
    let sheets = own
        .classes
        .iter()
        .map(|(sheet, _)| *sheet)
        .chain(own.scope.iter().rev().copied())
        .filter(|sheet| *sheet != GLOBAL)
        .filter_map(sheet::by_id)
        .chain(sheet::sheet(sheet::BASE));
    let (sheet, found) = sheets
        .filter_map(|sheet| {
            let found = sheet.keyframes(name, |conditions| {
                holds(sheet, conditions, tree, node, media, false)
            })?;
            Some((sheet, found))
        })
        .next()?;
    let [has, hs, la] = colour_key(own.colour);
    let key = [
        std::ptr::from_ref(found) as u64,
        std::ptr::from_ref(media.theme) as u64,
        own.vars.hash(),
        has,
        hs,
        la,
    ];
    match FRAMES.with_borrow_mut(|frames| frames.used(&key)) {
        Some((frames, None)) => return Some(frames),
        Some((frames, Some(size))) if size == media.viewport => {
            viewport_read(size);
            return Some(frames);
        }
        _ => {}
    }
    let current = own.colour.map(written);
    let var = |name: &str| match name {
        CURRENT => current.clone(),
        _ => own.vars.read(name),
    };
    let reading = Reading {
        theme: media.theme,
        var: &var,
        viewport: media.viewport,
    };
    let (frames, by_size): (Vec<_>, _) = by_viewport(|| {
        (found.frames.iter())
            .map(|frame| {
                let mut css = Css::default();
                for declaration in sheet.declarations_of(&frame.declarations) {
                    css.declare(declaration.name, declaration.value, &reading);
                }
                (frame.offset, css)
            })
            .collect()
    });
    let frames = Frames::new(frames);
    let size = by_size.then(|| viewport_read(media.viewport));
    FRAMES.with_borrow_mut(|kept| kept.keep(key, (frames.clone(), size)));
    Some(frames)
}

/// The root every part of the kit stands under, `.ch-root`: base.css's, and the page's for a module's `:global()`.
pub fn root() -> super::tree::Node {
    let mut root = super::tree::Node::new("div");
    if let Some(base) = sheet::sheet(sheet::BASE) {
        root.classes.push((base.id, "ch-root"));
    }
    root.classes.push((GLOBAL, "ch-root"));
    root
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, SharedString};

    use super::*;
    use crate::{
        css::{
            Display, Len, Paint, Track,
            select::{State, States},
            sheet::Module,
            tree::Node,
        },
        theme::colour,
    };

    static BUTTON: Module = Module::new("primitives/Button/Button.module.css");
    static NOTICE: Module = Module::new("primitives/Notice/Notice.module.css");
    static KBD: Module = Module::new("primitives/Kbd/Kbd.module.css");
    static EDGE: Module = Module::new("home/EdgeSheet/EdgeSheet.module.css");
    static MODELS: Module = Module::new("composer/ModelBrowser/ModelBrowser.module.css");

    fn light() -> Media {
        Media::desktop(tokens::Theme::light(), (900., 700.))
    }

    fn node(tag: &'static str, module: &Module, classes: &[&'static str]) -> Node {
        let mut node = Node::new(tag);
        for class in classes {
            node.class(module.sheet(), class);
        }
        node
    }

    /// A flat background over one with a gradient (`.way:hover` over `.wayClone`) takes the gradient's place too.
    #[test]
    fn a_colour_hovered_takes_the_place_of_a_gradient() {
        static SETUP: Module = Module::new("setup/ProjectSetup/ProjectSetup.module.css");
        let media = Media::desktop(tokens::Theme::light(), (900., 900.));
        let way = |hovered| {
            let mut way = node("button", &SETUP, &["way", "wayClone"]);
            way.inline.push(("--ink".into(), "#1155aa".into()));
            way.states = way.states.with(State::Hover, hovered);
            style_of(way, &media)
        };
        assert!(way(false).extra.layers.as_ref().is_some());
        let hovered = way(true);
        assert!(hovered.extra.layers.is_none(), "{:?}", hovered.unread);
        assert_eq!(background(&hovered), colour(tokens::Theme::light().n_2));
    }

    /// A tree of the root and one element under it; the element's style.
    fn style_of(element: Node, media: &Media) -> Rc<Css> {
        let mut tree = Tree::default();
        let root = tree.add(None, root());
        let (_, vars) = resolve(&tree, root, None, &Vars::default(), media, false);
        let element = tree.add(Some(root), element);
        resolve(&tree, element, None, &vars, media, false).0
    }

    fn background(css: &Css) -> Hsla {
        match css.background {
            Some(Paint::Colour(colour)) => colour,
            ref other => panic!("no flat background: {other:?}"),
        }
    }

    /// One made on its own is the first or the last of its siblings where it says it stands among them, as a board's
    /// lane is, whose last alone has a line at its end too; said nothing, it is an only child.
    #[test]
    fn one_made_alone_is_first_or_last_where_it_says_it_stands() {
        static BOARD: Module = Module::new("board/Board/Board.module.css");
        let lines = |unseen: (u16, u16)| {
            let mut lane = node("section", &BOARD, &["column"]);
            lane.unseen = unseen;
            style_of(lane, &light())
                .shadows
                .as_ref()
                .map_or(0, Vec::len)
        };
        assert_eq!([lines((0, 3)), lines((1, 2)), lines((3, 0))], [1, 1, 2]);
        assert_eq!(lines((0, 0)), 2);
    }

    #[test]
    fn resolves_a_module_through_the_tokens() {
        let media = light();
        let css = style_of(node("div", &NOTICE, &["notice"]), &media);
        assert_eq!(css.display, Some(Display::Flex));
        assert_eq!(css.column_gap, Some(Len::Px(9.)));
        let (block, inline) = (Some(Len::Px(10.)), Some(Len::Px(12.)));
        assert_eq!(css.padding, [block, inline, block, inline]);
        assert_eq!(css.radius[0], Some(Len::Px(tokens::R_LG)));
        assert_eq!(background(&css), colour(media.theme.well));
        assert_eq!(css.font_size, Some(Len::Px(12.5)));
        assert!(
            css.unread
                .iter()
                .all(|unread| unread.starts_with("text-wrap")),
            "{:?}",
            css.unread
        );
        assert_eq!(&*css.vars[0].0, "--mark");
    }

    /// A background of a colour the tokens mix (`--live-step`, `color-mix()` there) is said to be mixed, so a change
    /// to it eases in Oklab; one of a legacy colour (`--ink-fill`) isn't.
    #[test]
    fn says_which_backgrounds_are_mixed_colours() {
        static TRACK: Module = Module::new("primitives/StepTrack/StepTrack.module.css");
        let media = light();
        let bar_of = |step: &'static str| {
            let mut tree = Tree::default();
            let root = tree.add(None, root());
            let (_, vars) = resolve(&tree, root, None, &Vars::default(), &media, false);
            let track = tree.add(Some(root), node("ol", &TRACK, &["track"]));
            let (_, vars) = resolve(&tree, track, None, &vars, &media, false);
            let item = tree.add(Some(track), node("li", &TRACK, &[step]));
            let (_, vars) = resolve(&tree, item, None, &vars, &media, false);
            let bar = tree.add(Some(item), Node::new("i"));
            resolve(&tree, bar, None, &vars, &media, false).0
        };
        let now = bar_of("now");
        assert_eq!(background(&now), colour(media.theme.live_step));
        assert!(now.background_mixed);
        let done = bar_of("done");
        assert_eq!(background(&done), colour(media.theme.ink_fill));
        assert!(!done.background_mixed);
    }

    #[test]
    fn resolves_states_by_specificity_and_order() {
        let media = light();
        let button = |states: States, classes: &[&'static str]| {
            let mut button = node("button", &BUTTON, classes);
            button.states = states;
            style_of(button, &media)
        };
        let rest = button(States::NONE, &["button", "default"]);
        assert_eq!(background(&rest), colour(media.theme.paper));
        assert_eq!(rest.height, Some(Len::Px(30.)));
        assert_eq!(rest.opacity, None);
        // base.css's reset reaches a button with no specificity, under the module's own.
        assert_eq!(rest.padding[1], Some(Len::Px(12.)));
        assert_eq!(rest.extra.cursor, Some(gpui_kit::CursorStyle::PointingHand));

        let held = button(
            States::NONE
                .with(State::Hover, true)
                .with(State::Active, true),
            &["button", "default"],
        );
        assert_eq!(background(&held), colour(media.theme.hover_paper));
        assert_eq!(
            held.extra.transform.map(|transform| transform.scale),
            Some(tokens::SCALE_PRESS)
        );

        // `.small` is written after `.button`: of two classes as specific, the later wins.
        let small = button(States::NONE, &["button", "default", "small"]);
        assert_eq!(small.height, Some(Len::Px(26.)));

        // `:not(:disabled, .busy)` keeps the hover from a disabled button, which is dimmed.
        let disabled = button(
            States::NONE
                .with(State::Hover, true)
                .with(State::Disabled, true),
            &["button", "signal"],
        );
        assert_eq!(background(&disabled), colour(media.theme.signal_fill));
        assert_eq!(disabled.opacity, Some(0.45));
        assert_eq!(disabled.extra.cursor, Some(gpui_kit::CursorStyle::Arrow));

        let transitions = rest
            .extra
            .transitions
            .as_ref()
            .expect("the button's transitions");
        assert_eq!(transitions[0].property, SharedString::from("background"));
        assert_eq!(transitions[0].duration, tokens::FAST);
    }

    /// A part's own module stands before a consumer's even where a part above has a class of it too: the board's
    /// card title (`Board.module.css`' `.cardTitle`, 13.5px) under its `.card`, given BoardCard's `.title`, which
    /// composes AcceptCard's (14px), is 14px, as the bundle orders them.
    #[test]
    fn a_consumers_class_wins_over_the_parts_own_module_used_above() {
        static BOARD: Module = Module::new("board/Board/Board.module.css");
        static CARD: Module = Module::new("board/BoardCard/BoardCard.module.css");
        let media = light();
        let mut tree = Tree::default();
        let root = tree.add(None, root());
        let (_, vars) = resolve(&tree, root, None, &Vars::default(), &media, false);
        let mut article = node("article", &BOARD, &["card"]);
        article.class(CARD.sheet(), "card");
        let article = tree.add(Some(root), article);
        let (_, vars) = resolve(&tree, article, None, &vars, &media, false);
        let mut title = node("button", &BOARD, &["cardTitle", "open"]);
        title.class(CARD.sheet(), "title");
        let title = tree.add(Some(article), title);
        let css = resolve(&tree, title, None, &vars, &media, false).0;
        assert_eq!(css.font_size, Some(Len::Px(14.)));
    }

    /// An alignment after an overflow position (`justify-content: safe center`, the board's) reads as the alignment.
    #[test]
    fn reads_an_alignment_past_its_overflow_position() {
        let none = |_: &str| None;
        let mut css = Css::default();
        css.read_text(
            "justify-content: safe center; align-items: unsafe end",
            &crate::css::Reading {
                theme: tokens::Theme::light(),
                var: &none,
                viewport: (900., 700.),
            },
        );
        assert_eq!(css.justify_content, Some(crate::css::Align::Center));
        assert_eq!(css.align_items, Some(crate::css::Align::End));
    }

    #[test]
    fn notes_the_states_that_matter() {
        let mut tree = Tree::default();
        let root = tree.add(None, root());
        let button = tree.add(Some(root), node("button", &BUTTON, &["button", "quiet"]));
        let notice = tree.add(Some(root), node("div", &NOTICE, &["notice"]));
        let media = light();
        resolve(&tree, button, None, &Vars::default(), &media, false);
        resolve(&tree, notice, None, &Vars::default(), &media, false);
        let asked = States(tree.node(button).asked.get());
        assert!(asked.has(State::Hover) && asked.has(State::Active) && asked.has(State::Disabled));
        assert!(asked.has(State::FocusVisible), "base.css's focus ring");
        assert!(!States(tree.node(notice).asked.get()).has(State::Hover));
    }

    #[test]
    fn follows_the_theme_and_the_media() {
        let dark = Media::desktop(tokens::Theme::dark(), (900., 700.));
        let css = style_of(node("div", &NOTICE, &["notice"]), &dark);
        assert_eq!(background(&css), colour(dark.theme.well));

        // With less motion base.css stills every transition, and a press no longer scales.
        let reduced = Media {
            reduced_motion: true,
            ..light()
        };
        let mut button = node("button", &BUTTON, &["button", "default"]);
        button.states = States::NONE.with(State::Active, true);
        let css = style_of(button, &reduced);
        assert_eq!(
            css.extra.transform.map(|transform| transform.scale),
            Some(1.)
        );
        assert!(
            css.extra
                .transition_duration
                .is_some_and(|time| time.as_secs_f32() < 0.001)
        );
    }

    #[test]
    fn inherits_custom_properties_and_reads_inline_styles() {
        let media = light();
        let mut tree = Tree::default();
        let root = tree.add(None, root());
        let (_, vars) = resolve(&tree, root, None, &Vars::default(), &media, false);
        let mut notice = node("div", &NOTICE, &["notice"]);
        notice.inline = vec![
            ("--gap".into(), "var(--mark)".into()),
            ("--mark".into(), "20px".into()),
            ("margin-left".into(), "var(--gap)".into()),
            ("width".into(), "calc(var(--gap) * 2 + 1em)".into()),
        ];
        let notice = tree.add(Some(root), notice);
        let (css, vars) = resolve(&tree, notice, None, &vars, &media, false);
        // The inline `--mark` is over the module's, and `--gap` reads it where both are declared.
        assert_eq!(vars.get("--mark").as_deref(), Some("20px"));
        assert_eq!(vars.get("--gap").as_deref(), Some("20px"));
        assert_eq!(css.margin[3], Some(Len::Px(20.)));
        assert_eq!(
            css.unread
                .iter()
                .filter(|unread| unread.starts_with("width"))
                .count(),
            1
        );

        // `.mark` under it reads the notice's `--mark` in `calc((1lh - var(--mark)) / 2)`.
        let mark = tree.add(Some(notice), node("span", &NOTICE, &["mark"]));
        let (css, _) = resolve(&tree, mark, None, &vars, &media, false);
        assert_eq!(css.margin[0], Some(Len::Lh { px: -10., lh: 0.5 }));
        assert_eq!(css.shrink, Some(0.));
    }

    #[test]
    fn an_element_with_a_class_has_the_attribute() {
        static MARKDOWN: Module = Module::new("thread/Markdown/Markdown.module.css");
        static TABLE: Module = Module::new("thread/Table/Table.module.css");
        let media = light();
        let padding = |classed: bool| {
            let mut tree = Tree::default();
            let root = tree.add(None, root());
            let (_, vars) = resolve(&tree, root, None, &Vars::default(), &media, false);
            let md = tree.add(Some(root), node("div", &MARKDOWN, &["md"]));
            let table = match classed {
                true => node("table", &TABLE, &["table"]),
                false => Node::new("table"),
            };
            let table = tree.add(Some(md), table);
            let cell = tree.add(Some(table), Node::new("td"));
            resolve(&tree, cell, None, &vars, &media, false).0.padding[0]
        };
        // `.md table:not([class]) td` is a bare table's, not the kit's
        assert_eq!(padding(false), Some(Len::Px(8.)));
        assert_ne!(padding(true), Some(Len::Px(8.)));
    }

    /// A tree of the root and a line of elements, each under the last; each one's style and what it leaves below.
    fn line_of(elements: Vec<Node>, media: &Media) -> Vec<(Rc<Css>, Vars)> {
        let mut tree = Tree::default();
        let mut parent = tree.add(None, root());
        let (css, vars) = resolve(&tree, parent, None, &Vars::default(), media, false);
        tree.settle(parent, &css, vars);
        let mut styles = Vec::new();
        for element in elements {
            let above = tree.node(parent).vars.clone();
            let node = tree.add(Some(parent), element);
            let (css, vars) = resolve(&tree, node, None, &above, media, false);
            tree.settle(node, &css, vars.clone());
            styles.push((css, vars));
            parent = node;
        }
        styles
    }

    fn inline(declarations: &[(&'static str, &'static str)]) -> Node {
        let mut node = Node::new("div");
        node.inline = declarations
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect();
        node
    }

    /// `backdrop-filter`: a token of filters or its functions, and what nothing draws said as unread.
    #[test]
    fn a_backdrop_filter_is_a_blur_and_how_saturated_it_is() {
        let media = light();
        let read = |value: &'static str| {
            let styles = line_of(vec![inline(&[("backdrop-filter", value)])], &media);
            (styles[0].0.backdrop, styles[0].0.unread.is_empty())
        };
        let filter = |blur: f32, saturation: f32| {
            let blur = gpui_kit::px(blur);
            Some(gpui_kit::BackdropFilter { blur, saturation })
        };
        assert_eq!(read("var(--frost-blur)"), (filter(28., 1.5), true));
        assert_eq!(read("blur(6px)"), (filter(6., 1.), true));
        assert_eq!(read("blur(4px) saturate(120%)"), (filter(4., 1.2), true));
        assert_eq!(read("none"), (None, true));
        assert_eq!(read("hue-rotate(90deg)"), (None, false));
    }

    /// `--x: initial` is the guaranteed-invalid value, whatever is set above: `var(--x, fallback)` takes the
    /// fallback. EdgeSheet's `.ink` sets `--kbd-ink: initial`, so a Kbd in it is `var(--t-3)`, EdgeSheet's own.
    #[test]
    fn initial_makes_a_custom_property_invalid() {
        let media = light();
        let styles = line_of(
            vec![
                inline(&[("--kbd-ink", "#ff0000")]),
                node("div", &EDGE, &["ink"]),
                node("kbd", &KBD, &["kbd"]),
            ],
            &media,
        );
        let (kbd, vars) = &styles[2];
        assert_eq!(vars.get("--kbd-ink"), None);
        assert_eq!(kbd.colour, Some(colour(tokens::TERM_T4)));
        assert!(kbd.unread.is_empty(), "{:?}", kbd.unread);
    }

    /// ModelBrowser's narrow rows set `--ctx-col: initial` (over `.results[data-context]`'s 48px), and their
    /// `grid-template-columns: minmax(0, 1fr) var(--agent-col,) var(--ctx-col,) var(--effort-col,) 62px` reads it as
    /// nothing, as its empty fallback says: one column fewer, not the declaration dropped.
    #[test]
    fn an_empty_fallback_puts_in_nothing() {
        let media = light();
        let mut tree = Tree::default();
        let root = tree.add(None, root());
        let (css, vars) = resolve(&tree, root, None, &Vars::default(), &media, false);
        tree.settle(root, &css, vars);
        let row = |tree: &mut Tree, width: f32| {
            let mut results = node("div", &MODELS, &["results"]);
            results.attrs.push(("data-context".into(), "".into()));
            results.container = Some((None, Rc::new(std::cell::Cell::new((width, 300.)))));
            let results = tree.add(Some(root), results);
            let above = tree.node(root).vars.clone();
            let (css, vars) = resolve(tree, results, None, &above, &media, false);
            tree.settle(results, &css, vars.clone());
            let row = tree.add(Some(results), node("div", &MODELS, &["row"]));
            resolve(tree, row, None, &vars, &media, false).0
        };
        let wide = row(&mut tree, 600.);
        assert_eq!(wide.columns.as_ref().map(Vec::len), Some(5));
        let narrow = row(&mut tree, 500.);
        assert_eq!(
            narrow.columns,
            Some(vec![
                Track::Fr {
                    share: 1.,
                    min_zero: true
                },
                Track::Fixed(Len::Px(92.)),
                Track::Fixed(Len::Px(104.)),
                Track::Fixed(Len::Px(62.)),
            ])
        );
        assert!(narrow.unread.is_empty(), "{:?}", narrow.unread);
    }

    /// Custom properties in a cycle are guaranteed-invalid, whatever fallbacks they give, as is one with a `var()` of
    /// nothing and no fallback; neither keeps its parent's value, and a `var()` of one takes its fallback.
    #[test]
    fn invalid_custom_properties_hide_their_parents() {
        let media = light();
        let styles = line_of(
            vec![
                inline(&[("--a", "7px"), ("--d", "5px")]),
                inline(&[
                    ("--a", "var(--b, 1px)"),
                    ("--b", "var(--a, 2px)"),
                    ("--c", "var(--a, 3px)"),
                    ("--d", "var(--nothing)"),
                    ("--e", "var(--nothing, 6px)"),
                    ("margin-left", "var(--d, 4px)"),
                ]),
                inline(&[
                    ("margin-top", "var(--a, 9px)"),
                    ("margin-right", "var(--c)"),
                ]),
            ],
            &media,
        );
        let (own, vars) = &styles[1];
        assert_eq!(vars.get("--a"), None);
        assert_eq!(vars.get("--b"), None);
        assert_eq!(vars.get("--c").as_deref(), Some("3px"));
        assert_eq!(vars.get("--d"), None);
        assert_eq!(vars.get("--e").as_deref(), Some("6px"));
        assert_eq!(own.margin[3], Some(Len::Px(4.)));
        let (below, _) = &styles[2];
        assert_eq!(below.margin[0], Some(Len::Px(9.)));
        assert_eq!(below.margin[1], Some(Len::Px(3.)));
    }

    /// A property whose `var()` can't be worked out is invalid at computed-value time: as if `unset`, its inherited
    /// value where it inherits and its initial value where it doesn't, never what an earlier declaration set.
    #[test]
    fn an_unresolved_var_unsets_its_property() {
        let media = light();
        let css = style_of(
            inline(&[
                ("width", "10px"),
                ("width", "var(--nothing)"),
                ("padding", "4px"),
                ("padding-left", "var(--nothing)"),
                ("color", "#ff0000"),
                ("color", "var(--nothing)"),
                ("--initial", "initial"),
                ("opacity", "0.5"),
                ("opacity", "var(--initial)"),
            ]),
            &media,
        );
        assert_eq!(css.width, None);
        assert_eq!(css.padding[0], Some(Len::Px(4.)));
        assert_eq!(css.padding[3], None);
        // The root's colour, inherited.
        assert_eq!(css.colour, None);
        assert_eq!(css.opacity, None);
    }

    /// A custom property is worked out where it is declared, a token of the theme's too: `--ink: var(--t-2)` is the
    /// theme's `--t-2` below it, though a property named `--t-2` is set between (as EdgeSheet sets it).
    #[test]
    fn substitutes_a_token_where_it_is_declared() {
        let media = light();
        let styles = line_of(
            vec![
                inline(&[("--ink", "var(--t-2)"), ("--mixed", "calc(var(--r) * 2)")]),
                inline(&[
                    ("--t-2", "#ff0000"),
                    ("--r", "1px"),
                    ("color", "var(--t-2)"),
                ]),
                inline(&[("color", "var(--ink)"), ("margin-left", "var(--mixed)")]),
            ],
            &media,
        );
        assert_eq!(
            styles[1].0.colour,
            Some(colour(tokens::Rgba::hex(0xff0000)))
        );
        assert_eq!(styles[2].0.colour, Some(colour(media.theme.t_2)));
        assert_eq!(styles[2].0.margin[3], Some(Len::Px(tokens::R * 2.)));
    }

    /// Styles are kept by the exact colour they inherit: two that differ only where a fold of their bits would
    /// collide are two styles.
    #[test]
    fn keeps_styles_by_the_exact_inherited_colour() {
        let media = light();
        let half = 0.5_f32.to_bits();
        let one = Hsla {
            h: f32::from_bits(half),
            s: f32::from_bits(half),
            l: 0.5,
            a: 1.,
        };
        let other = Hsla {
            h: f32::from_bits(half ^ 1 << 13),
            s: f32::from_bits(half ^ 1),
            ..one
        };
        assert_ne!(colour_key(Some(one)), colour_key(Some(other)));
        let background = |colour: Hsla| {
            let mut tree = Tree::default();
            let root = tree.add(None, root());
            tree.node_mut(root).colour = Some(colour);
            let element = tree.add(Some(root), inline(&[("background", "currentColor")]));
            resolve(&tree, element, None, &Vars::default(), &media, false).0
        };
        assert_ne!(background(one).background, background(other).background);
    }

    /// Where a module stands is the order the bundle loads it in, not where its classes are in the tree: a class a
    /// consumer gives a part wins a tie with the part's own, above it or not.
    #[test]
    fn ranks_modules_by_the_bundle() {
        let (kbd, edge) = (KBD.sheet(), EDGE.sheet());
        assert_eq!(sheet::sheet(sheet::BASE).map(|base| base.rank), Some(0));
        assert!(
            kbd.rank > 0 && kbd.rank < edge.rank,
            "Kbd's before EdgeSheet's, which uses it"
        );
    }

    /// `primitives/Code`'s chip keeps its padding and corners on every line it takes.
    #[test]
    fn reads_box_decoration_break() {
        static CODE: Module = Module::new("primitives/Code/Code.module.css");
        let media = light();
        let code = style_of(node("code", &CODE, &["code"]), &media);
        assert_eq!(code.decoration_clone, Some(true));
    }
}
