//! `AutomationNote`: an automation the conversation made, once it is on, paused or deleted: one line, with what can
//! still be done to it.

use althar_kit::{
    css::{El, el},
    dom::Rhythm,
    foundations::{Icon, IconName},
    primitives::LinkButton,
};
use althar_words::{Part, types::AutomationNoteText, words};
use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{Act, STYLES, named};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationNoteState {
    #[default]
    On,
    Paused,
    Deleted,
}

/// What a story's JSON gives the line beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationNoteProps {
    pub name: SharedString,
    pub state: AutomationNoteState,
    /// When it runs next, in words: tomorrow at 9:00.
    pub next: Option<SharedString>,
}

#[derive(IntoElement)]
pub struct AutomationNote {
    id: ElementId,
    props: AutomationNoteProps,
    text: Option<AutomationNoteText>,
    on_open: Option<Act>,
    on_turn_off: Option<Act>,
    on_turn_on: Option<Act>,
    style: StyleRefinement,
}

impl AutomationNote {
    pub fn new(id: impl Into<ElementId>, props: AutomationNoteProps) -> AutomationNote {
        AutomationNote {
            id: id.into(),
            props,
            text: None,
            on_open: None,
            on_turn_off: None,
            on_turn_on: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn text(mut self, text: AutomationNoteText) -> AutomationNote {
        self.text = Some(text);
        self
    }

    /// Opens it in the project's Automations.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationNote {
        self.on_open = Some(std::rc::Rc::new(on));
        self
    }

    pub fn on_turn_off(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationNote {
        self.on_turn_off = Some(std::rc::Rc::new(on));
        self
    }

    pub fn on_turn_on(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationNote {
        self.on_turn_on = Some(std::rc::Rc::new(on));
        self
    }
}

impl Styled for AutomationNote {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AutomationNote {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = self.text.unwrap_or(words().kit.coordinator.automation_note);
        let (id, props) = (self.id, self.props);
        let state = props.state;
        let named_el = el(&STYLES, "name")
            .tag("b")
            .when(state == AutomationNoteState::Deleted, |name| {
                name.class(&STYLES, "gone")
            })
            .text(props.name.clone());
        let parts: Vec<Part<El>> = match state {
            AutomationNoteState::On => t.on(named_el, props.next.as_deref()),
            AutomationNoteState::Paused => t.paused(named_el),
            AutomationNoteState::Deleted => t.deleted(named_el),
        };
        let line = parts
            .into_iter()
            .fold(El::new().tag("span"), |line, part| match part {
                Part::Words(words) => line.text(words.into_owned()),
                Part::Item(item) => line.child(item),
            });
        let link = |key: &str, words_of: &'static str, on: Act| {
            LinkButton::new(named(&id, key.to_owned()), words_of)
                .on_click(move |_, window, cx| on(window, cx))
        };
        let mut note = el(&STYLES, "folded")
            .tag("p")
            .attr("data-rhythm", Rhythm::Fold.name())
            .refine(&self.style)
            .child(
                el(&STYLES, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Automation).size(14.)),
            )
            .child(line);
        if state != AutomationNoteState::Deleted
            && let Some(on) = self.on_open
        {
            note = note.element(link("open", t.open, on));
        }
        if state == AutomationNoteState::On
            && let Some(on) = self.on_turn_off
        {
            note = note.element(link("turn-off", t.turn_off, on));
        }
        if state == AutomationNoteState::Paused
            && let Some(on) = self.on_turn_on
        {
            note = note.element(link("turn-on", t.turn_on, on));
        }
        note
    }
}
