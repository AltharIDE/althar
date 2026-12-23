//! A row's choice: one of a few words, from a menu drawn as the plan card's pickers are; without a way to change it,
//! the words alone. Choices in groups are drawn under a small heading each, apart; one that asks for more, at the end
//! of its group.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, el},
    foundations::IconName,
    primitives::{ActionButton, Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator},
};
use gpui_kit::{ElementId, ParentElement as _, SharedString};
use serde::Deserialize;

use super::{Act, ActWith, STYLES, contents, named};

/// What picking a choice asks for first.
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
    /// The group it is drawn in, under a small heading of this name.
    pub group: Option<SharedString>,
    /// Picking it asks for a label first, in place under the row; the menu never shows it as the one it is on.
    pub asks: Option<AutomationChoiceAsks>,
}

/// The choices by their group, the groups in the order they first come: those in none first.
pub(super) fn groups_of(
    options: &[AutomationChoice],
) -> Vec<(Option<SharedString>, Vec<AutomationChoice>)> {
    let mut groups: Vec<(Option<SharedString>, Vec<AutomationChoice>)> = vec![(None, Vec::new())];
    for option in options {
        match groups.iter_mut().find(|(name, _)| *name == option.group) {
            Some((_, choices)) => choices.push(option.clone()),
            None => groups.push((option.group.clone(), vec![option.clone()])),
        }
    }
    groups.retain(|(_, choices)| !choices.is_empty());
    groups
}

pub(super) struct Pick {
    pub id: ElementId,
    pub label: SharedString,
    pub value: SharedString,
    pub options: Vec<AutomationChoice>,
    pub on_change: Option<ActWith<SharedString>>,
    /// A last item of those in no group, that opens something of its own.
    pub another: Option<(SharedString, Act)>,
    /// A choice that asks for more was picked: by its value. Without it, those choices aren't offered.
    pub on_ask: Option<ActWith<SharedString>>,
    /// Set as such a pick is made, so shutting the menu doesn't take focus back to its button.
    pub away: Rc<Cell<bool>>,
}

impl Pick {
    pub(super) fn el(self) -> El {
        let shown = self
            .options
            .iter()
            .find(|option| option.value == self.value && option.asks.is_none())
            .map_or(&self.value, |option| &option.label)
            .clone();
        let Some(on_change) = self.on_change else {
            return el(&STYLES, "plain").tag("span").text(shown);
        };
        let trigger = ActionButton::new(named(&self.id, "trigger"), shown)
            .trailing_icon(IconName::ChevronD)
            .class(&STYLES, "pick");
        let away = self.away.clone();
        let mut menu = Menu::new(named(&self.id, "menu"), trigger, self.label.clone())
            .width(320.)
            .return_focus(move |_| !away.replace(false));
        for (i, (name, choices)) in groups_of(&self.options).into_iter().enumerate() {
            if i > 0 {
                menu = menu.child(MenuSeparator::new().nth(i));
            }
            let on = on_change.clone();
            let mut group = MenuRadioGroup::new(
                name.clone().unwrap_or_else(|| self.label.clone()),
                self.value.clone(),
            )
            .on_change(move |value, window, cx| on(value, window, cx));
            for option in choices {
                if option.asks.is_none() {
                    let mut item = MenuRadioItem::new(option.value, option.label);
                    if let Some(hint) = option.hint {
                        item = item.hint(hint);
                    }
                    group = group.child(item);
                } else if let Some(on) = self.on_ask.clone() {
                    let away = self.away.clone();
                    group =
                        group.child(MenuItem::new(option.label).on_select(move |_, window, cx| {
                            away.set(true);
                            on(option.value.clone(), window, cx);
                        }));
                }
            }
            if name.is_none()
                && let Some((words_of, open)) = self.another.clone()
            {
                let away = self.away.clone();
                group = group.child(MenuItem::new(words_of).on_select(move |_, window, cx| {
                    away.set(true);
                    open(window, cx);
                }));
            }
            menu = menu.child(group);
        }
        contents(menu)
    }
}
