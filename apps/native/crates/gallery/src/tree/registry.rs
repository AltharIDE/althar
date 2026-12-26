//! What draws what a story's tree names: each area registers its kit components, the CSS-module classes and the
//! local components its stories use, and any story drawn by hand (`stories/<area>/mod.rs`, `register`).

use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use gpui_kit::{AnyElement, App, Div, Window};

use super::props::Props;

/// How a component is made from a story's props: `build(props, window, cx)`, where `props` reads them
/// (`props.de::<KbdProps>()`, `props.node("icon")`, `props.children()`, `props.handler("onClick")`).
pub type Build = fn(&Props, &mut Window, &mut App) -> AnyElement;

/// What a CSS module's class sets on the element that has it: its declarations, as the module writes them, read as
/// an inline style is (`var(--token)` through the theme); or, for what declarations can't say, a function of the
/// element's div and its props.
#[derive(Clone, Copy)]
pub enum Class {
    Css(&'static str),
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    Style(fn(Div, &Props) -> Div),
}

/// Everything the gallery can draw beyond HTML.
#[derive(Default)]
pub struct Registry {
    components: HashMap<(&'static str, &'static str), Build>,
    locals: HashMap<(&'static str, &'static str), Build>,
    classes: HashMap<&'static str, Class>,
    within: HashMap<&'static str, &'static str>,
    stories: HashMap<&'static str, Build>,
    inline: HashSet<(&'static str, &'static str)>,
    over: HashSet<(&'static str, &'static str)>,
}

impl Registry {
    /// A kit component, by its module and its export: `registry.component("src/primitives/Kbd/Kbd.tsx", "Kbd", kbd)`.
    pub fn component(&mut self, module: &'static str, export: &'static str, build: Build) {
        self.components.insert((module, export), build);
    }

    /// A kit component whose root is inline-level on the web (`display: inline-flex` or `inline-block`, as a button's
    /// is): laid in a line where it sits in a block, as CSS lays it, as wide as it is, rather than filling the block as
    /// GPUI's block layout would.
    pub fn inline(&mut self, module: &'static str, export: &'static str) {
        self.inline.insert((module, export));
    }

    /// A kit component whose root is over all of what holds it (`position: absolute; inset: 0`): it takes no cell of a
    /// grid, which draws its cells itself.
    pub fn over(&mut self, module: &'static str, export: &'static str) {
        self.over.insert((module, export));
    }

    /// A story's own component (`"local": true`), by its stories file and its name: until one is registered, it is
    /// drawn from its first render, as the export followed it.
    pub fn local(&mut self, file: &'static str, name: &'static str, build: Build) {
        self.locals.insert((file, name), build);
    }

    /// What a class says of each element directly in it (`.face > div { height: 100% !important }`): over the element's own.
    pub fn within(&mut self, class: &'static str, css: &'static str) {
        self.within.insert(class, css);
    }

    /// A CSS module's class, by its file and name, as `className` names it in the export:
    /// `registry.class("src/foundations/Icon/Icon.stories.module.css#cell", "display: grid; gap: 6px")`.
    pub fn class(&mut self, class: &'static str, css: &'static str) {
        self.classes.insert(class, Class::Css(css));
    }

    /// A CSS module's class whose rules declarations can't say (a child's style, a state), as a function of the
    /// element's div.
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    pub fn class_with(&mut self, class: &'static str, style: fn(Div, &Props) -> Div) {
        self.classes.insert(class, Class::Style(style));
    }

    /// A story that can't be drawn from its data (a harness with state its play drives), by its id: `draw` is given
    /// the story's args (over its component's defaults) as its props, and draws what its render would, inside its
    /// decorators and frame as any story.
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    pub fn story(&mut self, id: &'static str, draw: Build) {
        self.stories.insert(id, draw);
    }

    pub fn component_of(&self, module: &str, export: &str) -> Option<Build> {
        self.components.get(&(module, export)).copied()
    }

    pub fn is_inline(&self, module: &str, export: &str) -> bool {
        self.inline.contains(&(module, export))
    }

    pub fn is_over(&self, module: &str, export: &str) -> bool {
        self.over.contains(&(module, export))
    }

    pub fn local_of(&self, file: &str, name: &str) -> Option<Build> {
        self.locals.get(&(file, name)).copied()
    }

    pub fn class_of(&self, class: &str) -> Option<Class> {
        self.classes.get(class).copied()
    }

    pub fn within_of(&self, class: &str) -> Option<&'static str> {
        self.within.get(class).copied()
    }

    pub fn story_of(&self, id: &str) -> Option<Build> {
        self.stories.get(id).copied()
    }
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// The gallery's registry: every area's, made the first time it's asked for.
pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| {
        let mut registry = Registry::default();
        crate::storybook::register(&mut registry);
        crate::stories::register(&mut registry);
        registry
    })
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AnyElement, App, IntoElement, Window, div};

    use super::{Class, Registry};
    use crate::tree::Props;

    fn nothing(_: &Props, _: &mut Window, _: &mut App) -> AnyElement {
        div().into_any_element()
    }

    #[test]
    fn finds_what_is_registered_by_its_keys() {
        let mut registry = Registry::default();
        registry.component("src/primitives/Kbd/Kbd.tsx", "Kbd", nothing);
        registry.local("src/board/Board/Board.stories.tsx", "MovingBoard", nothing);
        registry.class(
            "src/foundations/Icon/Icon.stories.module.css#cell",
            "display: grid",
        );
        registry.story("board-board--moving", nothing);

        assert!(
            registry
                .component_of("src/primitives/Kbd/Kbd.tsx", "Kbd")
                .is_some()
        );
        assert!(
            registry
                .component_of("src/primitives/Kbd/Kbd.tsx", "Other")
                .is_none()
        );
        assert!(
            registry
                .local_of("src/board/Board/Board.stories.tsx", "MovingBoard")
                .is_some()
        );
        assert!(
            registry
                .local_of("src/board/Other.stories.tsx", "MovingBoard")
                .is_none()
        );
        assert!(matches!(
            registry.class_of("src/foundations/Icon/Icon.stories.module.css#cell"),
            Some(Class::Css("display: grid"))
        ));
        assert!(registry.story_of("board-board--moving").is_some());
    }
}
