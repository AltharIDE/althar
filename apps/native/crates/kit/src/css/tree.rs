//! The elements a part is made of, as the engine sees them while it resolves their styles: each with its tag, its
//! classes, attributes and states, its inline style, and its place among the others, which is all a selector reads
//! ([`super::select::Element`]).
//!
//! A tree is made afresh each time a part is drawn, top down ([`Tree::add`]), and thrown away once its elements are
//! GPUI's.

use std::cell::Cell;

use gpui_kit::SharedString;

use super::{
    resolve::Vars,
    select::{Element, State, States},
    sheet::Sheet,
};

/// The sheet number a global class is kept under (`.ch-root`, what a module reads with `:global()`).
pub const GLOBAL: u16 = u16::MAX;

/// An element of a [`Tree`].
#[derive(Default)]
pub struct Node {
    /// Its HTML tag, as the web kit renders it: `div`, `button`, `span`.
    pub tag: SharedString,
    /// Its classes, each with its module's number ([`Sheet::id`]), or [`GLOBAL`].
    pub classes: Vec<(u16, &'static str)>,
    pub attrs: Vec<(SharedString, SharedString)>,
    pub states: States,
    /// Its inline style: declarations as CSS writes them, over every rule's but an `!important` one.
    pub inline: Vec<(SharedString, SharedString)>,
    /// Whether it holds text of its own, for `:empty`.
    pub has_text: bool,
    /// Its size, where it is a container whose size is known (`container-type`), and its `container-name`.
    pub container: Option<(Option<SharedString>, (f32, f32))>,
    /// The states a selector asked of it: those that matter to how it, or something under it, looks.
    pub asked: Cell<u16>,
    /// The modules whose classes it or an element above it has: those whose rules can reach it.
    pub scope: Vec<u16>,
    /// The custom properties it and those above it set, once its style is resolved.
    pub vars: Vars,
    /// Its colour, its own or the one it inherits, once its style is resolved: `currentColor` to it and, until they
    /// set their own, to what is under it.
    pub colour: Option<gpui_kit::Hsla>,
    pub parent: Option<u32>,
    pub prev: Option<u32>,
    pub next: Option<u32>,
    pub first_child: Option<u32>,
    pub last_child: Option<u32>,
}

impl Node {
    pub fn new(tag: impl Into<SharedString>) -> Node {
        Node {
            tag: tag.into(),
            ..Node::default()
        }
    }

    /// Adds the class `name` of `sheet`, and what it `composes`.
    pub fn class(&mut self, sheet: &'static Sheet, name: &'static str) {
        if self.classes.contains(&(sheet.id, name)) {
            return;
        }
        self.classes.push((sheet.id, name));
        for (class, path, composed) in &sheet.composes {
            if *class == name
                && let Some(other) = super::sheet::sheet(path)
            {
                self.class(other, composed);
            }
        }
    }

    pub fn attr(&self, name: &str) -> Option<&SharedString> {
        self.attrs
            .iter()
            .rev()
            .find(|(own, _)| own.as_ref() == name)
            .map(|(_, value)| value)
    }
}

/// The elements of a part being drawn.
#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    /// Adds `node` as the last child of `parent`; its number.
    pub fn add(&mut self, parent: Option<u32>, mut node: Node) -> u32 {
        let id = self.nodes.len() as u32;
        node.parent = parent;
        node.scope =
            parent.map_or_else(Vec::new, |parent| self.nodes[parent as usize].scope.clone());
        for (sheet, _) in &node.classes {
            if *sheet != GLOBAL && !node.scope.contains(sheet) {
                node.scope.push(*sheet);
            }
        }
        if let Some(parent) = parent {
            let above = &mut self.nodes[parent as usize];
            node.prev = above.last_child;
            above.last_child = Some(id);
            if above.first_child.is_none() {
                above.first_child = Some(id);
            }
            if let Some(prev) = node.prev {
                self.nodes[prev as usize].next = Some(id);
            }
        }
        self.nodes.push(node);
        id
    }

    /// Keeps what `node`'s resolved style ([`super::resolve::resolve`]) leaves for what is under it: the custom
    /// properties in reach there, and its colour.
    pub fn settle(&mut self, node: u32, css: &super::Css, vars: Vars) {
        let inherited = self.nodes[node as usize]
            .parent
            .and_then(|parent| self.nodes[parent as usize].colour);
        let node = &mut self.nodes[node as usize];
        node.vars = vars;
        node.colour = css.colour.or(inherited);
    }

    pub fn at(&self, node: u32) -> At<'_> {
        At { tree: self, node }
    }

    pub fn node(&self, node: u32) -> &Node {
        &self.nodes[node as usize]
    }
}

/// An element of a tree, as a selector reads it.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub tree: &'a Tree,
    pub node: u32,
}

impl<'a> At<'a> {
    fn own(self) -> &'a Node {
        &self.tree.nodes[self.node as usize]
    }

    fn to(self, node: Option<u32>) -> Option<At<'a>> {
        node.map(|node| At {
            tree: self.tree,
            node,
        })
    }
}

impl<'a> Element<'a> for At<'a> {
    fn tag(self) -> &'a str {
        &self.own().tag
    }

    fn class(self, sheet: u16, name: &str) -> bool {
        self.own()
            .classes
            .iter()
            .any(|(of, own)| *of == sheet && *own == name)
    }

    fn global(self, name: &str) -> bool {
        self.class(GLOBAL, name)
    }

    fn id(self) -> Option<&'a str> {
        self.attr("id")
    }

    fn attr(self, name: &str) -> Option<&'a str> {
        let own = self.own();
        match own.attr(name) {
            Some(value) => Some(value.as_ref()),
            // An element given a class has the attribute, as `[class]` and `:not([class])` read it; its classes are
            // its module's, under names of their own, so only that it is there is read.
            None if name == "class" && !own.classes.is_empty() => Some(""),
            None => None,
        }
    }

    fn state(self, state: State) -> bool {
        let own = self.own();
        own.asked.set(own.asked.get() | state as u16);
        own.states.has(state)
    }

    fn parent(self) -> Option<Self> {
        self.to(self.own().parent)
    }

    fn prev(self) -> Option<Self> {
        self.to(self.own().prev)
    }

    fn next(self) -> Option<Self> {
        self.to(self.own().next)
    }

    fn first_child(self) -> Option<Self> {
        self.to(self.own().first_child)
    }

    fn same(self, other: Self) -> bool {
        self.node == other.node
    }

    fn empty(self) -> bool {
        let own = self.own();
        own.first_child.is_none() && !own.has_text
    }
}
