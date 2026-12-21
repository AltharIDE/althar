//! `primitives/SplitButton`: one action with its alternatives beside it. The button does the likely thing, and the
//! chevron opens a menu of the others: the consumer builds the menu round the chevron it is handed ([`OpenWith`]),
//! usually a [`crate::primitives::Menu`]. The two sit in a group; the one with focus draws its ring over the other.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::edge,
    foundations::{Icon, IconName},
    observe::Observe,
    primitives::{
        Button, ButtonProps, ButtonSize, ButtonVariant,
        overlay::{OpenWith, Opener, Opening},
    },
    theme::{colour, wash},
};

/// What a story's JSON gives a split button, beside its words, handlers and menu.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SplitButtonProps {
    #[serde(flatten)]
    pub button: ButtonProps,
    /// The chevron's accessible name: what choosing does, such as "Choose another model".
    pub more_label: SharedString,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MakeMenu = Box<dyn FnOnce(OpenWith) -> AnyElement>;
type Around = Box<dyn FnOnce(AnyElement) -> AnyElement>;

/// One action with its alternatives: `SplitButton::new("merge", "Merge", "Merge another way").menu(|chevron| …)`.
#[derive(IntoElement)]
pub struct SplitButton {
    id: ElementId,
    label: SharedString,
    props: SplitButtonProps,
    on_click: Option<ClickHandler>,
    menu: Option<MakeMenu>,
    around: Option<Around>,
    /// In a card's strip of next steps, and whether in violet (`NextStep`'s `mainClassName`, `moreClassName`).
    strip: Option<bool>,
    style: StyleRefinement,
}

impl SplitButton {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        more_label: impl Into<SharedString>,
    ) -> SplitButton {
        SplitButton {
            id: id.into(),
            label: label.into(),
            props: SplitButtonProps {
                more_label: more_label.into(),
                ..SplitButtonProps::default()
            },
            on_click: None,
            menu: None,
            around: None,
            strip: None,
            style: StyleRefinement::default(),
        }
    }

    /// As a step in a card's strip: each half the strip's height with no shape of its own, the chevron parted from
    /// the words by a hairline ([`Button::strip`]).
    pub(crate) fn strip(mut self, signal: bool) -> SplitButton {
        self.strip = Some(signal);
        self
    }

    pub fn props(mut self, props: SplitButtonProps) -> SplitButton {
        self.props = props;
        self
    }

    /// Default, signal (the one way on an ask offers first, both halves) or quiet.
    pub fn variant(mut self, variant: ButtonVariant) -> SplitButton {
        self.props.button.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> SplitButton {
        self.props.button.size = size;
        self
    }

    pub fn busy(mut self, busy: bool) -> SplitButton {
        self.props.button.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> SplitButton {
        self.props.button.disabled = disabled;
        self
    }

    pub fn icon(mut self, icon: IconName) -> SplitButton {
        self.props.button.icon = Some(icon);
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> SplitButton {
        self.on_click = Some(Rc::new(on));
        self
    }

    /// Draws the menu of alternatives round the chevron it is given.
    pub fn menu(mut self, menu: impl FnOnce(OpenWith) -> AnyElement + 'static) -> SplitButton {
        self.menu = Some(Box::new(menu));
        self
    }

    /// Draws the main button inside something of the consumer's, such as a hover card that says what it does.
    pub fn around(
        mut self,
        around: impl FnOnce(AnyElement) -> AnyElement + 'static,
    ) -> SplitButton {
        self.around = Some(Box::new(around));
        self
    }
}

impl Styled for SplitButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SplitButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let props = self.props.button.clone();
        let small = props.size == ButtonSize::Small;
        let signal = props.variant == ButtonVariant::Signal;
        let mut main = Button::new((self.id.clone(), "main"), self.label.clone())
            .props(props.clone())
            .flex_1()
            .justify_center()
            .rounded_tr(px(0.))
            .rounded_br(px(0.));
        if let Some(signal) = self.strip {
            main = strip_sized(main.strip(signal))
                .flex_basis(px(0.))
                .min_w(px(0.));
        }
        if let Some(on) = self.on_click.clone() {
            main = main.on_click(move |event, window, cx| on(event, window, cx));
        }
        let main = main.into_any_element();
        let main = match self.around {
            Some(around) => around(main),
            None => main,
        };

        // While the main action works, its alternatives wait too.
        let waits = props.disabled || props.busy;
        let (id, more_label, variant, size, strip) = (
            self.id.clone(),
            self.props.more_label.clone(),
            props.variant,
            props.size,
            self.strip,
        );
        let chevron = OpenWith(Box::new(move |opening: Opening| {
            let open = opening.expanded == Some(true);
            let (background, ink) = match (open, signal) {
                (true, true) => (Some(theme.signal_fill_pressed), theme.on_signal),
                (true, false) => (Some(theme.pressed_paper), theme.t_1),
                (false, true) => (None, theme.on_signal),
                (false, false) => (None, theme.t_3),
            };
            let button = Button::new((id, "more"), more_label.clone())
                .props(ButtonProps {
                    variant,
                    size,
                    disabled: waits,
                    ..ButtonProps::default()
                })
                .aria_label(more_label)
                .content(Icon::new(IconName::ChevronD).size(10.))
                // The chevron's press opens its menu and goes no further, as the web's stops it.
                .on_click(|_, _, cx| cx.stop_propagation())
                .flex_none()
                .justify_center()
                .px(px(0.));
            let button = match strip {
                None => button
                    .w(px(if small { 24. } else { 28. }))
                    .when(!signal, |button| button.ml(px(-1.)))
                    .rounded_tl(px(0.))
                    .rounded_bl(px(0.))
                    .text_color(colour(ink))
                    .when_some(background, |button, background| {
                        button.bg(colour(background))
                    })
                    // On the fill, a hairline parts the halves.
                    .when(signal, |button| {
                        button.shadow(vec![gpui_kit::BoxShadow {
                            offset: gpui_kit::point(px(1.), px(0.)),
                            ..edge(0., wash(colour(theme.on_signal), 0.28))
                        }])
                    }),
                // `.steps .split .more`: 28 wide, a hairline at its start, in the strip's ink; open, pressed.
                Some(strip_signal) => strip_sized(button.strip(strip_signal))
                    .px(px(0.))
                    .w(px(28.))
                    .ml(px(-1.))
                    .shadow(vec![gpui_kit::BoxShadow {
                        offset: gpui_kit::point(px(1.), px(0.)),
                        ..edge(0., colour(theme.line))
                    }])
                    .when(open, |button| button.bg(colour(theme.pressed_paper)))
                    .when(open && !strip_signal, |button| {
                        button.text_color(colour(theme.t_1))
                    }),
            };
            button.opening(opening)
        }));
        let menu = match self.menu {
            Some(menu) => menu(chevron),
            None => {
                chevron
                    .opening(Opening {
                        popup: None,
                        expanded: None,
                        description: None,
                        focus: cx.focus_handle(),
                    })
                    .0
            }
        };
        let mut group = div()
            .id(self.id)
            .role(Role::Group)
            .flex()
            .child(main)
            .child(menu);
        group.style().refine(&self.style);
        group.observe()
    }
}

/// `.steps .press`: the strip's height, its words' size and weight, no corners.
fn strip_sized(button: Button) -> Button {
    button
        .h(px(36.))
        .px(px(14.))
        .rounded(px(0.))
        .text_size(px(12.))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
}
