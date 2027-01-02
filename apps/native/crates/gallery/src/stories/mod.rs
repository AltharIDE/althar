//! Every story of the kit, drawn from the exported data (`crates/gallery/data`) through what each area registers here
//! (crates/kit/PORTING.md, "How the gallery draws a story"): `stories/<area>/mod.rs`'s `register`, and a module beside
//! it for each component (`stories/primitives/kbd.rs`).
//!
//! A story is ported when everything its tree names has something to draw it; [`lacks`] says what a story still lacks,
//! and `capture` draws only stories that lack nothing.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashSet},
    fmt,
    rc::Rc,
};

use althar_kit::Appearance;
use anyhow::Result;

use crate::{
    data::{Data, Element, ElementKind, Resolver, Story, Value},
    tree::{CallLog, Content, Counts, Drawing, Frame, Pseudo, Scope, registry},
};

pub mod foundations;
pub mod primitives;

#[cfg(feature = "board")]
pub mod board;
#[cfg(feature = "browser")]
pub mod browser;
#[cfg(feature = "chrome")]
pub mod chrome;
#[cfg(feature = "composer")]
pub mod composer;
#[cfg(feature = "coordinator")]
pub mod coordinator;
#[cfg(feature = "dock")]
pub mod dock;
#[cfg(feature = "files")]
pub mod files;
#[cfg(feature = "home")]
pub mod home;
#[cfg(feature = "outputs")]
pub mod outputs;
#[cfg(feature = "reads")]
pub mod reads;
#[cfg(feature = "screens")]
pub mod screens;
#[cfg(feature = "setup")]
pub mod setup;
#[cfg(feature = "thread")]
pub mod thread;

/// What an app the stories are drawn in is given before the first of them: what the kit asks of its host.
pub fn prepare(cx: &mut gpui_kit::App) {
    crate::storybook::pictures::serve(cx);
    #[cfg(feature = "reads")]
    reads::markdown::draw_diagrams(cx);
}

/// Every area's components, classes, local components and stories drawn by hand.
pub fn register(registry: &mut crate::tree::Registry) {
    primitives::register(registry);
    foundations::register(registry);
    #[cfg(feature = "reads")]
    reads::register(registry);
    #[cfg(feature = "files")]
    files::register(registry);
    #[cfg(feature = "thread")]
    thread::register(registry);
    #[cfg(feature = "composer")]
    composer::register(registry);
    #[cfg(feature = "coordinator")]
    coordinator::register(registry);
    #[cfg(feature = "board")]
    board::register(registry);
    #[cfg(feature = "dock")]
    dock::register(registry);
    #[cfg(feature = "home")]
    home::register(registry);
    #[cfg(feature = "outputs")]
    outputs::register(registry);
    #[cfg(feature = "browser")]
    browser::register(registry);
    #[cfg(feature = "chrome")]
    chrome::register(registry);
    #[cfg(feature = "setup")]
    setup::register(registry);
    #[cfg(feature = "screens")]
    screens::register(registry);
}

/// Whether `id` matches a `--stories` pattern, where `*` is any run of characters.
pub fn matches(pattern: &str, id: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == id,
        Some((head, rest)) => {
            let Some(tail) = id.strip_prefix(head) else {
                return false;
            };
            (0..=tail.len()).any(|skip| tail.is_char_boundary(skip) && matches(rest, &tail[skip..]))
        }
    }
}

/// Whether a pattern can match a story of `area`, whose ids all start `<area>-`: so a capture of one area reads that
/// area's file alone.
fn may_match(pattern: &str, area: &str) -> bool {
    let head = pattern.split('*').next().unwrap_or_default();
    let prefix = format!("{area}-");
    match pattern.contains('*') {
        true => head.starts_with(&prefix) || prefix.starts_with(head),
        false => pattern.starts_with(&prefix),
    }
}

/// The stories `patterns` match, area by area, in each area's order.
pub fn select(data: &Data, patterns: &[String]) -> Result<Vec<Rc<Story>>> {
    let mut selected = Vec::new();
    for area in data.area_names()? {
        if !patterns.iter().any(|pattern| may_match(pattern, &area)) {
            continue;
        }
        selected.extend(
            data.area(&area)?
                .stories
                .iter()
                .filter(|story| patterns.iter().any(|pattern| matches(pattern, &story.id)))
                .cloned(),
        );
    }
    Ok(selected)
}

/// Something a story names that the gallery can't draw yet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lack {
    /// A kit component no area registered: its export and module.
    Component(String, String),
    /// A story's own component with no builder and no first render: its name and file.
    Local(String, String),
    /// A CSS module's class no area registered.
    Class(String),
    /// An HTML or SVG element the gallery doesn't draw.
    Html(String),
    /// A declaration the gallery doesn't read.
    Css(String),
    /// A `parameters.pseudo` selector it can't match.
    Selector(String),
    /// A render that threw as it was exported.
    Thrown(String),
    /// Its values didn't resolve.
    Unresolved(String),
}

impl fmt::Display for Lack {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Lack::Component(name, module) => write!(formatter, "component {name} ({module})"),
            Lack::Local(name, file) => write!(formatter, "local {name} ({file})"),
            Lack::Class(class) => write!(formatter, "class {class}"),
            Lack::Html(tag) => write!(formatter, "html <{tag}>"),
            Lack::Css(declaration) => write!(formatter, "css {declaration}"),
            Lack::Selector(selector) => write!(formatter, "selector {selector}"),
            Lack::Thrown(thrown) => write!(formatter, "thrown: {thrown}"),
            Lack::Unresolved(why) => write!(formatter, "unresolved: {why}"),
        }
    }
}

/// A story's args (over its component's defaults), what it draws, and its decorators, resolved.
pub struct Resolved {
    pub args: Value,
    pub content: Content,
    pub decorators: Vec<Value>,
}

/// Resolves a story's values: its args over its component's literal defaults (a default written as code is the
/// component's own, as the port's struct has it), then its render (or its component given those args) and its
/// decorators, reading `$arg` from those args.
pub fn resolve(data: &Data, story: &Story) -> Result<Resolved> {
    let fixtures = Resolver::fixtures(data);
    let mut args: Vec<(Rc<str>, Value)> = Vec::new();
    if let Value::Object(defaults) = fixtures.value(&story.defaults)? {
        args.extend(
            defaults
                .iter()
                .filter(|(_, value)| !matches!(value, Value::Code(_)))
                .cloned(),
        );
    }
    if let Value::Object(own) = fixtures.value(&story.args)? {
        for (key, value) in own.iter() {
            match args.iter_mut().find(|(other, _)| other == key) {
                Some(slot) => slot.1 = value.clone(),
                None => args.push((key.clone(), value.clone())),
            }
        }
    }
    let args = Value::object(args);
    let resolver = Resolver::story(data, &args);
    let content = if let Some(draw) = registry().story_of(&story.id) {
        Content::Drawn(draw)
    } else if !story.render.is_null() {
        Content::Tree(resolver.value(&story.render)?)
    } else if let Some(component) = &story.component {
        Content::Tree(Value::Element(Rc::new(Element {
            name: component.name.clone(),
            kind: match &component.module {
                Some(module) => ElementKind::Component(module.clone()),
                // A component of the stories file: drawn by its local builder, or as its first render.
                None => ElementKind::Local(match story.renders.is_null() {
                    true => None,
                    false => Some(resolver.value(&story.renders)?),
                }),
            },
            props: args.clone(),
            display: component.display.clone(),
            placing: component.placing.clone(),
        })))
    } else {
        Content::Tree(Value::Null)
    };
    let decorators = story
        .decorators
        .iter()
        .map(|decorator| resolver.value(decorator))
        .collect::<Result<_>>()?;
    Ok(Resolved {
        args,
        content,
        decorators,
    })
}

/// The drawing of a story, in `appearance`, into `frame`.
pub fn drawing(
    data: &Data,
    story: &Story,
    frame: Frame,
    appearance: Appearance,
) -> Result<Drawing> {
    let Resolved {
        args,
        content,
        decorators,
    } = resolve(data, story)?;
    Ok(Drawing {
        id: story.id.as_str().into(),
        file: story.file.clone(),
        args,
        taken: (story.args.entries().unwrap_or_default().iter())
            .filter(|(_, value)| value.get("$undefined").is_some())
            .map(|(key, _)| key.clone())
            .collect(),
        content,
        decorators,
        frame,
        appearance,
        calls: CallLog::default(),
        pseudo: Pseudo::of(&story.parameters),
        counts: Rc::new(RefCell::new(Counts::default())),
        fields: RefCell::default(),
    })
}

/// What a story lacks to be drawn: nothing, when it is ported.
pub fn lacks(data: &Data, story: &Story) -> BTreeSet<Lack> {
    let mut lacks = BTreeSet::new();
    let frame = Frame {
        width: gpui_kit::px(868.),
        viewport: gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(900.)),
    };
    let drawing = match drawing(data, story, frame, Appearance::Light) {
        Ok(drawing) => Rc::new(drawing),
        Err(error) => {
            lacks.insert(Lack::Unresolved(format!("{error:#}")));
            return lacks;
        }
    };
    for selector in &drawing.pseudo.unread {
        lacks.insert(Lack::Selector(selector.clone()));
    }
    let root = Scope::root(drawing.clone());
    let mut walk = Walk {
        file: &story.file,
        lacks: &mut lacks,
        seen: HashSet::new(),
    };
    if let Content::Tree(tree) = &drawing.content {
        walk.value(tree, &root);
    }
    for decorator in &drawing.decorators {
        walk.value(decorator, &root);
    }
    lacks
}

/// A walk of a story's tree for what it lacks.
struct Walk<'a> {
    file: &'a str,
    lacks: &'a mut BTreeSet<Lack>,
    /// The shared values walked already (a fixture met again), by where they are.
    seen: HashSet<*const ()>,
}

impl Walk<'_> {
    fn value(&mut self, value: &Value, at: &Scope) {
        match value {
            Value::Array(items) => {
                if self.seen.insert(items.as_ptr().cast()) {
                    items.iter().for_each(|item| self.value(item, at));
                }
            }
            Value::Object(entries) => {
                if self.seen.insert(entries.as_ptr().cast()) {
                    entries.iter().for_each(|(_, item)| self.value(item, at));
                }
            }
            Value::Element(element) => self.element(element, at),
            Value::Instance(instance) => {
                if let Some(fields) = &instance.fields {
                    self.value(fields, at);
                }
            }
            Value::Thrown(thrown) => {
                self.lacks.insert(Lack::Thrown(thrown.to_string()));
            }
            _ => {}
        }
    }

    fn element(&mut self, element: &Element, at: &Scope) {
        match &element.kind {
            ElementKind::Html => {
                if !crate::tree::html::TAGS.contains(&&*element.name) {
                    self.lacks.insert(Lack::Html(element.name.to_string()));
                }
                let read = crate::tree::html::read(element, at);
                for unread in read.css.unread {
                    self.lacks.insert(Lack::Css(unread));
                }
                for class in read.unregistered {
                    self.lacks.insert(Lack::Class(class.to_string()));
                }
                let mut inner = at.clone();
                for (name, value) in read.css.vars {
                    inner = inner.with_var(name, value);
                }
                self.value(&element.props, &inner);
            }
            ElementKind::Component(module) => {
                if registry().component_of(module, &element.name).is_none() {
                    self.lacks.insert(Lack::Component(
                        element.name.to_string(),
                        module.to_string(),
                    ));
                }
                self.value(&element.props, at);
            }
            ElementKind::Local(renders) => {
                if registry().local_of(self.file, &element.name).is_some() {
                    self.value(&element.props, at);
                } else if let Some(renders) = renders {
                    self.value(renders, at);
                } else {
                    self.lacks
                        .insert(Lack::Local(element.name.to_string(), self.file.to_owned()));
                    self.value(&element.props, at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{lacks, matches, may_match, select};
    use crate::data::{ComponentRef, Data, Story, Value};

    #[test]
    fn matches_globs_as_the_web_capture_does() {
        assert!(matches("primitives-*", "primitives-kbd--all-states"));
        assert!(matches("*--all-states", "primitives-kbd--all-states"));
        assert!(matches(
            "primitives-kbd--all-states",
            "primitives-kbd--all-states"
        ));
        assert!(!matches("primitives-kbd", "primitives-kbd--all-states"));
        assert!(matches("*", "anything"));
        assert!(matches("p*-k*", "primitives-kbd--all-states"));
    }

    #[test]
    fn reads_only_the_areas_a_pattern_can_match() {
        assert!(may_match("primitives-kbd--*", "primitives"));
        assert!(!may_match("primitives-kbd--*", "thread"));
        assert!(may_match("*--all-states", "thread"));
        assert!(may_match("p*", "primitives"));
        assert!(!may_match("p*", "thread"));
        assert!(may_match("thread-turn--said", "thread"));
    }

    #[test]
    fn kbd_and_heading_lack_nothing() {
        let data = Data::new();
        let stories = select(
            &data,
            &["primitives-kbd--*".into(), "primitives-heading--*".into()],
        )
        .unwrap();
        assert_eq!(stories.len(), 2);
        for story in stories {
            assert_eq!(lacks(&data, &story), Default::default(), "{}", story.id);
        }
    }

    #[test]
    fn a_meta_component_the_export_did_not_follow_is_the_files_own() {
        let data = Data::new();
        let kbd = select(&data, &["primitives-kbd--*".into()])
            .unwrap()
            .remove(0);
        let story = Story {
            component: Some(ComponentRef {
                name: "Harness".into(),
                module: None,
                display: None,
                placing: None,
            }),
            render: Value::Null,
            renders: Value::Null,
            ..(*kbd).clone()
        };
        let lacking: Vec<String> = lacks(&data, &story)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            lacking,
            ["local Harness (src/primitives/Kbd/Kbd.stories.tsx)"]
        );
    }

    #[test]
    fn says_what_a_story_lacks() {
        let data = Data::new();
        let kbd = select(&data, &["primitives-kbd--*".into()])
            .unwrap()
            .remove(0);
        let render: Value = serde_json::from_str(
            r#"{ "$element": "div", "props": {
                   "className": "src/primitives/Kbd/Kbd.stories.module.css#nothing",
                   "style": { "mixBlendMode": "multiply" },
                   "children": [
                     { "$element": "marquee", "props": {} },
                     { "$element": "Nothing", "module": "src/primitives/Nothing/Nothing.tsx", "props": {} },
                     { "$element": "Row", "local": true, "props": {} }
                   ] } }"#,
        )
        .unwrap();
        let story = Story {
            render,
            ..(*kbd).clone()
        };
        let lacking: Vec<String> = lacks(&data, &story)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            lacking,
            [
                "component Nothing (src/primitives/Nothing/Nothing.tsx)",
                "local Row (src/primitives/Kbd/Kbd.stories.tsx)",
                "class src/primitives/Kbd/Kbd.stories.module.css#nothing",
                "html <marquee>",
                "css mix-blend-mode: multiply",
            ]
        );
    }
}
