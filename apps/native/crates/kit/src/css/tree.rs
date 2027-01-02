//! The elements a part is made of, as the engine sees them while it resolves their styles: each with its tag, its
//! classes, attributes and states, its inline style, and its place among the others, which is all a selector reads
//! ([`super::select::Element`]).
//!
//! A tree is made afresh each time a part is drawn, top down ([`Tree::add`]), and thrown away once its elements are
//! GPUI's. A part drawn inside another's foreign element (a component given to [`super::El::element`]) has a tree
//! [`Tree::within`] the other's: its first element stands in the foreign element's place, among the other's siblings
//! and under its ancestors, as the web's DOM has it.

use std::{
    cell::{Cell, OnceCell},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use gpui_kit::SharedString;

use super::{
    resolve::Vars,
    select::{Element, State, States},
    sheet::Sheet,
    value::Display,
};

/// The sheet number a global class is kept under (`.ch-root`, what a module reads with `:global()`).
pub const GLOBAL: u16 = u16::MAX;

/// How large a container was the last time it was measured.
pub type LastSize = Cell<(f32, f32)>;

/// An element of a [`Tree`].
#[derive(Default)]
pub struct Node {
    /// Its HTML tag, as the web kit renders it: `div`, `button`, `span`.
    pub tag: SharedString,
    /// Its classes, each with its module's number ([`Sheet::id`]), or [`GLOBAL`].
    pub classes: Vec<(u16, &'static str)>,
    /// Those of them that change nothing of a part drawn in it, by which no part is drawn anew ([`super::El::class_aside`]).
    pub aside: Vec<(u16, &'static str)>,
    pub attrs: Vec<(SharedString, SharedString)>,
    pub states: States,
    /// Its inline style: declarations as CSS writes them, over every rule's but an `!important` one.
    pub inline: Vec<(SharedString, SharedString)>,
    /// Whether the entrances of it and of what is under it end as they come in ([`super::El::settled`]).
    pub settled: bool,
    /// Whether what is drawn in it is told nothing of the states of what it stands in, nor of what is beside that
    /// ([`super::El::element_quiet`]).
    pub quiet: bool,
    /// Whether it holds text of its own, for `:empty`.
    pub has_text: bool,
    /// Its size, where it is a container whose size is known (`container-type`), and its `container-name`: the size as it is
    /// last measured, for what is drawn in it without it being drawn again.
    pub container: Option<(Option<SharedString>, Rc<LastSize>)>,
    /// Whether its height is a container's too (`container-type: size`): what `cqh` is a share of.
    pub container_block: bool,
    /// The states a selector asked of it: those that matter to how it, or something under it, looks.
    pub asked: Cell<u16>,
    /// The modules whose classes it or an element above it has: those whose rules can reach it.
    pub scope: Vec<u16>,
    /// The custom properties it and those above it set, once its style is resolved.
    pub vars: Vars,
    /// Its colour, its own or the one it inherits, once its style is resolved: `currentColor` to it and, until they
    /// set their own, to what is under it.
    pub colour: Option<gpui_kit::Hsla>,
    /// Its corners, once its style is resolved, for what is under it that inherits them.
    pub radius: [Option<super::Len>; 4],
    /// Whether it lays its children out as its items (`display: flex`, `grid`), once its style is resolved: one that is
    /// inline-level is an item as any other is.
    pub items: bool,
    pub parent: Option<u32>,
    pub prev: Option<u32>,
    pub next: Option<u32>,
    pub first_child: Option<u32>,
    pub last_child: Option<u32>,
    /// How many siblings stand before it and after it that aren't in its tree ([`super::El::among`]).
    pub unseen: (u16, u16),
    /// What a component drew in its place, a foreign element's: what those after it read of it.
    pub worn: OnceCell<Rc<Worn>>,
}

/// The properties of an inline style that say where a box is and what it holds, how large it is, how it fades, and where its
/// background is laid: its own, inherited by nothing.
const OWN: [&str; 24] = [
    "background-position",
    "background-size",
    "bottom",
    "flex",
    "flex-basis",
    "grid-template-columns",
    "grid-template-rows",
    "height",
    "inset",
    "justify-content",
    "left",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-top",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "opacity",
    "right",
    "top",
    "transform",
    "width",
];

/// What the first element of a component is, as it is drawn in a foreign element's place ([`Tree::stand`]).
#[derive(Hash)]
pub struct Worn {
    tag: SharedString,
    classes: Vec<(u16, &'static str)>,
    attrs: Vec<(SharedString, SharedString)>,
}

impl Node {
    /// Hashes what it is to a selector: to one after it, with what a component drew in its place.
    fn seen(&self, drawn: bool, hasher: &mut impl Hasher) {
        self.seen_by(drawn, self.states, hasher);
    }

    /// The same, in `states`.
    fn seen_by(&self, drawn: bool, states: States, hasher: &mut impl Hasher) {
        self.tag.hash(hasher);
        for class in self.classes.iter().filter(|one| !self.aside.contains(one)) {
            class.hash(hasher);
        }
        self.attrs.hash(hasher);
        // Where it is and how large, and how it fades, are its own box's: nothing under it or beside it reads them but as it is
        // laid out, and they may change each frame.
        for (name, value) in &self.inline {
            if !OWN.contains(&&**name) {
                (name, value).hash(hasher);
            }
        }
        if drawn {
            self.worn.get().hash(hasher);
        }
        (states, self.settled, self.has_text, self.container_block).hash(hasher);
        if let Some((name, size)) = &self.container {
            name.hash(hasher);
            super::resolve::as_container(&self.classes, size.get(), hasher);
        }
    }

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
    /// Its own elements: in a tree [`Tree::within`] another, numbered from where the other's end, but for the first,
    /// which has the number of the element it stands in place of.
    pub nodes: Vec<Node>,
    /// The tree of the part it is drawn inside, whose elements are numbered below `base`.
    outer: Option<Rc<Tree>>,
    base: u32,
    /// The element of `outer` its first element stands in place of.
    slot: Option<u32>,
    /// Which tree it is, as what is recorded of a frame names it.
    pub id: TreeId,
}

/// A number no other tree of the thread has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeId(pub usize);

impl Default for TreeId {
    fn default() -> TreeId {
        thread_local! {
            static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }
        MADE.set(MADE.get() + 1);
        TreeId(MADE.get())
    }
}

/// How far from its parent's last an element can be for a rule of the kit's to tell (`:nth-last-child(2)`), and one more.
const FROM_THE_END: usize = 2;

impl Tree {
    /// Which of its list's items `node` is: on from the last before it that says which it is (`<li value>`), else counted
    /// from the list's `start` (`<ol start>`), or from 1.
    pub fn ordinal(&self, node: u32) -> usize {
        let mut before = 0;
        for at in std::iter::successors(Some(node), |at| self.node(*at).prev) {
            let item = self.node(at);
            if &*item.tag != "li" {
                continue;
            }
            if let Some(value) = item
                .attr("value")
                .and_then(|value| value.parse::<usize>().ok())
            {
                return value + before;
            }
            before += 1;
        }
        let start = (self.node(node).parent).and_then(|list| self.node(list).attr("start"));
        let first: usize = start.and_then(|start| start.parse().ok()).unwrap_or(1);
        first + before.saturating_sub(1)
    }

    /// Whether `node`, or an element above it, is settled.
    pub fn settled(&self, node: u32) -> bool {
        std::iter::successors(Some(node), |at| self.node(*at).parent)
            .any(|at| self.node(at).settled)
    }

    /// A tree drawn inside `outer`'s element `slot` (a foreign element's place among its siblings), whose first
    /// element ([`Tree::stand`]) stands where that one does.
    pub fn within(outer: Rc<Tree>, slot: u32) -> Tree {
        Tree {
            nodes: Vec::new(),
            base: outer.end(),
            outer: Some(outer),
            slot: Some(slot),
            id: TreeId::default(),
        }
    }

    /// A tree drawn inside an element of `outer` that a component stands for (`El::styling`), whose first element
    /// ([`Tree::hang`]) is under that one.
    pub fn beneath(outer: Rc<Tree>) -> Tree {
        Tree {
            nodes: Vec::new(),
            base: outer.end(),
            outer: Some(outer),
            slot: None,
            id: TreeId::default(),
        }
    }

    /// What an element is known by in every tree that sees it: the tree that made it, and its number there. What stands
    /// in an element's place is known as that element is.
    pub fn key_of(&self, node: u32) -> (usize, u32) {
        match (&self.outer, self.slot == Some(node) || node < self.base) {
            (Some(outer), true) => outer.key_of(node),
            _ => (self.id.0, node),
        }
    }

    /// The number the next element added would have.
    fn end(&self) -> u32 {
        self.base + self.nodes.len() as u32
    }

    /// Where the element numbered `node` is kept: among its own, or the outer tree's number.
    fn local(&self, node: u32) -> Result<usize, u32> {
        if self.slot == Some(node) && !self.nodes.is_empty() {
            return Ok(0);
        }
        match node.checked_sub(self.base) {
            Some(own) => Ok(own as usize),
            None => Err(node),
        }
    }

    /// One of its own elements, to change; never one of the tree it is drawn inside.
    pub fn node_mut(&mut self, node: u32) -> &mut Node {
        match self.local(node) {
            Ok(own) => &mut self.nodes[own],
            Err(_) => panic!("element {node} is of the tree this one is drawn inside"),
        }
    }

    /// Adds `node` as the last child of `parent`; its number.
    pub fn add(&mut self, parent: Option<u32>, mut node: Node) -> u32 {
        let id = self.end();
        node.parent = parent;
        node.scope = parent.map_or_else(Vec::new, |parent| self.node(parent).scope.clone());
        for (sheet, _) in &node.classes {
            if *sheet != GLOBAL && !node.scope.contains(sheet) {
                node.scope.push(*sheet);
            }
        }
        if let Some(parent) = parent {
            let above = self.node_mut(parent);
            node.prev = above.last_child;
            above.last_child = Some(id);
            if above.first_child.is_none() {
                above.first_child = Some(id);
            }
            if let Some(prev) = node.prev {
                self.node_mut(prev).next = Some(id);
            }
        }
        self.nodes.push(node);
        id
    }

    /// Puts `node` in the place of the element of the outer tree this one is [`Tree::within`]: under its parent,
    /// between its siblings, as the first of this tree's own. Its number, the same as that element's.
    pub fn stand(&mut self, mut node: Node) -> u32 {
        let (Some(outer), Some(slot)) = (&self.outer, self.slot) else {
            panic!("a tree stands in an element's place only within another");
        };
        assert!(self.nodes.is_empty(), "only a tree's first element stands");
        let place = outer.node(slot);
        node.parent = place.parent;
        node.prev = place.prev;
        node.next = place.next;
        node.scope = place
            .parent
            .map_or_else(Vec::new, |parent| outer.node(parent).scope.clone());
        for (sheet, _) in &node.classes {
            if *sheet != GLOBAL && !node.scope.contains(sheet) {
                node.scope.push(*sheet);
            }
        }
        // Its siblings before it are drawn, and those after it are yet to be: they read it here.
        if place.next.is_some() {
            place.worn.get_or_init(|| {
                Rc::new(Worn {
                    tag: node.tag.clone(),
                    classes: node.classes.clone(),
                    attrs: node.attrs.clone(),
                })
            });
        }
        self.nodes.push(node);
        // Its own number stays unused: what is above and beside it knows it by the slot's.
        slot
    }

    /// Adds `node` under `parent`, an element of the tree this one is drawn inside ([`Tree::beneath`]), which
    /// doesn't know it: selectors see the elements above it, their classes and their custom properties, and it is
    /// the only child of its parent they see. Its number.
    pub fn hang(&mut self, parent: u32, mut node: Node) -> u32 {
        let id = self.end();
        node.parent = Some(parent);
        node.scope = self.node(parent).scope.clone();
        for (sheet, _) in &node.classes {
            if *sheet != GLOBAL && !node.scope.contains(sheet) {
                node.scope.push(*sheet);
            }
        }
        self.nodes.push(node);
        id
    }

    /// Keeps what `node`'s resolved style ([`super::resolve::resolve`]) leaves for what is under it: the custom
    /// properties in reach there, its colour, and whether they are its items.
    pub fn settle(&mut self, node: u32, css: &super::Css, vars: Vars) {
        let inherited = self
            .node(node)
            .parent
            .and_then(|parent| self.node(parent).colour);
        let node = self.node_mut(node);
        node.vars = vars;
        node.colour = css.colour.or(inherited);
        node.radius = css.radius;
        node.items = matches!(
            css.display,
            Some(Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
        );
    }

    pub fn at(&self, node: u32) -> At<'_> {
        At { tree: self, node }
    }

    /// Hashes what a selector, or a style inherited, can read from `node`'s place: it and each element above it as it is,
    /// with those beside each. What a component drew in a place is told of those before alone: those after are yet to be
    /// drawn the first time, and are no other to what stands here once they are.
    pub(super) fn stands(&self, node: u32, hasher: &mut impl Hasher) {
        let nearest = self.node(node).parent.map(|parent| self.node(parent));
        if let Some(parent) = nearest {
            // A share of a part's corners, or a colour, is itself however it was come to.
            format!("{:?} {:?}", parent.colour, parent.radius).hash(hasher);
            (parent.vars.hash(), parent.items).hash(hasher);
        }
        let mut quiet = false;
        for at in std::iter::successors(Some(node), |at| self.node(*at).parent) {
            if quiet {
                self.node(at).seen_by(false, States::default(), hasher);
                continue;
            }
            quiet = self.node(at).quiet;
            self.node(at).seen(false, hasher);
            let beside = |way: fn(&Node) -> Option<u32>, drawn, most, hasher: &mut dyn Hasher| {
                let mut count = 0u32;
                let all = std::iter::successors(way(self.node(at)), |at| way(self.node(*at)));
                for at in all.take(most) {
                    // How many are beside it, and what the nearest are: no rule of the kit's asks more of one further off.
                    if count < 2 {
                        let mut own = DefaultHasher::new();
                        self.node(at).seen(drawn, &mut own);
                        hasher.write_u64(own.finish());
                    }
                    count += 1;
                }
                hasher.write_u32(count);
            };
            beside(|node| node.prev, true, usize::MAX, hasher);
            // Nor how many are after it, past the last few ([`FROM_THE_END`]): a row joining a long list is no other to
            // those far above it.
            beside(|node| node.next, false, FROM_THE_END, hasher);
        }
    }

    pub fn node(&self, node: u32) -> &Node {
        match self.local(node) {
            Ok(own) => &self.nodes[own],
            Err(node) => match &self.outer {
                Some(outer) => outer.node(node),
                None => panic!("no element {node}"),
            },
        }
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
        self.tree.node(self.node)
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
        let own = self.own();
        match own.worn.get() {
            Some(worn) if own.tag.is_empty() => &worn.tag,
            _ => &own.tag,
        }
    }

    fn class(self, sheet: u16, name: &str) -> bool {
        let own = self.own();
        let worn = own.worn.get().map_or(&[][..], |worn| &worn.classes);
        (own.classes.iter().chain(worn)).any(|(of, own)| *of == sheet && *own == name)
    }

    fn global(self, name: &str) -> bool {
        self.class(GLOBAL, name)
    }

    fn id(self) -> Option<&'a str> {
        self.attr("id")
    }

    fn attr(self, name: &str) -> Option<&'a str> {
        let own = self.own();
        let worn = || {
            let attrs = &own.worn.get()?.attrs;
            (attrs.iter().rev())
                .find(|(own, _)| own.as_ref() == name)
                .map(|(_, value)| value)
        };
        match own.attr(name).or_else(worn) {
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

    fn unseen(self, after: bool) -> i32 {
        let (before, behind) = self.own().unseen;
        i32::from(if after { behind } else { before })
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A row that joins a long list is no other to those far above it, which are drawn as they were; it is to those a rule
    /// can tell from the end.
    #[test]
    fn stands_as_it_did_while_a_list_grows_far_after_it() {
        let stood = |rows: usize| {
            let mut tree = Tree::default();
            let list = tree.add(None, Node::new("ol"));
            let rows: Vec<u32> = (0..rows)
                .map(|_| tree.add(Some(list), Node::new("li")))
                .collect();
            rows.iter()
                .map(|row| {
                    let mut hasher = DefaultHasher::new();
                    tree.stands(*row, &mut hasher);
                    hasher.finish()
                })
                .collect::<Vec<_>>()
        };
        let (was, now) = (stood(10), stood(11));
        let same: Vec<bool> = was.iter().zip(&now).map(|(was, now)| was == now).collect();
        assert_eq!(same, [[true; 8].as_slice(), &[false; 2]].concat());
        // No rule asks more.
        for (at, _) in include_str!("compiled.txt").match_indices(":nth-last") {
            let rule = &include_str!("compiled.txt")[at..][..20];
            assert!(rule.starts_with(":nth-last-child(2)"), "{rule}");
        }
    }

    /// The words of a message are the same whether the pointer is over their turn or not, and whatever comes after what they are in;
    /// and others where that wears another class, as one opened does, or beside one that isn't quiet.
    #[test]
    fn what_is_quiet_stands_as_it_did_whatever_is_pointed_at_around_it() {
        let stood = |quiet: bool, hovered: bool, after: bool, open: &'static str| {
            let mut tree = Tree::default();
            let mut turn = Node::new("article");
            turn.states = States(u16::from(hovered));
            let turn = tree.add(None, turn);
            let mut work = Node::new("div");
            work.attrs.push(("data-state".into(), open.into()));
            let work = tree.add(Some(turn), work);
            if after {
                tree.add(Some(turn), Node::new("p"));
            }
            let mut words = Node::new("");
            words.quiet = quiet;
            let words = tree.add(Some(work), words);
            let mut hasher = DefaultHasher::new();
            tree.stands(words, &mut hasher);
            hasher.finish()
        };
        let still = stood(true, false, false, "open");
        assert_eq!(still, stood(true, true, false, "open"));
        assert_eq!(still, stood(true, false, true, "open"));
        assert_ne!(still, stood(true, false, false, "closed"));
        let heard = stood(false, false, false, "open");
        assert_ne!(heard, stood(false, true, false, "open"));
        assert_ne!(heard, stood(false, false, true, "open"));
    }

    /// A list that goes on from another is numbered from where it says it starts, as a markdown list from `3.` is.
    #[test]
    fn a_list_counts_from_its_start() {
        let mut tree = Tree::default();
        let mut later = Node::new("ol");
        later.attrs.push(("start".into(), "3".into()));
        for (list, first) in [(Node::new("ol"), 1), (later, 3)] {
            let list = tree.add(None, list);
            let items = [0, 1].map(|_| tree.add(Some(list), Node::new("li")));
            assert_eq!(items.map(|item| tree.ordinal(item)), [first, first + 1]);
            // One that says which it is, those before it not drawn, and what follows it.
            let mut told = Node::new("li");
            told.attrs.push(("value".into(), "90".into()));
            let told = tree.add(Some(list), told);
            let next = tree.add(Some(list), Node::new("li"));
            assert_eq!([tree.ordinal(told), tree.ordinal(next)], [90, 91]);
        }
    }

    /// What a component drew in its place is read by what comes after it: a conversation's parts are spaced by the
    /// `data-rhythm` of the one before, each a component's own.
    #[test]
    fn what_a_component_drew_is_seen_by_those_after_it() {
        let mut outer = Tree::default();
        let root = outer.add(None, Node::new("div"));
        let before = outer.add(Some(root), Node::new(""));
        let after = outer.add(Some(root), Node::new(""));
        let outer = Rc::new(outer);
        let mut fold = Node::new("section");
        fold.attrs.push(("data-rhythm".into(), "fold".into()));
        fold.classes.push((GLOBAL, "line"));
        Tree::within(outer.clone(), before).stand(fold);
        let mut inner = Tree::within(outer, after);
        let stood = inner.stand(Node::new("p"));
        let prev = inner.at(stood).prev().expect("the one before");
        assert_eq!(prev.tag(), "section");
        assert_eq!(prev.attr("data-rhythm"), Some("fold"));
        assert!(prev.global("line"));
        assert_eq!(prev.attr("title"), None);
    }

    /// A tree within another's element stands its first element in that one's place: its parent's child between its
    /// siblings, as selectors read them; what is added under it is its own.
    #[test]
    fn stands_in_the_place_of_a_foreign_element() {
        let mut outer = Tree::default();
        let root = outer.add(None, Node::new("div"));
        let first = outer.add(Some(root), Node::new("p"));
        let slot = outer.add(Some(root), Node::new(""));
        let last = outer.add(Some(root), Node::new("p"));
        let mut inner = Tree::within(Rc::new(outer), slot);
        let stood = inner.stand(Node::new("section"));
        let child = inner.add(Some(stood), Node::new("span"));
        assert_eq!(stood, slot);
        let at = inner.at(stood);
        assert_eq!(at.tag(), "section");
        assert_eq!(at.prev().map(|prev| prev.node), Some(first));
        assert_eq!(at.next().map(|next| next.node), Some(last));
        assert_eq!(at.parent().map(|parent| parent.node), Some(root));
        assert_eq!(
            inner.at(last).prev().map(|prev| prev.tag()),
            Some("section")
        );
        assert_eq!(
            inner
                .at(root)
                .first_child()
                .and_then(|one| one.next())
                .map(|one| one.tag()),
            Some("section")
        );
        assert!(child > last);
        assert_eq!(
            inner.at(stood).first_child().map(|one| one.tag()),
            Some("span")
        );
        assert!(!inner.at(stood).empty());
    }
}
