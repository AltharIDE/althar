//! `thread/ThreadSkeleton`: a thread still being read: the shape of its last few turns, yours on the right and the
//! agent's below them, in the column a thread reads in, with no words. Its label says what is being read.

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    observe::Observe as _,
    primitives::{Skeleton, SkeletonShape, Width},
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/ThreadSkeleton/ThreadSkeleton.module.css");

/// A thread still being read.
#[derive(IntoElement)]
pub struct ThreadSkeleton {
    id: ElementId,
    label: SharedString,
    style: StyleRefinement,
}

impl ThreadSkeleton {
    /// `label` says what is being read, for those who can't see it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> ThreadSkeleton {
        ThreadSkeleton {
            id: id.into(),
            label: label.into(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for ThreadSkeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ThreadSkeleton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ThreadSkeleton {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let id = self.id.clone();
        let bone = |name: &'static str, width: f32, height: Option<f32>| {
            let mut skeleton = Skeleton::new((id.clone(), name)).width(Width::Share(width));
            if let Some(height) = height {
                skeleton = skeleton.height(height);
            }
            skeleton
        };
        let you = |name: &'static str, width: f32| {
            el(&STYLES, "you").child(
                el(&STYLES, "bubble")
                    .styling(bone(name, width, Some(38.)).shape(SkeletonShape::Block)),
            )
        };
        let turn = |lines: &[(&'static str, f32, Option<f32>)]| {
            lines
                .iter()
                .fold(el(&STYLES, "turn"), |turn, (name, w, h)| {
                    turn.child(El::new().styling(bone(name, *w, *h)))
                })
        };
        el(&STYLES, "thread")
            .tag("output")
            .on(div()
                .id(self.id.clone())
                .role(Role::Status)
                .aria_label(self.label))
            .refine(&self.style)
            .finish(|output| {
                output
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(you("you-1", 0.46))
            .child(turn(&[
                ("a-name", 0.22, Some(8.)),
                ("a-1", 0.94, None),
                ("a-2", 0.88, None),
                ("a-3", 0.58, None),
            ]))
            .child(you("you-2", 0.30))
            .child(turn(&[
                ("b-name", 0.26, Some(8.)),
                ("b-1", 0.91, None),
                ("b-2", 0.72, None),
            ]))
    }
}
