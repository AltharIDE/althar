//! `thread/TaskFace`: a task's face: its thread in a scroller that keeps to its bottom while an answer streams in,
//! the composer under it on the same measure, and a panel beside them where one is open. Scrolled away from the
//! bottom, a pill takes the person back to the latest.
//!
//! `.fades`' mask (the thread fading under a bar that floats over it) is the browser's; the engine draws no mask,
//! so here the thread runs under the bar unfaded, with `.edge`'s shadow where it has scrolled.

use althar_kit::{
    css::{El, Module, el},
    dom::stick::{SLACK, stick_to_bottom},
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

use crate::{
    furniture::JumpToLatest,
    part::{Held, IntoEl, holding},
    thread::ThreadMeasure,
};

static STYLES: Module = Module::new("thread/TaskFace/TaskFace.module.css");

/// A task's face.
#[derive(IntoElement)]
pub struct TaskFace {
    id: ElementId,
    children: Vec<Held>,
    composer: Option<AnyElement>,
    panel: Option<AnyElement>,
    panel_width: Option<f32>,
    unseen: Option<u32>,
    under: bool,
    navigator: Option<AnyElement>,
}

impl TaskFace {
    pub fn new(id: impl Into<ElementId>) -> TaskFace {
        TaskFace {
            id: id.into(),
            children: Vec::new(),
            composer: None,
            panel: None,
            panel_width: None,
            unseen: None,
            under: false,
            navigator: None,
        }
    }

    /// The thread, in the scroller, on the measure.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> TaskFace {
        self.children.extend(held);
        self
    }

    /// The composer, under the thread on the same measure.
    pub fn composer(mut self, composer: impl IntoElement) -> TaskFace {
        self.composer = Some(composer.into_any_element());
        self
    }

    /// What is open beside the thread: a document, a table, a step's own thread.
    pub fn panel(mut self, panel: impl IntoElement) -> TaskFace {
        self.panel = Some(panel.into_any_element());
        self
    }

    /// How wide the panel is, where the person has dragged it.
    pub fn panel_width(mut self, width: f32) -> TaskFace {
        self.panel_width = Some(width);
        self
    }

    /// How many things arrived below while the person was scrolled up.
    pub fn unseen(mut self, unseen: u32) -> TaskFace {
        self.unseen = Some(unseen);
        self
    }

    /// A bar floats over the thread's top: the thread runs under it.
    pub fn under(mut self, under: bool) -> TaskFace {
        self.under = under;
        self
    }

    /// The thread's navigator, over the scroller's edge: the host gives it the scroller it walks.
    pub fn navigator(mut self, navigator: impl IntoElement) -> TaskFace {
        self.navigator = Some(navigator.into_any_element());
        self
    }
}

impl RenderOnce for TaskFace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for TaskFace {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let scroll = window
            .use_keyed_state((id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let stick = stick_to_bottom((id.clone(), "stick"), &scroll, SLACK, window, cx);
        let scrolled = self.under && scroll.offset().y < gpui_kit::px(0.);

        let mut area = el(&STYLES, "scrollArea").when(scrolled, |area| area.attr("data-scrolled", ""));
        if self.under {
            area = area.child(el(&STYLES, "edge").attr("aria-hidden", "true"));
        }
        let thread = holding(El::new(), self.children);
        area = area.child(
            el(&STYLES, if self.under { "scroll fades" } else { "scroll" })
                .on(div()
                    .id((id.clone(), "scroller"))
                    .overflow_y_scroll()
                    .track_scroll(&scroll))
                .element(ThreadMeasure::new().child(thread))
                // Room for what floats on the composer's edge; a child of the scroller, so growing it is followed
                // like the thread growing.
                .child(el(&STYLES, "clear").attr("aria-hidden", "true")),
        );
        if let Some(navigator) = self.navigator {
            area = area.element(navigator);
        }
        if !stick.at_bottom {
            let jump = JumpToLatest::new((id.clone(), "jump"), move |window, cx| {
                stick.to_bottom(window, cx)
            })
            .count(self.unseen);
            area = area.child(jump.into_el(window, cx).class(&STYLES, "jump"));
        }
        let mut main = el(&STYLES, "main")
            .attr("data-floats-host", "")
            .id((id.clone(), "main"))
            .child(area);
        if let Some(composer) = self.composer {
            main = main.child(
                el(&STYLES, "composer").element(ThreadMeasure::new().child(composer)),
            );
        }
        let has_panel = self.panel.is_some();
        let mut face = el(&STYLES, if has_panel { "face hasPanel" } else { "face" }).child(main);
        if let (true, Some(width)) = (has_panel, self.panel_width) {
            face = face.style("--panel-width", format!("{width}px"));
        }
        if let Some(panel) = self.panel {
            face = face.element(panel);
        }
        face
    }
}
