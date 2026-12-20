//! `primitives/Menu`: `<Menu trigger label note? descriptions? placement? align? width? defaultOpen?>{items}</Menu>`,
//! and its items: MenuItem, MenuRadioGroup with MenuRadioItem, MenuCheckboxItem, MenuGroup, MenuSeparator,
//! MenuSegments, MenuSwitchItem.

use althar_kit::{
    foundations::IconName,
    primitives::{
        ItemProps, Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuProps, MenuRadioGroup,
        MenuRadioItem, MenuSegment, MenuSegments, MenuSeparator, MenuSwitchItem, MenuTone,
    },
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use super::popover::opener;
use crate::tree::{Props, Registry};

const MENU: &str = "src/primitives/Menu/Menu.tsx";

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

fn radio_group(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut group = MenuRadioGroup::new(props.text("label"), props.text("value"));
    if let Some(on) = props.handler("onChange") {
        group = group.on_change(move |value, _, _| on.call([value.to_string()]));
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

fn separator(_: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    MenuSeparator::new().into_any_element()
}

fn segments(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let options = props.get::<Vec<MenuSegment>>("options").unwrap_or_default();
    let mut segments = MenuSegments::new(props.text("label"), props.text("value"), options);
    if let Some(on) = props.handler("onChange") {
        segments = segments.on_change(move |value, _, _| on.call([value.to_string()]));
    }
    segments.into_any_element()
}

fn switch_item(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut item = MenuSwitchItem::new(props.text("children"), props.bool("checked"))
        .held(props.bool("held"))
        .disabled(props.bool("disabled"));
    if let Some(note) = props.str("note") {
        item = item.note(note.to_owned());
    }
    if let Some(description) = props.str("description") {
        item = item.description(description.to_owned());
    }
    if let Some(on) = props.handler("onCheckedChange") {
        item = item.on_checked_change(move |checked, _, _| on.call([checked]));
    }
    if let Some(on) = props.handler("onHeld") {
        item = item.on_held(move |_, _| on.call(()));
    }
    item.into_any_element()
}
