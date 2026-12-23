//! `primitives/SidePanel`: a panel beside the thread, not over it: a document at reading width, a step's own thread, a
//! walk in to a service. Focus moves to it when it opens. Escape closes it while focus is inside it, after anything
//! inside (a menu, a form, a walk a step deep) has had the Escape first; focus then goes back to where it was. What
//! steps through pages of its own has a way back in its head.
//!
//! It comes in from 8px to the right as it fades in, over `--enter` on `--ease-out`; with reduced motion it is simply
//! there. Its look is its module's (`SidePanel.module.css`), so a consumer's rules reach it.

use std::cell::RefCell;
use std::rc::Rc;

use althar_words::words;
use gpui_kit::{
    AnyElement, AnyView, App, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, WeakFocusHandle, Window, div, px,
};

use crate::{
    ActiveTheme,
    css::{El, Module, el},
    primitives::{
        Heading, HeadingLevel, IconButton, IconButtonSize, Placement, Tipped,
        back_button::BackButton, overlay::after_frame,
    },
    theme::colour,
};

static STYLES: Module = Module::new("primitives/SidePanel/SidePanel.module.css");

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

thread_local! {
    /// The panel that opened last, by its focus.
    static OPENED: RefCell<Option<WeakFocusHandle>> = const { RefCell::new(None) };
}

/// What it keeps while it is open: where focus was as it opened, to give it back as it closes, and that it opened.
struct Kept {
    focus: FocusHandle,
    back: Option<WeakFocusHandle>,
    opened: bool,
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
    head_class: Option<(&'static Module, &'static str)>,
    on_key: Option<KeyHandler>,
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
            head_class: None,
            on_key: None,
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

    /// A class of the consumer's module on the head, as `headClassName`.
    pub fn head_class(mut self, module: &'static Module, class: &'static str) -> SidePanel {
        self.head_class = Some((module, class));
        self
    }

    /// Hears the keys pressed inside it, before its own Escape.
    pub fn on_key_down(
        mut self,
        on: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> SidePanel {
        self.on_key = Some(Rc::new(on));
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
        let text = &words().kit.primitives.side_panel;
        let kept = window.use_passing_state((id.clone(), "panel"), cx, |window, cx| {
            let handle = window.window_handle();
            // Gone, it gives focus back to where it was as it opened.
            cx.on_release(move |kept: &mut Kept, cx| {
                if let Some(back) = kept.back.as_ref().and_then(WeakFocusHandle::upgrade) {
                    let gone = kept.focus.clone();
                    cx.defer(move |cx| {
                        let give = |_: AnyView, window: &mut Window, cx: &mut App| {
                            // Another has opened in its place, and has it.
                            let next = OPENED.with_borrow(|opened| opened.clone());
                            let next = next.and_then(|next| next.upgrade());
                            if !next.is_some_and(|next| next != gone && next.is_focused(window)) {
                                back.focus(window, cx);
                            }
                        };
                        handle.update(cx, give).ok();
                    });
                }
            })
            .detach();
            Kept {
                focus: cx.focus_handle(),
                back: None,
                opened: false,
            }
        });
        let focus = kept.read(cx).focus.clone();
        // Opening, it remembers where focus was and takes it, just after the frame it is first drawn in.
        if !kept.read(cx).opened {
            let back = window.focused(cx).map(|focused| focused.downgrade());
            kept.update(cx, |kept, _| {
                kept.back = back;
                kept.opened = true;
            });
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| {
                OPENED.set(Some(focus.downgrade()));
                focus.focus(window, cx);
            });
        }
        let close = self.on_close.clone();
        let mut head = el(&STYLES, "head").id((id.clone(), "head"));
        if let Some(back) = self.on_back.clone() {
            head = head.class(&STYLES, "stepped").element(
                BackButton::new(
                    (id.clone(), "back"),
                    self.back.clone().unwrap_or(text.back.into()),
                )
                .on_click(move |_, window, cx| back(window, cx)),
            );
        }
        if let Some((module, class)) = self.head_class {
            head = head.class(module, class);
        }
        let head = self.head.into_iter().fold(head, El::element);
        let actions = self
            .actions
            .into_iter()
            .fold(el(&STYLES, "actions").tag("span"), El::element)
            .element(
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
            );

        let close = self.on_close.clone();
        let focus_inside = focus.clone();
        let on_key = self.on_key;
        let panel = div()
            .id(id.clone())
            .role(Role::Complementary)
            .aria_label(self.label)
            .track_focus(&focus)
            // Last: a menu or a form inside takes its own Escape first and marks it handled; one the panel opened over
            // the window closes itself alone, its Escape taken before it gets here.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(on_key) = &on_key {
                    on_key(event, window, cx);
                }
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
        self.children.into_iter().fold(
            el(&STYLES, "panel")
                .tag("aside")
                .on(panel)
                .observed()
                .refine(&self.style)
                .child(head.child(actions)),
            El::element,
        )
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::primitives::harness::{app, frame, open};

    /// A panel gone, the focus is back where it was; gone as another takes its place, that one has it.
    #[test]
    fn gives_the_focus_back_as_it_goes_but_not_from_one_that_takes_its_place() {
        let shown = Rc::new(Cell::new(None::<&'static str>));
        let mut app = app();
        let card = app.update(|cx| cx.focus_handle());
        let (now, on) = (shown.clone(), card.clone());
        let cx = open(&mut app, move |_, _| {
            let panel = now.get().map(|id| SidePanel::new(id, id, |_, _| ()));
            div()
                .child(div().id("card").track_focus(&on))
                .children(panel)
                .into_any_element()
        });
        cx.update(|window, cx| card.focus(window, cx));
        let mut on_card = |to: Option<&'static str>| {
            shown.set(to);
            (0..3).for_each(|_| frame(cx));
            cx.update(|window, _| card.is_focused(window))
        };
        assert!(!on_card(Some("first")), "the panel has it");
        assert!(on_card(None), "back where it was");
        assert!(!on_card(Some("first")));
        assert!(!on_card(Some("second")), "the second has it");
    }
}
