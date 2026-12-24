//! What floats on the composer's top edge, over the end of the thread.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, el},
    dom::floats::telling_floats,
    motion::edge_morph::{Edge, edge_held},
    observe::ObservePart as _,
    primitives::provide::Provide,
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, Window, div,
    prelude::FluentBuilder as _,
};

use super::STYLES;

type NoticeCopy = Rc<dyn Fn() -> AnyElement>;

/// What a notice of its own leaves as what floats changes shape: the whole notice, its line in it, fading where it
/// was (`data-m-ghost="parent"`). A line says it leaves one as it is drawn.
#[derive(Default)]
pub(crate) struct NoticeLeft(RefCell<Option<NoticeCopy>>);

impl NoticeLeft {
    /// The line being drawn leaves `copy` of itself.
    pub(crate) fn leave(&self, copy: impl Fn() -> AnyElement + 'static) {
        *self.0.borrow_mut() = Some(Rc::new(copy));
    }

    fn leaves(self: Rc<Self>, edge: &Edge, notice: AnyElement) -> AnyElement {
        edge.ghost(
            "notice",
            move |_, _, _| match self.0.borrow().as_ref() {
                Some(line) => el(&STYLES, "notice")
                    .on(div().id("notice-left"))
                    .finish(|notice| notice.part("notice").into_any_element())
                    .child(El::new().element(line()))
                    .into_any_element(),
                None => div().into_any_element(),
            },
            notice,
        )
        .into_any_element()
    }
}

/// What floats there, from its top: what is carried over from elsewhere, what stands above, and what it notes.
pub(super) struct Floating {
    pub carried: Option<AnyElement>,
    pub above: Vec<AnyElement>,
    pub notice: Vec<AnyElement>,
}

pub(super) fn floats(
    id: &ElementId,
    floating: Floating,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    (floating.carried.is_some() || !floating.above.is_empty() || !floating.notice.is_empty()).then(
        || {
            // What stays on the edge glides to where another's change of shape put it (`othersIn`). Told by its
            // place among as many: with one more or fewer, which is which can't be told, and nothing glides.
            let edge = edge_held((id.clone(), "floats"), window, cx);
            let held = |slot: &'static str, all: Vec<AnyElement>| {
                let (edge, count) = (edge.clone(), all.len());
                all.into_iter().enumerate().map(move |(at, one)| {
                    edge.held(format!("{slot}-{at}-{count}"), one)
                        .into_any_element()
                })
            };
            let floats = el(&STYLES, "floats")
                .attr("data-composer-floats", "")
                .when_some(floating.carried, |floats, carried| {
                    let carried = held("carried", vec![carried]);
                    floats.child(carried.fold(el(&STYLES, "carried"), El::element))
                })
                .when(!floating.above.is_empty(), |floats| {
                    let above = held("above", floating.above);
                    floats.child(above.fold(el(&STYLES, "above"), El::element))
                })
                .when(!floating.notice.is_empty(), |floats| {
                    // Each in a box of its own, which `.notice > * + *` sets apart from the one above it.
                    let alone = floating.notice.len() == 1;
                    let left = Rc::new(NoticeLeft::default());
                    let notice = held("notice", floating.notice).fold(
                        el(&STYLES, "notice"),
                        |box_, line| {
                            let line = Provide::new(left.clone(), line);
                            box_.child(El::new().element(line))
                        },
                    );
                    let edge = edge.clone();
                    floats.child(notice.when(alone, |notice| {
                        notice.around(move |notice| left.leaves(&edge, notice))
                    }))
                })
                .when_some(
                    telling_floats((id.clone(), "telling-floats"), window, cx),
                    El::element,
                );
            floats.around(move |floats| edge.scope(floats).into_any_element())
        },
    )
}
