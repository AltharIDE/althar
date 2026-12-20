//! `primitives/SidePanel`: a panel beside the thread, not over it: a document at reading width, a step's own thread, a
//! walk in to a service. Focus moves to it when it opens. Escape closes it while focus is inside it, after anything
//! inside (a menu, a form, a walk a step deep) has had the Escape first; focus then goes back to where it was. What
//! steps through pages of its own has a way back in its head.
//!
//! It comes in from 8px to the right as it fades in, over `--enter` on `--ease-out`; with reduced motion it is simply
//! there, as the web's `animation: none`.

use std::{rc::Rc, time::Instant};

use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, WeakFocusHandle, Window, div, point, prelude::FluentBuilder as _, px,
};

use crate::{
    ActiveTheme,
    motion::{ENTER, Moved, Transform, mix, now, reduced_motion},
    observe::Observe,
    primitives::{
        Heading, HeadingLevel, IconButton, IconButtonSize, Placement, Tipped,
        back_button::BackButton, overlay::after_frame,
    },
    theme::colour,
};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What it keeps while it is open: where focus was as it opened, to give it back as it closes, and when it opened.
struct Kept {
    focus: FocusHandle,
    back: Option<WeakFocusHandle>,
    opened: Option<Instant>,
}

/// A panel beside the thread, with its head (its title, its actions and Close) over what it holds.
#[derive(IntoElement)]
pub struct SidePanel {
    id: ElementId,
    label: SharedString,
    head: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    on_close: Handler,
    on_back: Option<Handler>,
    children: Vec<AnyElement>,
    close: Option<SharedString>,
    back: Option<SharedString>,
    style: StyleRefinement,
    head_style: StyleRefinement,
}

impl SidePanel {
    /// `label` names it for assistive technology; `on_close` is Close, and Escape inside it.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> SidePanel {
        SidePanel {
            id: id.into(),
            label: label.into(),
            head: Vec::new(),
            actions: Vec::new(),
            on_close: Rc::new(on_close),
            on_back: None,
            children: Vec::new(),
            close: None,
            back: None,
            style: StyleRefinement::default(),
            head_style: StyleRefinement::default(),
        }
    }

    /// The head's content, from the left: a [`SidePanelTitle`] first.
    pub fn head(mut self, head: impl IntoElement) -> SidePanel {
        self.head.push(head.into_any_element());
        self
    }

    /// Actions at the right of the head, before Close.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> SidePanel {
        self.actions.extend(actions);
        self
    }

    /// A step back, for a panel that steps through pages of its own: a round chevron first in its head.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SidePanel {
        self.on_back = Some(Rc::new(on));
        self
    }

    /// Close's and the way back's names, in place of the kit's.
    pub fn text(mut self, close: Option<SharedString>, back: Option<SharedString>) -> SidePanel {
        self.close = close;
        self.back = back;
        self
    }

    /// What the consumer sets on the head, as `headClassName` does.
    pub fn head_style(mut self, style: impl FnOnce(gpui_kit::Div) -> gpui_kit::Div) -> SidePanel {
        let mut styled = style(div());
        self.head_style = styled.style().clone();
        self
    }
}

impl ParentElement for SidePanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SidePanel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SidePanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let theme = cx.theme().tokens;
        let text = &words().kit.primitives.side_panel;
        let kept = window.use_keyed_state((id.clone(), "panel"), cx, |window, cx| {
            let handle = window.window_handle();
            // Gone, it gives focus back to where it was as it opened.
            cx.on_release(move |kept: &mut Kept, cx| {
                if let Some(back) = kept.back.as_ref().and_then(WeakFocusHandle::upgrade) {
                    cx.defer(move |cx| {
                        handle
                            .update(cx, |_, window, cx| back.focus(window, cx))
                            .ok();
                    });
                }
            })
            .detach();
            Kept {
                focus: cx.focus_handle(),
                back: None,
                opened: None,
            }
        });
        let focus = kept.read(cx).focus.clone();
        // Opening, it remembers where focus was and takes it, just after the frame it is first drawn in.
        if kept.read(cx).opened.is_none() {
            let back = window.focused(cx).map(|focused| focused.downgrade());
            let at = now(cx);
            kept.update(cx, |kept, _| {
                kept.back = back;
                kept.opened = Some(at);
            });
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| focus.focus(window, cx));
        }
        let entering = match (reduced_motion(cx), kept.read(cx).opened) {
            (false, Some(opened)) => {
                let progress = ENTER.progress(now(cx).saturating_duration_since(opened));
                if progress < 1. {
                    window.request_animation_frame();
                }
                Transform {
                    dx: mix(8., 0., progress),
                    opacity: progress,
                    ..Transform::NONE
                }
            }
            _ => Transform::NONE,
        };

        let close = self.on_close.clone();
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(if self.on_back.is_some() { 8. } else { 10. }))
            .min_h(px(48.))
            .pr(px(8.))
            .pl(px(if self.on_back.is_some() { 12. } else { 18. }))
            .border_b_1()
            .border_color(colour(theme.line))
            .when_some(self.on_back.clone(), |head, back| {
                head.child(
                    BackButton::new(
                        (id.clone(), "back"),
                        self.back.clone().unwrap_or(text.back.into()),
                    )
                    .on_click(move |_, window, cx| back(window, cx)),
                )
            })
            .children(self.head)
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(self.actions)
                    .child(
                        IconButton::new(
                            (id.clone(), "close"),
                            crate::foundations::IconName::Close,
                            self.close.clone().unwrap_or(text.close.into()),
                        )
                        .kbd(text.close_key)
                        .tooltip(Some(Placement::Below))
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| close(window, cx))
                        .tipped((id.clone(), "close-tip"), window, cx),
                    ),
            );
        head.style().refine(&self.head_style);

        let close = self.on_close.clone();
        let focus_inside = focus.clone();
        let mut panel = div()
            .id(id.clone())
            .role(Role::Complementary)
            .aria_label(self.label)
            .track_focus(&focus)
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(colour(theme.paper))
            .border_l_1()
            .border_color(colour(theme.line_2))
            // Last: a menu or a form inside takes its own Escape first and marks it handled; one the panel opened over
            // the window closes itself alone, its Escape taken before it gets here.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape"
                    || event.keystroke.modifiers.modified()
                    || window.default_prevented()
                    || !focus_inside.contains_focused(window, cx)
                {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                close(window, cx);
            });
        panel.style().refine(&self.style);
        let panel = panel
            .when(entering.opacity < 1., |panel| {
                panel.opacity(entering.opacity.max(0.))
            })
            .child(head)
            .children(self.children)
            .observe();
        Moved::new(panel.into_any_element(), point(px(entering.dx), px(0.)), 1.)
    }
}

/// The panel's scrolling body.
#[derive(IntoElement)]
pub struct SidePanelBody {
    id: ElementId,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl SidePanelBody {
    pub fn new(id: impl Into<ElementId>) -> SidePanelBody {
        SidePanelBody {
            id: id.into(),
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl ParentElement for SidePanelBody {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SidePanelBody {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SidePanelBody {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut body = div()
            .id(self.id)
            .flex_1()
            .overflow_y_scroll()
            .pt(px(22.))
            .px(px(28.))
            .pb(px(40.));
        body.style().refine(&self.style);
        body.children(self.children)
    }
}

/// The panel's title, first in its head.
#[derive(IntoElement)]
pub struct SidePanelTitle {
    id: ElementId,
    text: SharedString,
    level: HeadingLevel,
}

impl SidePanelTitle {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> SidePanelTitle {
        SidePanelTitle {
            id: id.into(),
            text: text.into(),
            level: HeadingLevel::H2,
        }
    }

    pub fn level(mut self, level: HeadingLevel) -> SidePanelTitle {
        self.level = level;
        self
    }
}

impl RenderOnce for SidePanelTitle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        Heading::new(self.id, self.level, self.text)
            .min_w(px(0.))
            .m(px(0.))
            .overflow_hidden()
            .text_ellipsis()
            .text_size(px(13.))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(colour(cx.theme().tokens.t_1))
            .whitespace_nowrap()
    }
}
