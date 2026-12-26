//! A row's choice: one of a few words, from a menu drawn as the plan card's pickers are; without a way to change it,
//! the words alone.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, el},
    foundations::IconName,
    primitives::{ActionButton, Menu, MenuItem, MenuRadioGroup, MenuRadioItem},
};
use gpui_kit::{ElementId, ParentElement as _, SharedString};
use serde::Deserialize;

use super::{Act, ActWith, STYLES, contents, named};

/// What picking a choice asks for beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationChoiceAsks {
    Label,
}

/// One choice of a row's menu: what it is, and the words it shows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationChoice {
    pub value: SharedString,
    pub label: SharedString,
    /// Quieter words after it in the menu.
    pub hint: Option<SharedString>,
    /// It is on a label, asked for beside it as it is picked, and nothing is chosen until it has one.
    pub asks: Option<AutomationChoiceAsks>,
}

/// One of a few words, from a menu.
pub(super) struct Pick {
    pub id: ElementId,
    pub label: SharedString,
    pub value: SharedString,
    /// What the button says, where that isn't the choice it is on.
    pub shown: Option<SharedString>,
    pub options: Vec<AutomationChoice>,
    pub on_change: Option<ActWith<SharedString>>,
    /// A last item, that opens something of its own.
    pub another: Option<(SharedString, Act)>,
    /// Set as a pick opens something of its own, or asks for more, so shutting the menu takes focus on to that, not back
    /// to its button.
    pub away: Rc<Cell<bool>>,
}

impl Pick {
    pub(super) fn el(self) -> El {
        let shown = self.shown.clone().unwrap_or_else(|| {
            (self.options.iter())
                .find(|option| option.value == self.value)
                .map_or(&self.value, |option| &option.label)
                .clone()
        });
        let Some(on_change) = self.on_change else {
            return el(&STYLES, "plain").tag("span").text(shown);
        };
        let trigger = ActionButton::new(named(&self.id, "trigger"), shown)
            .trailing_icon(IconName::ChevronD)
            .class(&STYLES, "pick");
        let asking: Vec<SharedString> = (self.options.iter())
            .filter(|option| option.asks.is_some())
            .map(|option| option.value.clone())
            .collect();
        let picking = self.away.clone();
        let mut group = MenuRadioGroup::new(self.label.clone(), self.value.clone()).on_change(
            move |value: SharedString, window, cx| {
                picking.set(asking.contains(&value));
                on_change(value, window, cx);
            },
        );
        for option in self.options {
            let mut item = MenuRadioItem::new(option.value, option.label);
            if let Some(hint) = option.hint {
                item = item.hint(hint);
            }
            group = group.child(item);
        }
        if let Some((words_of, open)) = self.another {
            let away = self.away.clone();
            group = group.child(MenuItem::new(words_of).on_select(move |_, window, cx| {
                away.set(true);
                open(window, cx);
            }));
        }
        let away = self.away;
        contents(
            Menu::new(named(&self.id, "menu"), trigger, self.label)
                .width(260.)
                .return_focus(move |_| !away.replace(false))
                .child(group),
        )
    }
}
