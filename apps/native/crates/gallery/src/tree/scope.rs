//! Where a node is drawn: the story it is in, and what it inherits from the elements above it that CSS passes down and
//! GPUI's text style doesn't (custom properties, `text-transform`, the `data-*` attributes a part reads from its
//! host), and where a decorator's `$story` goes.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use althar_kit::{Appearance, text::Case};
use gpui_kit::{ElementId, Pixels, SharedString, Size};

use super::{CallLog, Counts, Pseudo, registry::Build};
use crate::data::Value;

/// What a story is drawn into.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// How wide the frame lets the story be: the viewport, less the layout's padding.
    pub width: Pixels,
    /// The viewport, for `vw` and `vh`.
    pub viewport: Size<Pixels>,
}

/// What a story draws where no decorator is: its render's tree, or a hand-drawn story's builder.
pub enum Content {
    Tree(Value),
    Drawn(Build),
}

/// What everything drawn for one story shares.
pub struct Drawing {
    pub id: Rc<str>,
    /// The story's file, by which its local components are found.
    pub file: Rc<str>,
    /// Its args, over its component's defaults.
    pub args: Value,
    /// The args it sets to `undefined`: what it takes from a component of its own that would have it otherwise.
    pub taken: Vec<Rc<str>>,
    pub content: Content,
    /// Its decorators, the innermost first.
    pub decorators: Vec<Value>,
    pub frame: Frame,
    pub appearance: Appearance,
    pub calls: CallLog,
    pub pseudo: Pseudo,
    pub counts: Rc<RefCell<Counts>>,
    /// The focus of its plain fields (`<input aria-label="Note" />`), by their names, where a component of it gives
    /// one focus.
    pub fields: RefCell<HashMap<Rc<str>, gpui_kit::FocusHandle>>,
}

/// What a `$story` draws where it is: the story itself, or the decorator inside the one it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Content,
    Decorator(usize),
}

/// A custom property or an attribute set above, and those above it.
struct Inherited {
    name: Rc<str>,
    value: Rc<str>,
    up: Option<Rc<Inherited>>,
}

fn find(mut at: &Option<Rc<Inherited>>, name: &str) -> Option<Rc<str>> {
    while let Some(here) = at {
        if &*here.name == name {
            return Some(here.value.clone());
        }
        at = &here.up;
    }
    None
}

/// Where a node is drawn. Cheap to clone.
#[derive(Clone)]
pub struct Scope(Rc<At>);

#[derive(Clone)]
struct At {
    drawing: Rc<Drawing>,
    /// Its place in the story's tree, from its root: what its element ids are made from.
    path: SharedString,
    vars: Option<Rc<Inherited>>,
    attrs: Option<Rc<Inherited>>,
    case: Option<Case>,
    slot: Slot,
    /// Whether the gallery lays out what is drawn here among its siblings (it is an HTML element's child, or a frame's
    /// of the gallery's own), rather than a kit component it was given to.
    placed: bool,
}

impl Scope {
    /// The story's root: under all its decorators.
    pub fn root(drawing: Rc<Drawing>) -> Scope {
        let slot = match drawing.decorators.len() {
            0 => Slot::Content,
            count => Slot::Decorator(count - 1),
        };
        Scope(Rc::new(At {
            drawing,
            path: "story".into(),
            vars: None,
            attrs: None,
            case: None,
            slot,
            placed: true,
        }))
    }

    pub fn drawing(&self) -> &Rc<Drawing> {
        &self.0.drawing
    }

    pub fn path(&self) -> &SharedString {
        &self.0.path
    }

    /// An id for what is drawn here, the same from frame to frame.
    pub fn id(&self) -> ElementId {
        ElementId::Name(self.0.path.clone())
    }

    /// A place inside this one.
    pub fn child(&self, step: impl std::fmt::Display) -> Scope {
        self.with(|at| at.path = format!("{}.{step}", at.path).into())
    }

    /// A custom property (`--measure`) set above, as written.
    pub fn var(&self, name: &str) -> Option<Rc<str>> {
        find(&self.0.vars, name)
    }

    /// An attribute an element above set for what it holds to read, as `[data-term='dark'] .term` does.
    pub fn attr(&self, name: &str) -> Option<Rc<str>> {
        find(&self.0.attrs, name)
    }

    /// The `text-transform` the words here are drawn in.
    pub fn case(&self) -> Option<Case> {
        self.0.case
    }

    pub fn slot(&self) -> Slot {
        self.0.slot
    }

    /// Whether the gallery lays out what is drawn here: see [`Scope::with_placed`].
    pub fn placed(&self) -> bool {
        self.0.placed
    }

    /// Here, laid out by the gallery among its siblings (`true`: an HTML element's children, a frame's), or by the kit
    /// component it is given to (`false`), which lays it out as GPUI does, without CSS's inline level.
    pub fn with_placed(&self, placed: bool) -> Scope {
        self.with(|at| at.placed = placed)
    }

    pub fn with_var(&self, name: Rc<str>, value: Rc<str>) -> Scope {
        self.with(|at| {
            at.vars = Some(Rc::new(Inherited {
                name,
                value,
                up: at.vars.take(),
            }))
        })
    }

    pub fn with_attr(&self, name: Rc<str>, value: Rc<str>) -> Scope {
        self.with(|at| {
            at.attrs = Some(Rc::new(Inherited {
                name,
                value,
                up: at.attrs.take(),
            }))
        })
    }

    pub fn with_case(&self, case: Option<Case>) -> Scope {
        self.with(|at| at.case = case)
    }

    pub fn with_slot(&self, slot: Slot) -> Scope {
        self.with(|at| at.slot = slot)
    }

    fn with(&self, change: impl FnOnce(&mut At)) -> Scope {
        let mut at = (*self.0).clone();
        change(&mut at);
        Scope(Rc::new(at))
    }
}
