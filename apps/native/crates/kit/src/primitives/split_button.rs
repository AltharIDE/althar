//! `primitives/SplitButton`: one action with its alternatives beside it. The button does the likely thing, and the
//! chevron opens a menu of the others: the consumer builds the menu round the chevron it is handed ([`OpenWith`]),
//! usually a [`crate::primitives::Menu`]. The two sit in a group; the one with focus draws its ring over the other.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    css::{Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonProps, ButtonSize, ButtonVariant,
        overlay::{OpenWith, Opener, Opening},
    },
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

static STYLES: Module = Module::new("primitives/SplitButton/SplitButton.module.css");

/// One action with its alternatives: `SplitButton::new("merge", "Merge", "Merge another way").menu(|chevron| …)`.
#[derive(IntoElement)]
pub struct SplitButton {
    id: ElementId,
    label: SharedString,
    props: SplitButtonProps,
    on_click: Option<ClickHandler>,
    menu: Option<MakeMenu>,
    /// What its words run on into, in their line: a model after "Continue with".
    inline: Vec<AnyElement>,
    /// What names it, where what it holds says more than its words (a model's name in `inline`).
    name: Option<SharedString>,
    around: Option<Around>,
    classes: Vec<(&'static Module, &'static str)>,
    /// What the main half shows in place of its words ([`SplitButton::content`]).
    content: Option<AnyElement>,
    /// `aria-disabled` on the main half ([`SplitButton::aria_disabled`]).
    aria_disabled: bool,
    /// `mainClassName` and `moreClassName`: a consumer's classes on each half.
    main_classes: Vec<(&'static Module, &'static str)>,
    more_classes: Vec<(&'static Module, &'static str)>,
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
            inline: Vec::new(),
            name: None,
            around: None,
            classes: Vec::new(),
            content: None,
            aria_disabled: false,
            main_classes: Vec::new(),
            more_classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Everything a story's JSON gives it at once.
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

    /// What the main half shows where its `children` are more than words (two lines: what it does, and of what);
    /// its label still names it.
    pub fn content(mut self, content: impl IntoElement) -> SplitButton {
        self.content = Some(content.into_any_element());
        self
    }

    /// `aria-disabled` on the main half and nothing more ([`Button::aria_disabled`]): a Ship that is going.
    pub fn aria_disabled(mut self, disabled: bool) -> SplitButton {
        self.aria_disabled = disabled;
        self
    }

    /// A class of the consumer's module on the pair (`className`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> SplitButton {
        self.classes.push((module, class));
        self
    }

    /// `mainClassName`: a class of the consumer's module on the main half.
    pub fn main_class(mut self, module: &'static Module, class: &'static str) -> SplitButton {
        self.main_classes.push((module, class));
        self
    }

    /// `moreClassName`: a class of the consumer's module on the chevron.
    pub fn more_class(mut self, module: &'static Module, class: &'static str) -> SplitButton {
        self.more_classes.push((module, class));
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

    /// Something its words run on into, in their line, as `<SplitButton>Continue with <Model/></SplitButton>` has it.
    pub fn inline(mut self, element: impl IntoElement) -> SplitButton {
        self.inline.push(element.into_any_element());
        self
    }

    /// What names the main button, where the words and what runs on from them say it together.
    pub fn name(mut self, name: impl Into<SharedString>) -> SplitButton {
        self.name = Some(name.into());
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
        let props = self.props.button.clone();
        let small = props.size == ButtonSize::Small;
        let signal = props.variant == ButtonVariant::Signal;
        let mut main = Button::new((self.id.clone(), "main"), self.label.clone())
            .props(props.clone())
            .aria_disabled(self.aria_disabled)
            .class(&STYLES, "main");
        for (module, class) in self.main_classes {
            main = main.class(module, class);
        }
        if let Some(content) = self.content {
            main = main.content(content);
        }
        for element in self.inline {
            main = main.inline(element);
        }
        if let Some(name) = self.name {
            main = main.aria_label(name);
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
        let (id, more_label, variant, size) = (
            self.id.clone(),
            self.props.more_label.clone(),
            props.variant,
            props.size,
        );
        let more_classes = self.more_classes;
        let chevron = OpenWith(Box::new(move |opening: Opening| {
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
                // `.split .more`: 28 wide (24 small), no corners where it meets the main half, in the third ink, and
                // pressed while what it opens is open; on the fill, in its ink, a hairline parting the halves.
                .class(&STYLES, "more");
            let button = more_classes.iter().fold(button, |button, (module, class)| {
                button.class(module, class)
            });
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
        // `<span role="group" class="split small? signal?">`: the halves in a row, their classes read under it.
        (self.classes.into_iter())
            .fold(el(&STYLES, "split"), |pair, (module, class)| {
                pair.class(module, class)
            })
            .tag("span")
            .when(small, |group| group.class(&STYLES, "small"))
            .when(signal, |group| group.class(&STYLES, "signal"))
            .on(div().id(self.id).role(Role::Group))
            .observed()
            .refine(&self.style)
            .element(main)
            .element(menu)
    }
}
