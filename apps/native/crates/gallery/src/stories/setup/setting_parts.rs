//! `setup/SettingParts`: the settings system's parts (`SettingInfo`, `SettingItems` and `SettingItem`, `SettingDrill`,
//! `SettingMore`, `SettingNote`, `SettingFigures`), and their stories' own `Repositories` and `Folding`, which keep
//! what is open.

use althar_kit::{
    foundations::IconName,
    primitives::{HeadingLevel, IconButton, IconButtonSize},
};
use althar_kit_setup::{
    SettingDrill, SettingFigures, SettingFiguresProps, SettingInfo, SettingItem, SettingItemProps,
    SettingItems, SettingMore, SettingNote, SettingNoteTone,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div, prelude::*};

use super::said;
use crate::tree::{Props, Registry};

const ITEM: &str = "src/setup/SettingParts/SettingItem.tsx";
const ITEM_STORIES: &str = "src/setup/SettingParts/SettingItem.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/SettingParts/SettingFigures.tsx",
        "SettingFigures",
        setting_figures,
    );
    registry.component(
        "src/setup/SettingParts/SettingInfo.tsx",
        "SettingInfo",
        setting_info,
    );
    registry.component(ITEM, "SettingItems", setting_items);
    registry.component(ITEM, "SettingItem", setting_item);
    registry.component(
        "src/setup/SettingParts/SettingDrill.tsx",
        "SettingDrill",
        setting_drill,
    );
    registry.component(
        "src/setup/SettingParts/SettingMore.tsx",
        "SettingMore",
        setting_more,
    );
    registry.component(
        "src/setup/SettingParts/SettingNote.tsx",
        "SettingNote",
        setting_note,
    );
    // `<InSettingsPage.Provider value>`: what it holds is on a settings page.
    registry.component(
        "src/setup/SettingParts/inSettingsPage.ts",
        "InSettingsPage",
        |props, _, _| {
            althar_kit_setup::InSettingsPage::provide(div().children(props.children()))
                .into_any_element()
        },
    );
    registry.local(ITEM_STORIES, "Repositories", repositories);
    registry.local(ITEM_STORIES, "Folding", folding);
}

fn setting_figures(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut figures = SettingFigures::new(props.de::<SettingFiguresProps>().items);
    if let Some(foot) = said(props, "foot") {
        figures = figures.foot(foot);
    }
    figures.into_any_element()
}

fn setting_info(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut info = SettingInfo::new(props.id(), said(props, "children").unwrap_or("".into()))
        .words(props.text("children"));
    if let Some(label) = props
        .at("text")
        .and_then(|text| text.get::<SharedString>("label"))
    {
        info = info.label(label);
    }
    info.into_any_element()
}

fn setting_items(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut items = SettingItems::new(props.id()).items(props.children());
    if let Some(label) = props.get::<SharedString>("label") {
        items = items.label(label);
    }
    items.into_any_element()
}

fn setting_item(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut item = SettingItem::new(props.id(), said(props, "name").unwrap_or("".into()))
        .props(props.de::<SettingItemProps>());
    if let Some(mark) = props.node("mark") {
        item = item.mark(mark);
    }
    if let Some(detail) = said(props, "detail") {
        item = item.detail(detail);
    }
    if let Some(aside) = said(props, "aside") {
        item = item.aside(aside);
    }
    if let Some(actions) = props.node("actions") {
        item = item.actions(actions);
    }
    if let Some(control) = props.node("control") {
        item = item.control(control);
    }
    if let Some(on) = props.handler("onOpen") {
        item = item.on_open(move |_, _| on.call(()));
    }
    if let Some(open) = props.node("open") {
        item = item.open(open);
    }
    item.into_any_element()
}

fn setting_drill(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut drill = SettingDrill::new(
        props.id(),
        props.text("title"),
        props.text("back"),
        div().children(props.children()),
    );
    if let Some(aside) = said(props, "aside") {
        drill = drill.aside(aside);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        drill = drill.heading_level(heading_level(level));
    }
    if let Some(on) = props.handler("onBack") {
        drill = drill.on_back(move |_, _| on.call(()));
    }
    drill.into_any_element()
}

/// A heading's rank from its number, as the web's `HeadingLevel`.
pub(super) fn heading_level(level: u8) -> HeadingLevel {
    match level {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

fn setting_more(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    SettingMore::new(
        props.id(),
        props.text("label"),
        div().children(props.children()),
    )
    .default_open(props.bool("defaultOpen"))
    .into_any_element()
}

fn setting_note(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut note = SettingNote::new(said(props, "children").unwrap_or("".into()))
        .tone(props.get::<SettingNoteTone>("tone").unwrap_or_default());
    if let Some(action) = props.node("action") {
        note = note.action(action);
    }
    note.into_any_element()
}

/// A paragraph as a browser draws a bare `<p>`: a block with a line's height above and under it (`margin: 1em 0`).
fn paragraph(words: impl Into<SharedString>, window: &Window) -> impl IntoElement {
    let em = window.text_style().font_size.to_pixels(window.rem_size());
    div().my(em).child(words.into())
}

/// `Repositories`: what a page keeps, as modules: repositories, what Run starts. One that opens goes in, in place of
/// the list, under its name and a round way back to it.
fn repositories(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| None::<SharedString>);
    if let Some(name) = open.read(cx).clone() {
        let body = paragraph(
            format!("What {name} does as a task's folder is made and goes."),
            window,
        );
        return SettingDrill::new((id, "drill"), name, "Running", body)
            .aside("Setup and teardown")
            .on_back(move |_, cx| {
                open.update(cx, |open, cx| {
                    *open = None;
                    cx.notify();
                });
            })
            .into_any_element();
    }
    let fresh = props.str("fresh");
    let mut items = SettingItems::new((id.clone(), "list")).label("Repositories");
    for name in ["kestrel", "kestrel-mobile"] {
        let open = open.clone();
        items = items.item(
            SettingItem::new((id.clone(), name), name)
                .icon(IconName::Folder)
                .detail("2 commands · 1 file copied")
                .aside("By an agent")
                .fresh(fresh == Some(name))
                .on_open(move |_, cx| {
                    open.update(cx, |open, cx| {
                        *open = Some(name.into());
                        cx.notify();
                    });
                }),
        );
    }
    items
        .item(
            SettingItem::new((id.clone(), "test"), "Test")
                .icon(IconName::Terminal)
                .detail("bun run test")
                .mono(true)
                .aside("kestrel")
                .actions(
                    IconButton::new((id, "remove"), IconName::Close, "Remove Test")
                        .size(IconButtonSize::Small),
                ),
        )
        .into_any_element()
}

/// `Folding`: one that folds open under itself, flat, rather than going in; open at first.
fn folding(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let opened = window.use_keyed_state((id.clone(), "opened"), cx, |_, _| true);
    let now = *opened.read(cx);
    SettingItems::new((id.clone(), "list"))
        .item(
            SettingItem::new((id, "kestrel"), "kestrel")
                .icon(IconName::Folder)
                .detail("Folds open under itself")
                .opened(now)
                .open(paragraph("What it holds, flat.", window))
                .on_open(move |_, cx| {
                    opened.update(cx, |opened, cx| {
                        *opened = !*opened;
                        cx.notify();
                    });
                }),
        )
        .into_any_element()
}
