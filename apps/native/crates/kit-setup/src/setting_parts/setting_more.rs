//! `SettingMore`: what few people ever change, folded at the foot of its section under a quiet line.

use althar_kit::{
    css::el,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::Pressable,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, Window,
    prelude::FluentBuilder as _,
};
use std::rc::Rc;

use super::PARTS;

/// What's rarely needed, folded: its line opens it under itself, and folds it again.
///
/// The web turns its chevron a quarter over `--enter` (`transform: rotate(90deg)`), which the kit's CSS doesn't draw:
/// here it is the chevron pointing down once open, the same drawing turned, with nothing between the two.
#[derive(IntoElement)]
pub struct SettingMore {
    id: ElementId,
    label: SharedString,
    body: AnyElement,
    default_open: bool,
}

impl SettingMore {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        body: impl IntoElement,
    ) -> SettingMore {
        SettingMore {
            id: id.into(),
            label: label.into(),
            body: body.into_any_element(),
            default_open: false,
        }
    }

    pub fn default_open(mut self, open: bool) -> SettingMore {
        self.default_open = open;
        self
    }
}

impl RenderOnce for SettingMore {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let default_open = self.default_open;
        let kept = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| default_open);
        let open = *kept.read(cx);
        let press: ElementId = (self.id.clone(), "press").into();
        let (root, pointer) = Pressable {
            expanded: Some(open),
            on_click: Some(Rc::new(
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    kept.update(cx, |open, cx| {
                        *open = !*open;
                        cx.notify();
                    });
                },
            )),
            ..Pressable::new(
                press.clone(),
                self.label.clone(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&PARTS, "more")
            .id(self.id)
            .when(open, |more| more.attr("data-open", "true"))
            .child(
                el(&PARTS, "moreButton")
                    .tag("button")
                    .attr("aria-expanded", if open { "true" } else { "false" })
                    .id(press)
                    .pointer(pointer)
                    .on(root)
                    .finish(|button| button.observe().into_any_element())
                    .child(
                        el(&PARTS, "moreChevron").tag("svg").styling(
                            Icon::new(if open {
                                IconName::ChevronD
                            } else {
                                IconName::Chevron
                            })
                            .size(11.),
                        ),
                    )
                    .text(self.label),
            )
            .when(open, |more| {
                more.child(el(&PARTS, "moreBody").element(self.body))
            })
    }
}
