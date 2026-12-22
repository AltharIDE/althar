//! `primitives/NextStep`: what a card offers to do, without opening it: its last row, a strip the card's width, a
//! hairline over it and between two steps. A step has no button shape: its words, centred, the person's own to do
//! (push, merge, answer) in violet, last. So whatever the card shows above, what to do is always in the same place, at
//! its foot. The card places the strip edge to edge.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, IntoElement, ParentElement, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _, px,
};

use crate::{
    ActiveTheme,
    control::edge,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, SplitButton,
        handlers::Then,
        overlay::OpenWith,
        provide::{Provide, provided},
    },
    theme::colour,
};

/// A card's strip: one next step, or two side by side, the violet one last.
#[derive(IntoElement)]
pub struct NextSteps {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl NextSteps {
    pub fn new() -> NextSteps {
        NextSteps {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl Default for NextSteps {
    fn default() -> NextSteps {
        NextSteps::new()
    }
}

impl ParentElement for NextSteps {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for NextSteps {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for NextSteps {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = colour(cx.theme().tokens.line);
        let steps = el(&STYLES, "steps").refine(&self.style);
        // `.step + .step { box-shadow: inset 1px 0 0 var(--line) }`: a hairline between two, under what each shows.
        self.children
            .into_iter()
            .enumerate()
            .fold(steps, |steps, (index, step)| {
                steps.element(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.))
                        .when(index > 0, |part| {
                            part.shadow(vec![gpui_kit::BoxShadow {
                                offset: gpui_kit::point(px(1.), px(0.)),
                                ..edge(0., line)
                            }])
                        })
                        .child(Provide::new(Rc::new(InStrip), step)),
                )
            })
    }
}

static STYLES: Module = Module::new("primitives/NextStep/NextStep.module.css");

/// Said by a strip to the steps in it: what its module says of them is for the steps in a strip (`.steps .press`),
/// and one standing alone is a small quiet button of its own size.
struct InStrip;

type MakeMenu = Box<dyn FnOnce(OpenWith) -> AnyElement>;

/// One next step, in a card's strip: Push 3 commits, Accept and merge. Where it can be done from the card it is a
/// button ([`NextStep::on_press`]), which does it and leaves the card where it is; where it needs the lead (Ask the
/// lead to fix it), it is words with an arrow, a link into the task, which the card itself opens.
#[derive(IntoElement)]
pub struct NextStep {
    id: ElementId,
    words: SharedString,
    on_press: Option<Then>,
    label: Option<SharedString>,
    busy: bool,
    disabled: bool,
    doing: Option<SharedString>,
    signal: bool,
    arrow: bool,
    menu: Option<(MakeMenu, SharedString)>,
    style: StyleRefinement,
}

impl NextStep {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> NextStep {
        NextStep {
            id: id.into(),
            words: words.into(),
            on_press: None,
            label: None,
            busy: false,
            disabled: false,
            doing: None,
            signal: false,
            arrow: false,
            menu: None,
            style: StyleRefinement::default(),
        }
    }

    /// Does the step right here, without opening the task: the words become a button of their own, above the card's.
    /// Without it, the words are the card's link, and pressing them opens its task.
    pub fn on_press(mut self, on_press: impl Fn(&mut Window, &mut App) + 'static) -> NextStep {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    /// What a screen reader hears in place of the words: Push 13 commits to #189.
    pub fn label(mut self, label: impl Into<SharedString>) -> NextStep {
        self.label = Some(label.into());
        self
    }

    /// Under way: the button says [`NextStep::doing`] and ignores presses, but stays focusable.
    pub fn busy(mut self, busy: bool) -> NextStep {
        self.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> NextStep {
        self.disabled = disabled;
        self
    }

    /// The words while it is under way: Pushing 13 commits.
    pub fn doing(mut self, doing: impl Into<SharedString>) -> NextStep {
        self.doing = Some(doing.into());
        self
    }

    /// Violet, for the person's own to do (push, merge, answer); in ink otherwise.
    pub fn signal(mut self, signal: bool) -> NextStep {
        self.signal = signal;
        self
    }

    /// It goes somewhere, as a task's Open does: an arrow after its words, as a link's have.
    pub fn arrow(mut self, arrow: bool) -> NextStep {
        self.arrow = arrow;
        self
    }

    /// Its alternatives, in a menu round the chevron beside it, which `more_label` names.
    pub fn menu(
        mut self,
        more_label: impl Into<SharedString>,
        menu: impl FnOnce(OpenWith) -> AnyElement + 'static,
    ) -> NextStep {
        self.menu = Some((Box::new(menu), more_label.into()));
        self
    }
}

impl Styled for NextStep {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for NextStep {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Some(on_press) = self.on_press else {
            // `.words`: the card's own link, its words and an arrow. Its elements are the web's, so a card's rule
            // for its strip reaches the arrow (`.card:hover .strip svg`).
            return el(
                &STYLES,
                match self.signal {
                    true => "step words signal",
                    false => "step words",
                },
            )
            .tag("span")
            .refine(&self.style)
            .text(self.words)
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Arrow).size(11.)),
            )
            .into_any_element();
        };
        let mut step = div().flex().flex_1().min_w(px(0.));
        step.style().refine(&self.style);
        let words = match (self.busy, self.doing) {
            (true, Some(doing)) => doing,
            _ => self.words,
        };
        // A press here is the step's, not the card's beneath it.
        let press = move |window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            on_press(window, cx);
        };
        let in_strip = provided::<InStrip>().is_some();
        // The module's classes, as the web gives them.
        let (classes, more) = match self.signal {
            true => ("press signal", "press more signal"),
            false => ("press", "press more"),
        };
        let act = step.relative();
        match self.menu {
            Some((menu, more_label)) => {
                // The split's main half is named by its words: SplitButton takes no name of its own yet.
                let split = SplitButton::new(self.id, words, more_label)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .busy(self.busy)
                    .disabled(self.disabled)
                    .when(in_strip, |split| split.strip(self.signal).flex_1())
                    .on_click(move |_, window, cx| press(window, cx))
                    .menu(menu)
                    .main_class(&STYLES, classes)
                    .more_class(&STYLES, more)
                    .min_w(px(0.));
                act.child(split).into_any_element()
            }
            None => {
                let mut button = Button::new(self.id, words)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .class(&STYLES, classes)
                    .busy(self.busy)
                    .disabled(self.disabled)
                    .on_click(move |_, window, cx| press(window, cx))
                    .when(self.arrow, |button| button.trailing_icon(IconName::Arrow))
                    .when(in_strip, |button| {
                        button
                            .strip(self.signal)
                            .flex_1()
                            .justify_center()
                            .min_w(px(0.))
                            .h(px(36.))
                            .px(px(14.))
                            .rounded(px(0.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                    });
                if let Some(label) = self.label {
                    button = button.aria_label(label);
                }
                act.child(button).into_any_element()
            }
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{IntoElement, accesskit};

    use super::NextStep;
    use crate::primitives::harness::{after, app, click, nodes, open};

    /// `OneStep`: a press does the step and goes no further, and the button is let go: its press stops the event
    /// where it is heard, which once left it held, at its pressed size.
    #[test]
    fn a_step_pressed_is_let_go() {
        let pressed = Rc::new(Cell::new(0));
        let mut app = app();
        let heard = pressed.clone();
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            NextStep::new("push", "Push 1 commit")
                .on_press(move |_, _| heard.set(heard.get() + 1))
                .into_any_element()
        });
        let button = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == accesskit::Role::Button)
                .expect("the step's button")
        };
        let rest = button(cx).bounds;
        click(rest.center(), cx);
        assert_eq!(pressed.get(), 1);
        // Once its press has eased back, it is the size it was.
        after(Duration::from_millis(600), cx);
        after(Duration::from_millis(600), cx);
        assert_eq!(button(cx).bounds.size, rest.size);
    }
}
