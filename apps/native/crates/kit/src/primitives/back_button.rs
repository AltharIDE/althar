//! The round chevron a dialog or a side panel steps back with: a small `IconButton` with `chevronL`, as Dialog's and
//! SidePanel's `.back` restyle it (`border-radius: 99px; background: var(--sunk)`, and `--pressed-paper` on hover). It
//! is drawn here, not by restyling `IconButton`, because a restyle of the button's root can't reach its hover.

use std::rc::Rc;

use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, prelude::FluentBuilder as _, px,
};

use crate::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, focus_handle, focus_ring},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{
        Tooltip,
        pressable::{ClickHandler, Pressable},
    },
    theme::colour,
};

/// A way back: a round chevron, named by `label`, with its tooltip above.
#[derive(IntoElement)]
pub struct BackButton {
    id: ElementId,
    label: SharedString,
    on_click: Option<ClickHandler>,
}

impl BackButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> BackButton {
        BackButton {
            id: id.into(),
            label: label.into(),
            on_click: None,
        }
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> BackButton {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for BackButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let focus = focus_handle(&id, window, cx);
        let forced = forced::take(Kind::new("button").attr("aria-label", &self.label));
        let (root, pointer) = Pressable {
            on_click: self.on_click,
            focus: Some(focus.clone()),
            ..Pressable::new(id.clone(), self.label.clone(), forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        // `.back`'s `--sunk`, `--pressed-paper` on hover and while held; the glyph as the small button's.
        let (background, ink) = match (pointer.held, pointer.hovered) {
            (true, _) | (false, true) => (theme.pressed_paper, theme.t_1),
            (false, false) => (theme.sunk, theme.t_3),
        };
        let background = eased((id.clone(), "background"), colour(background), window, cx);
        let ink = eased((id.clone(), "color"), colour(ink), window, cx);
        let scale = press_scale(id.clone(), pointer.held, window, cx);
        let button = root
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(99.))
            .bg(background)
            .text_color(ink)
            .child(Icon::new(IconName::ChevronL).size(11.))
            .when(pointer.focus_visible, |button| {
                button.child(focus_ring(99., FOCUS_OFFSET, cx))
            });
        crate::observe::say_colours(Some(background), ink);
        let button = button.observe();
        Tooltip::new(
            (id, "tip"),
            scaled(button, scale).into_any_element(),
            self.label,
        )
        .focus(&focus)
        .into_any_element()
    }
}
