//! `thread/Workbench`: the conversation's right side: one column for what opens beside the thread, whatever it is (a
//! document a lead wrote, a file an agent named), one at a time, beside the thread and never over it. It is raised
//! off the page in the page's own tone, and as wide as the person drags its edge; the width is the host's to keep.
//! What opens from inside it goes on top of what was there, which stays under it, hidden, until Back.
//!
//! Its width is the host's: the host gives it as the column's own size (this part takes none, as the web's takes it
//! only for the handle's value).

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{Edge, ResizeHandle, ResizeHandleProps},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::part::{Held, IntoEl, holding};

static STYLES: Module = Module::new("thread/Workbench/Workbench.module.css");

type OnWidth = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The conversation's right side.
#[derive(IntoElement)]
pub struct Workbench {
    id: ElementId,
    children: Vec<Held>,
    width: f32,
    min: f32,
    max: f32,
    on_width: Option<OnWidth>,
    on_commit: Option<OnWidth>,
    on_reset: Option<Then>,
    edge: Edge,
    label: Option<SharedString>,
}

impl Workbench {
    /// `width` is its width now, in px, as the host keeps it, between `min` and `max`, the widest it may be.
    pub fn new(id: impl Into<ElementId>, width: f32, min: f32, max: f32) -> Workbench {
        Workbench {
            id: id.into(),
            children: Vec::new(),
            width,
            min,
            max,
            on_width: None,
            on_commit: None,
            on_reset: None,
            edge: Edge::Start,
            label: None,
        }
    }

    /// What is open on it: a side panel, with what it was opened from under it, hidden.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> Workbench {
        self.children.extend(held);
        self
    }

    pub fn on_width(mut self, on: impl Fn(f32, &mut Window, &mut App) + 'static) -> Workbench {
        self.on_width = Some(Rc::new(on));
        self
    }

    /// Where a move ended, to keep.
    pub fn on_commit(mut self, on: impl Fn(f32, &mut Window, &mut App) + 'static) -> Workbench {
        self.on_commit = Some(Rc::new(on));
        self
    }

    /// Back to its first width, on a double click of its edge.
    pub fn on_reset(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Workbench {
        self.on_reset = Some(Rc::new(on));
        self
    }

    /// The edge it is dragged by: its start, beside the conversation; its end where it opens to the conversation's
    /// right over something else.
    pub fn edge(mut self, edge: Edge) -> Workbench {
        self.edge = edge;
        self
    }

    /// The edge's name, where not the words'.
    pub fn label(mut self, label: impl Into<SharedString>) -> Workbench {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Workbench {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Workbench {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let label = self
            .label
            .unwrap_or_else(|| words().kit.thread.workbench.width.into());
        let mut handle = ResizeHandle::new(
            (self.id.clone(), "edge"),
            ResizeHandleProps {
                value: self.width.min(self.max),
                min: self.min,
                max: self.max,
                label,
                edge: self.edge,
                ..ResizeHandleProps::default()
            },
        );
        if let Some(on) = self.on_width {
            handle = handle.on_change(move |width, window, cx| on(width, window, cx));
        }
        if let Some(on) = self.on_commit {
            handle = handle.on_commit(move |width, window, cx| on(width, window, cx));
        }
        if let Some(on) = self.on_reset {
            handle = handle.on_reset(move |window, cx| on(window, cx));
        }
        holding(
            el(&STYLES, "bench").attr("data-workbench", ""),
            self.children,
        )
        .element(handle)
    }
}
