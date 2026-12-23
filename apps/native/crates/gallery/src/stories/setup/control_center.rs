//! `setup/ControlCenter`: the panel and its parts, each made from a story's props.

use althar_kit::{foundations::brands::Brand, primitives::HeadingLevel};
use althar_kit_setup::control_center::{
    AgentGlance, ControlAgents, ControlCenter, ControlDetail, ControlGrid, ControlLine,
    ControlLink, ControlMarks, ControlModule, ControlPart, ControlPicture, ControlPlace,
    ControlToggle, ControlTone, ControlWords, DockPreview, MarkGlance,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window, div};
use serde::Deserialize as _;

use crate::{
    data::{ElementKind, Value},
    stories::primitives::popover::opener,
    tree::{Props, Registry},
};

const MODULE: &str = "src/setup/ControlCenter/ControlCenter.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ControlCenter", control_center);
    registry.component(MODULE, "ControlGrid", control_grid);
    registry.component(MODULE, "ControlModule", control_module);
    registry.component(MODULE, "ControlToggle", control_toggle);
    registry.component(MODULE, "ControlLine", control_line);
    registry.component(MODULE, "ControlAgents", control_agents);
    registry.component(MODULE, "ControlMarks", control_marks);
    registry.component(MODULE, "ControlWords", control_words);
    registry.component(MODULE, "ControlPicture", control_picture);
    registry.component(MODULE, "DockPreview", dock_preview);
    registry.component(MODULE, "ControlDetail", control_detail);
    registry.component(MODULE, "ControlSheet", |props, _, _| {
        ControlPart::sheet()
            .children(props.children())
            .into_any_element()
    });
    registry.component(MODULE, "ControlFoot", |props, _, _| {
        ControlPart::foot()
            .children(props.children())
            .into_any_element()
    });
    registry.component(MODULE, "ControlFootStart", |props, _, _| {
        ControlPart::foot_start()
            .children(props.children())
            .into_any_element()
    });
    registry.component(MODULE, "ControlLink", control_link);
}

/// A node, or nothing drawn where the story gives none.
fn node(props: &Props, key: &str) -> AnyElement {
    props.node(key).unwrap_or_else(|| div().into_any_element())
}

fn control_center(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut center = ControlCenter::new(props.id(), opener(props, "trigger"));
    if let Some(width) = props.f32("width") {
        center = center.width(width);
    }
    if let Some(label) = props
        .at("text")
        .and_then(|text| text.get::<String>("label"))
    {
        center = center.label(label);
    }
    if let Some(open) = props.get::<bool>("open") {
        center = center.open(open);
    }
    if props.bool("defaultOpen") {
        center = center.default_open(true);
    }
    if let Some(on) = props.handler("onOpenChange") {
        center = center.on_open_change(move |open, _, _| on.call(open));
    }
    center.children(props.children()).into_any_element()
}

fn control_grid(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut grid = ControlGrid::new();
    if let Some(columns) = props.get::<u32>("columns") {
        grid = grid.columns(columns);
    }
    if let Some(row) = props.f32("row") {
        grid = grid.row(row);
    }
    grid.children(props.children()).into_any_element()
}

/// The words a part's name takes from what it holds, as the web joins them.
fn said(props: &Props, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| props.text(key).to_string())
        .filter(|words| !words.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a module's parts say in its name, as the web's button is named by its contents.
fn contents(value: &Value, said: &mut Vec<String>) {
    match value {
        Value::String(words) => said.push(words.to_string()),
        Value::Array(values) => values.iter().for_each(|value| contents(value, said)),
        Value::Element(element) => {
            let prop = |key: &str| element.props.get(key).unwrap_or(&Value::Null);
            let component = match &element.kind {
                ElementKind::Component(_) => &*element.name,
                _ => "",
            };
            match component {
                "ControlAgents" => said.extend(
                    read::<AgentGlance>(prop("agents"))
                        .iter()
                        .map(AgentGlance::said),
                ),
                "ControlMarks" => said.extend(
                    read::<MarkGlance>(prop("marks"))
                        .iter()
                        .map(MarkGlance::said),
                ),
                "ControlLine" => {
                    let mut words = Vec::new();
                    contents(prop("children"), &mut words);
                    let tone = prop("tone")
                        .str()
                        .filter(|tone| *tone == "yours")
                        .map(|_| ControlTone::Yours);
                    said.push(ControlLine::said(tone, &words.join(" ")));
                }
                "ControlWords" => {
                    contents(prop("title"), said);
                    contents(prop("line"), said);
                }
                _ => contents(prop("children"), said),
            }
        }
        _ => {}
    }
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Vec<T> {
    Vec::<T>::deserialize(value).unwrap_or_default()
}

fn control_module(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut name = vec![said(props, &["title", "aside"])];
    if let Some(children) = props.raw("children") {
        contents(children, &mut name);
    }
    let mut module = ControlModule::new(props.id(), props.text("title"))
        .name(name.join(" "))
        .place(props.get::<ControlPlace>("place"));
    if let Some(aside) = props.node("aside") {
        module = module.aside(aside);
    }
    if let Some(on_click) = props.handler("onClick") {
        module = module.on_click(on_click.listener());
    }
    module.children(props.children()).into_any_element()
}

fn control_toggle(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut toggle = ControlToggle::new(
        props.id(),
        props.text("title"),
        props.bool("on"),
        node(props, "glyph"),
    )
    .opens_name(said(props, &["title", "line"]))
    .place(props.get::<ControlPlace>("place"));
    if let Some(line) = props.node("line") {
        toggle = toggle.line(line);
    }
    if let Some(on_change) = props.handler("onChange") {
        toggle = toggle.on_change(move |on, _, _| on_change.call(on));
    }
    if let Some(on_open) = props.handler("onOpen") {
        toggle = toggle.on_open(on_open.listener());
    }
    toggle.into_any_element()
}

fn control_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let line = ControlLine::new(props.get::<ControlTone>("tone"));
    match props.raw("children") {
        Some(Value::String(words)) => line.words(words.to_string()),
        _ => line.children(props.children()),
    }
    .into_any_element()
}

fn control_agents(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ControlAgents::new(props.get::<Vec<AgentGlance>>("agents").unwrap_or_default())
        .into_any_element()
}

fn control_marks(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ControlMarks::new(props.get::<Vec<MarkGlance>>("marks").unwrap_or_default()).into_any_element()
}

fn control_words(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut words = ControlWords::new(node(props, "title")).brand(props.get::<Brand>("brand"));
    if let Some(line) = props.node("line") {
        words = words.line(line);
    }
    if let Some(mark) = props.node("mark") {
        words = words.mark(mark);
    }
    words.into_any_element()
}

fn control_picture(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut picture = ControlPicture::new(
        props.id(),
        props.text("title"),
        props.text("name"),
        node(props, "picture"),
    )
    .place(props.get::<ControlPlace>("place"));
    if let Some(on_click) = props.handler("onClick") {
        picture = picture.on_click(on_click.listener());
    }
    picture.into_any_element()
}

fn dock_preview(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dock = DockPreview::new(node(props, "picture")).named(props.text("name"));
    if let Some(size) = props.f32("size") {
        dock = dock.size(size);
    }
    dock.into_any_element()
}

fn control_detail(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut detail = ControlDetail::new(props.id(), props.text("title"));
    if let Some(level) = props.get::<u8>("headingLevel") {
        detail = detail.heading_level(match level {
            1 => HeadingLevel::H1,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            6 => HeadingLevel::H6,
            _ => HeadingLevel::H2,
        });
    }
    if let Some(aside) = props.node("aside") {
        detail = detail.aside(aside);
    }
    if let Some(beside) = props.node("beside") {
        detail = detail.beside(beside);
    }
    if let Some(on_back) = props.handler("onBack") {
        detail = detail.on_back(on_back.listener());
    }
    detail.children(props.children()).into_any_element()
}

fn control_link(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut link = ControlLink::new(props.id(), props.text("title"), node(props, "picture"))
        .off(props.bool("off"));
    if let Some(on_click) = props.handler("onClick") {
        link = link.on_click(on_click.listener());
    }
    link.into_any_element()
}
