//! `primitives/Menu`: `<Menu trigger label note? descriptions? placement? align? width? defaultOpen?>{items}</Menu>`,
//! and its items: MenuItem, MenuRadioGroup with MenuRadioItem, MenuCheckboxItem, MenuGroup, MenuSeparator,
//! MenuSegments, MenuSwitchItem.

use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};

use althar_kit::{
    foundations::{Icon, IconName},
    primitives::{
        Button, ItemProps, Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuProps, MenuRadioGroup,
        MenuRadioItem, MenuSegment, MenuSegments, MenuSeparator, MenuSwitchItem, MenuTone,
    },
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div};

use super::popover::opener;
use crate::tree::{Props, Registry};

const MENU: &str = "src/primitives/Menu/Menu.tsx";
const STORIES: &str = "src/primitives/Menu/Menu.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MENU, "Menu", menu);
    registry.component(MENU, "MenuItem", item);
    registry.component(MENU, "MenuRadioGroup", radio_group);
    registry.component(MENU, "MenuRadioItem", radio_item);
    registry.component(MENU, "MenuCheckboxItem", checkbox_item);
    registry.component(MENU, "MenuGroup", group);
    registry.component(MENU, "MenuSeparator", separator);
    registry.component(MENU, "MenuSegments", segments);
    registry.component(MENU, "MenuSwitchItem", switch_item);
    registry.local(STORIES, "EffortMenu", effort_menu);
    registry.local(STORIES, "AccountsMenu", accounts_menu);
}

fn menu(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut menu = Menu::new(props.id(), opener(props, "trigger"), props.text("label"))
        .props(props.de::<MenuProps>());
    if let Some(on) = props.handler("onOpenChange") {
        menu = menu.on_open_change(move |open, _, _| on.call([open]));
    }
    menu.children(props.children()).into_any_element()
}

fn item(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut item = MenuItem::new(props.text("children")).props(props.de::<ItemProps>());
    if let Some(icon) = props.get::<IconName>("icon") {
        item = item.icon(icon);
    }
    if let Some(tone) = props.get::<MenuTone>("tone") {
        item = item.tone(tone);
    }
    item = item.quiet(props.bool("quiet"));
    if let Some(on) = props.handler("onSelect") {
        item = item.on_select(move |pick, _, _| on.call([pick]));
    }
    item.into_any_element()
}

fn radio_group(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // Kept by the story's own component where it holds the choice.
    let held = props.held("value", "onChange", window, cx);
    let value = held
        .as_ref()
        .and_then(|held| held.read(cx).clone())
        .unwrap_or_else(|| props.text("value"));
    let mut group = MenuRadioGroup::new(props.text("label"), value);
    if let Some(on) = props.handler("onChange") {
        group = group.on_change(move |value, window, cx| {
            on.call([value.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
        });
    }
    group.children(props.children()).into_any_element()
}

fn radio_item(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    MenuRadioItem::new(props.text("value"), props.text("children"))
        .props(props.de::<ItemProps>())
        .into_any_element()
}

fn checkbox_item(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut item = MenuCheckboxItem::new(props.text("children"), props.bool("checked"))
        .props(props.de::<ItemProps>());
    if let Some(on) = props.handler("onCheckedChange") {
        item = item.on_checked_change(move |checked, _, _| on.call([checked]));
    }
    item.into_any_element()
}

fn group(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    MenuGroup::new(props.text("label"))
        .children(props.children())
        .into_any_element()
}

/// Each of a story's is made here, so it is told apart by the element it stands for.
fn separator(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let nth = BuildHasherDefault::<DefaultHasher>::default().hash_one(props.id());
    MenuSeparator::new().nth(nth as usize).into_any_element()
}

fn segments(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let options = props.get::<Vec<MenuSegment>>("options").unwrap_or_default();
    // Kept by the story's own component where it holds the choice.
    let held = props.held("value", "onChange", window, cx);
    let value = held
        .as_ref()
        .and_then(|held| held.read(cx).clone())
        .unwrap_or_else(|| props.text("value"));
    let mut segments = MenuSegments::new(props.text("label"), value, options);
    if let Some(on) = props.handler("onChange") {
        segments = segments.on_change(move |value, window, cx| {
            on.call([value.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
        });
    }
    segments.into_any_element()
}

fn switch_item(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // Kept by the story's own component where it holds whether it is on.
    let held = props.held_as::<bool>("checked", "onCheckedChange", window, cx);
    let checked = held
        .as_ref()
        .and_then(|held| *held.read(cx))
        .unwrap_or_else(|| props.bool("checked"));
    let mut item = MenuSwitchItem::new(props.text("children"), checked)
        .held(props.bool("held"))
        .disabled(props.bool("disabled"));
    if let Some(note) = props.str("note") {
        item = item.note(note.to_owned());
    }
    if let Some(description) = props.str("description") {
        item = item.description(description.to_owned());
    }
    if let Some(on) = props.handler("onCheckedChange") {
        item = item.on_checked_change(move |checked, window, cx| {
            on.call([checked]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(checked));
                window.refresh();
            }
        });
    }
    if let Some(on) = props.handler("onHeld") {
        item = item.on_held(move |_, _| on.call(()));
    }
    item.into_any_element()
}

/// The props a story's own menu is given over its own (`{...props}`): where it opens, whether open.
fn given(props: &Props, label: &str, width: f32) -> MenuProps {
    let mut given = props.de::<MenuProps>();
    given.label = SharedString::from(label.to_owned());
    given.width = given.width.or(Some(width));
    given
}

/// `EffortMenu`: the effort chosen, kept as its `useState` keeps it, says itself on the trigger and in the menu.
fn effort_menu(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let effort = window.use_keyed_state((id.clone(), "effort"), cx, |_, _| {
        SharedString::from("High")
    });
    let now = effort.read(cx).clone();
    let trigger = Button::new((id.clone(), "trigger"), format!("Effort: {now} "))
        .inline(Icon::new(IconName::ChevronD).size(10.));
    let radios = MenuRadioGroup::new("Effort", now.clone())
        .on_change(move |value, window, cx| {
            effort.update(cx, |effort, _| *effort = value);
            window.refresh();
        })
        .children(["Low", "Medium", "High", "Max"].map(|each| {
            let item = MenuRadioItem::new(each, each);
            match each {
                "Max" => item.hint("slower").into_any_element(),
                _ => item.into_any_element(),
            }
        }));
    let menu = Menu::new(id, trigger, "Effort")
        .props(given(props, "Effort", 220.))
        .child(radios)
        .child(MenuSeparator::new())
        .child(
            MenuItem::new("Set the default")
                .icon(IconName::Gear)
                .on_select(|_, _, _| {}),
        )
        .child(
            MenuItem::new("Lock for this task")
                .icon(IconName::Lock)
                .disabled(true)
                .on_select(|_, _, _| {}),
        );
    // Its trigger is a button, as wide as its words.
    div().flex().child(menu).into_any_element()
}

/// `AccountsMenu`: the accounts on, kept as its `useState` keeps them, named on the trigger; the last one on stays on.
fn accounts_menu(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let on = window.use_keyed_state((id.clone(), "on"), cx, |_, _| {
        vec![SharedString::from("Personal"), SharedString::from("Work")]
    });
    let now = on.read(cx).clone();
    let named = now
        .iter()
        .map(|one| one.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
    let trigger = Button::new((id.clone(), "trigger"), format!("Accounts: {named}"));
    let items = ["Personal", "Work", "Client"].map(|account| {
        let checked = now.iter().any(|one| one == account);
        let on = on.clone();
        MenuCheckboxItem::new(account, checked)
            .disabled(now.len() == 1 && checked)
            .keep_open(true)
            .on_checked_change(move |checked, window, cx| {
                on.update(cx, |on, _| match checked {
                    true => on.push(account.into()),
                    false => on.retain(|one| one != account),
                });
                window.refresh();
            })
            .into_any_element()
    });
    let menu = Menu::new(id, trigger, "Accounts")
        .props(given(props, "Accounts", 240.))
        .child(MenuGroup::new("Works on").children(items));
    div().flex().child(menu).into_any_element()
}
