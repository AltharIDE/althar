//! An element's style, as a browser's cascade comes to it: the rules of the modules that reach the element whose
//! selectors match it and whose conditions hold, by specificity, then by where their module stands, then in the order
//! they are written; `!important` over the rest; the element's inline style between the two.
//!
//! Where a module stands is by who uses whom, as the bundle orders the web kit's CSS: base.css first, then a
//! component's own module before the module of a component that renders it, so a class a consumer puts on a part
//! (`<Button className={styles.action}>`) wins a tie with the part's own.
//!
//! Custom properties are inherited as CSS inherits them ([`Vars`]): a value is worked out where it is declared, with
//! the properties in reach there, and read below through `var()`, before the theme's tokens.
//!
//! What a set of rules comes to is kept ([`resolve`] finds it by the rules, the inline style, the custom properties
//! above and the theme), so an element whose state hasn't changed costs its selectors and one lookup a frame.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use althar_tokens as tokens;

use super::{
    Css, Reading,
    select::Of,
    sheet::{self, Cmp, Condition, Declaration, Sheet, Term},
    tree::{GLOBAL, Tree},
    value::{CURRENT, written},
};

/// What the window is, as `@media` asks.
#[derive(Clone, Copy, Debug)]
pub struct Media {
    pub theme: &'static tokens::Theme,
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
            viewport,
            reduced_motion: false,
            hover: true,
            fine_pointer: true,
        }
    }

    fn dark(&self) -> bool {
        std::ptr::eq(self.theme, tokens::Theme::dark())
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
    pub fn get(&self, name: &str) -> Option<Rc<str>> {
        let mut at = &self.0;
        while let Some(var) = at {
            if &*var.name == name {
                return Some(var.value.clone());
            }
            at = &var.above;
        }
        None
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

fn holds(
    sheet: &Sheet,
    conditions: &[u16],
    tree: &Tree,
    node: u32,
    media: &Media,
    starting: bool,
) -> bool {
    let compare = |cmp: Cmp, value: f32, to: f32| match cmp {
        Cmp::Less => value < to,
        Cmp::AtMost => value <= to,
        Cmp::More => value > to,
        Cmp::AtLeast => value >= to,
    };
    let term = |term: &Term, (width, height): (f32, f32)| match *term {
        Term::Width(cmp, to) => compare(cmp, width, to),
        Term::Height(cmp, to) => compare(cmp, height, to),
        Term::ReducedMotion(reduce) => media.reduced_motion == reduce,
        Term::Hover(hover) => media.hover == hover,
        Term::FinePointer(fine) => media.fine_pointer == fine,
        Term::Dark(dark) => media.dark() == dark,
        Term::Never => false,
    };
    conditions
        .iter()
        .all(|condition| match &sheet.conditions[*condition as usize] {
            Condition::Media(terms) => terms.iter().all(|own| term(own, media.viewport)),
            Condition::Starting => starting,
            Condition::Container(name, terms) => {
                // The nearest container above it, of that name where the query gives one; none, and it doesn't hold.
                let mut above = tree.node(node).parent;
                while let Some(parent) = above {
                    let parent = tree.node(parent);
                    if let Some((own, size)) = &parent.container
                        && name.is_none_or(|name| own.as_deref() == Some(name))
                    {
                        return terms.iter().all(|own| term(own, *size));
                    }
                    above = parent.parent;
                }
                false
            }
        })
}

/// The rules that apply to `node` (to its pseudo-element, where `pseudo` names one), the weakest first.
/// `starting` is whether `@starting-style` holds: the element is being shown for the first time.
pub fn cascade(
    tree: &Tree,
    node: u32,
    pseudo: Option<&str>,
    media: &Media,
    starting: bool,
) -> Vec<Applied> {
    let own = tree.node(node);
    let inherited = own.parent.map_or(0, |parent| tree.node(parent).scope.len());
    let mut found: Vec<(u32, u16, u32, Applied)> = Vec::new();
    // The part's own module, its first class's: its component imports it before any consumer's, even where a part
    // above it has a class of that module too (a card's `.cardTitle` under its `.card`, given `.title` by the card).
    let part = own.classes.first().map(|(sheet, _)| *sheet);
    let mut try_rules = |sheet: &'static Sheet, at: usize, rules: &[u32]| {
        // Where the module stands: base.css first, then the part's own module, then a module only this element brings
        // by the order of its classes, then those of the parts above it, the outermost last.
        let rank = match at {
            0 => 0,
            _ if part == Some(sheet.id) => 1,
            at if at >= inherited => 2 + (at - inherited) as u16,
            at => 1000 + (inherited - at) as u16,
        };
        for index in rules {
            let rule = &sheet.rules[*index as usize];
            if rule.selector.pseudo != pseudo
                || !holds(sheet, &rule.conditions, tree, node, media, starting)
                || !rule.selector.matches(tree.at(node), Of(sheet.id))
            {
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
    for (at, id) in own.scope.iter().enumerate() {
        let Some(sheet) = sheet::by_id(*id) else {
            continue;
        };
        try_rules(sheet, at, &sheet.loose);
        for (of, class) in &own.classes {
            if of == id {
                try_rules(sheet, at, sheet.rules_of(class));
            }
        }
    }
    found.sort_by_key(|(specificity, rank, order, _)| (*specificity, *rank, *order));
    // A selector list two of whose selectors match is one rule.
    found.dedup_by_key(|(_, _, order, applied)| (applied.sheet, *order));
    found.into_iter().map(|(.., applied)| applied).collect()
}

type Key = Box<[u64]>;

thread_local! {
    static STYLES: RefCell<HashMap<Key, (Rc<Css>, Vars)>> = RefCell::new(HashMap::new());
}

/// How many styles are kept before they are all dropped: more than a window of the app shows.
const KEPT: usize = 8192;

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
    let applied = cascade(tree, node, pseudo, media, starting);
    let inline: &[_] = match pseudo {
        Some(_) => &[],
        None => &tree.node(node).inline,
    };
    // The colour it inherits: its parent's, and its own for its pseudo-element.
    let inherited = match pseudo {
        Some(_) => tree.node(node).colour,
        None => tree
            .node(node)
            .parent
            .and_then(|parent| tree.node(parent).colour),
    };
    let mut key = Vec::with_capacity(applied.len() + 6);
    key.push(inherited.map_or(u64::MAX, |colour| {
        let bits = |channel: f32| u64::from(channel.to_bits());
        bits(colour.h) ^ bits(colour.s) << 13 ^ bits(colour.l) << 26 ^ bits(colour.a) << 32
    }));
    key.push(std::ptr::from_ref(media.theme) as u64);
    key.push(u64::from(media.viewport.0.to_bits()) << 32 | u64::from(media.viewport.1.to_bits()));
    key.push(above.hash());
    let mut hasher = DefaultHasher::new();
    inline.hash(&mut hasher);
    key.push(hasher.finish());
    key.extend(
        applied
            .iter()
            .map(|applied| u64::from(applied.sheet) << 32 | u64::from(applied.rule)),
    );
    let key: Key = key.into();
    if let Some(found) = STYLES.with_borrow(|styles| styles.get(&key).cloned()) {
        return found;
    }
    let (css, vars) = compute(&applied, inline, above, inherited, media);
    let found = (Rc::new(css), vars);
    STYLES.with_borrow_mut(|styles| {
        if styles.len() >= KEPT {
            styles.clear();
        }
        styles.insert(key, found.clone());
    });
    found
}

/// What `applied` and an inline style come to.
fn compute(
    applied: &[Applied],
    inline: &[(gpui_kit::SharedString, gpui_kit::SharedString)],
    above: &Vars,
    inherited: Option<gpui_kit::Hsla>,
    media: &Media,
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
    let all: Vec<(&str, &str)> = declared(false)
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
    for (name, _) in &own {
        if let Some(value) = custom(name, &own, above, media, &mut Vec::new()) {
            settled.push(((*name).into(), value.into()));
        }
    }
    for (name, value) in &settled {
        vars = vars.with(name.clone(), value.clone());
    }

    // `currentColor`: its own `color`, itself read with the colour it inherits, or that colour.
    let above_colour = inherited.map(written);
    let var = |name: &str| match name {
        CURRENT => above_colour.clone(),
        _ => vars.get(name),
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
        _ => vars.get(name),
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
    css.vars = settled;
    (css, vars)
}

/// The value of the element's own custom property `name`, each `var()` in it of a custom property in reach put in
/// as that property's value; a token of the theme's is left for where the value is read. `None` where it reads
/// itself, or a property nothing sets and gives no fallback for.
fn custom(
    name: &str,
    own: &[(&str, &str)],
    above: &Vars,
    media: &Media,
    reading_now: &mut Vec<String>,
) -> Option<String> {
    if reading_now.iter().any(|other| other == name) {
        return None;
    }
    let (_, value) = own.iter().find(|(other, _)| *other == name)?;
    reading_now.push(name.to_owned());
    let found = substitute(value, own, above, media, reading_now);
    reading_now.pop();
    found
}

fn substitute(
    value: &str,
    own: &[(&str, &str)],
    above: &Vars,
    media: &Media,
    reading_now: &mut Vec<String>,
) -> Option<String> {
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
    let put = if own.iter().any(|(other, _)| *other == variable) {
        custom(variable, own, above, media, reading_now)
    } else {
        above.get(variable).map(|value| value.to_string())
    };
    let put = match put {
        Some(put) => put,
        // The theme's: read where the value is, as the token it is.
        None if media.theme.get(variable).is_some() => format!("var({variable})"),
        None => substitute(fallback?, own, above, media, reading_now)?,
    };
    let rest = substitute(&value[end + 1..], own, above, media, reading_now)?;
    Some(format!("{}{put}{rest}", &value[..start]))
}

type Frames = Rc<Vec<(f32, Css)>>;

thread_local! {
    static FRAMES: RefCell<HashMap<[u64; 4], Frames>> = RefCell::new(HashMap::new());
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
    let key = [
        std::ptr::from_ref(found) as u64,
        std::ptr::from_ref(media.theme) as u64,
        u64::from(media.viewport.0.to_bits()) << 32 | u64::from(media.viewport.1.to_bits()),
        own.vars.hash()
            ^ own.colour.map_or(0, |colour| {
                u64::from(colour.h.to_bits())
                    ^ u64::from(colour.l.to_bits()) << 20
                    ^ u64::from(colour.a.to_bits()) << 32
                    ^ u64::from(colour.s.to_bits()) << 7
            }),
    ];
    if let Some(frames) = FRAMES.with_borrow(|frames| frames.get(&key).cloned()) {
        return Some(frames);
    }
    let current = own.colour.map(written);
    let var = |name: &str| match name {
        CURRENT => current.clone(),
        _ => own.vars.get(name),
    };
    let reading = Reading {
        theme: media.theme,
        var: &var,
        viewport: media.viewport,
    };
    let frames: Frames = Rc::new(
        found
            .frames
            .iter()
            .map(|frame| {
                let mut css = Css::default();
                for declaration in sheet.declarations_of(&frame.declarations) {
                    css.declare(declaration.name, declaration.value, &reading);
                }
                (frame.offset, css)
            })
            .collect(),
    );
    FRAMES.with_borrow_mut(|kept| {
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, frames.clone());
    });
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
            Display, Len, Paint,
            select::{State, States},
            sheet::Module,
            tree::Node,
        },
        theme::colour,
    };

    static BUTTON: Module = Module::new("primitives/Button/Button.module.css");
    static NOTICE: Module = Module::new("primitives/Notice/Notice.module.css");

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
}
