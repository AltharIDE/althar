//! `setup/Preferences`: the app's own preferences, as sections of rows.

use althar_kit_setup::{SettingGroup, SettingList, SettingSwitch};
use gpui_kit::{AnyElement, App, IntoElement, Window, prelude::*};

use super::{said, setting_parts::heading_level};
use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Preferences/Preferences.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SettingList", setting_list);
    registry.component(MODULE, "SettingGroup", setting_group);
    registry.component(MODULE, "SettingSwitch", setting_switch);
}

fn setting_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    SettingList::new()
        .children(props.children())
        .into_any_element()
}

fn setting_group(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut group = SettingGroup::new(props.id(), props.text("title")).children(props.children());
    if let Some(note) = said(props, "note") {
        group = group.note(note);
    }
    if let Some(action) = props.node("action") {
        group = group.action(action);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        group = group.heading_level(heading_level(level));
    }
    group.into_any_element()
}

fn setting_switch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on = props.handler("onChange");
    let mut switch = SettingSwitch::build(
        props.id(),
        props.text("title"),
        props.bool("checked"),
        props.bool("disabled"),
        on.map(|on| {
            std::rc::Rc::new(move |checked: bool, _: &mut Window, _: &mut App| on.call(checked))
                as _
        }),
    )
    .indent(props.bool("indent"));
    if let Some(note) = said(props, "note") {
        switch = switch.note(note);
    }
    if let Some(more) = said(props, "more") {
        switch = switch.more(more);
    }
    if let Some(glyph) = props.node("glyph") {
        switch = switch.glyph(glyph);
    }
    if let Some(mark) = props.node("mark") {
        switch = switch.mark(mark);
    }
    if let Some(under) = props.node("under") {
        switch = switch.under(under);
    }
    switch.into_any_element()
}
