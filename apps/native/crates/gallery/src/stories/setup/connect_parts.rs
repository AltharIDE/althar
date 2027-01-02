//! `setup/ConnectParts`: what a step of a connector's card is made of. The stories' own `Kept` field keeps what is
//! typed in; the native field keeps it itself, so the part is drawn from what `Kept` renders.

use althar_kit::css::El;
use althar_kit_setup::{
    Bit, ConnectActions, ConnectAlign, ConnectCan, ConnectChecks, ConnectClip, ConnectCode,
    ConnectCodeText, ConnectFacts, ConnectFactsRow, ConnectField, ConnectFieldType, ConnectFound,
    ConnectFoundTone, ConnectPermission, ConnectPerms, ConnectPermsText, ConnectRun, ConnectSteps,
    ConnectStepsText, ConnectText, ConnectTone, ConnectWaiting, Said,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Node, Props, Registry};

const PARTS: &str = "src/setup/ConnectCard/ConnectParts.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PARTS, "ConnectText", connect_text);
    registry.component(PARTS, "ConnectFound", connect_found);
    registry.component(PARTS, "ConnectActions", connect_actions);
    registry.component(PARTS, "ConnectWaiting", connect_waiting);
    registry.component(PARTS, "ConnectCode", connect_code);
    registry.component(PARTS, "ConnectSteps", connect_steps);
    registry.component(PARTS, "ConnectPerms", connect_perms);
    registry.component(PARTS, "ConnectFacts", connect_facts);
    registry.component(PARTS, "ConnectClip", connect_clip);
    registry.component(PARTS, "ConnectField", connect_field);
    registry.component(PARTS, "ConnectChecks", connect_checks);
}

/// One node as words: its text, a bold run in the line (`<b>`, which the part's CSS sets), or what it draws.
fn bit(node: Node) -> Bit {
    if let Some(text) = node.text() {
        return Bit::Words(text);
    }
    if let Some(element) = node.element()
        && element.is_html()
        && matches!(&*element.name, "b" | "strong")
        && let Some(props) = node.props()
    {
        return Bit::Inline(
            El::new()
                .tag(if &*element.name == "b" { "b" } else { "strong" })
                .text(props.text("children"))
                .into_any_element(),
        );
    }
    Bit::Inline(node.into_any_element())
}

/// A `ReactNode` prop as words with bold in them, or what it draws.
pub(super) fn rich(props: &Props, key: &str) -> Option<Said> {
    let nodes = props.nodes(key);
    if nodes.is_empty() {
        return None;
    }
    if nodes.iter().all(|node| node.text().is_some()) {
        return Some(Said::Words(props.text(key)));
    }
    Some(Said::Line(nodes.into_iter().map(bit).collect()))
}

/// A line of words with bold runs, where that is all it holds.
fn runs(props: &Props, key: &str) -> Option<Vec<ConnectRun>> {
    props
        .nodes(key)
        .into_iter()
        .map(|node| {
            if let Some(text) = node.text() {
                return Some(ConnectRun::Words(text));
            }
            let element = node.element()?;
            (element.is_html() && matches!(&*element.name, "b" | "strong")).then(|| {
                node.props()
                    .map(|props| ConnectRun::Bold(props.text("children")))
            })?
        })
        .collect()
}

fn connect_text(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    if let Some(runs) = runs(props, "children") {
        return ConnectText::runs(props.id(), runs)
            .tone(props.get("tone").unwrap_or(ConnectTone::Body))
            .into_any_element();
    }
    ConnectText::new(props.id(), rich(props, "children").unwrap_or("".into()))
        .tone(props.get("tone").unwrap_or(ConnectTone::Body))
        .into_any_element()
}

fn connect_found(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectFound::new(props.id(), rich(props, "children").unwrap_or("".into()))
        .tone(props.get("tone").unwrap_or(ConnectFoundTone::Ok))
        .into_any_element()
}

fn connect_actions(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectActions::new(props.id())
        .primary(props.bool("primary"))
        .align(props.get("align").unwrap_or(ConnectAlign::Center))
        // Its children are its flex items themselves, as on the web (`.primary > button` grows them): drawn as they
        // are, not each in a line of its own.
        .children(Props::new(props.value(), props.scope().with_placed(true)).children())
        .into_any_element()
}

fn connect_waiting(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectWaiting::new(props.id(), rich(props, "children").unwrap_or("".into())).into_any_element()
}

fn connect_code(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectCode::new(props.id(), props.text("code"))
        .compact(props.bool("compact"))
        .text(props.get::<ConnectCodeText>("text").unwrap_or_default())
        .into_any_element()
}

fn connect_steps(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let items = props
        .nodes("items")
        .into_iter()
        .map(|node| match node.text() {
            Some(text) => Said::Words(text),
            None => Said::Element(node.into_any_element()),
        });
    ConnectSteps::new(props.id(), items)
        .text(props.get::<ConnectStepsText>("text").unwrap_or_default())
        .into_any_element()
}

fn connect_perms(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectPerms::new(
        props.id(),
        props
            .get::<Vec<ConnectPermission>>("rows")
            .unwrap_or_default(),
    )
    .fold(props.bool("fold"))
    .mono(props.bool("mono"))
    .text(props.get::<ConnectPermsText>("text").unwrap_or_default())
    .into_any_element()
}

fn connect_facts(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let rows = props
        .list("rows")
        .into_iter()
        .map(|row| ConnectFactsRow {
            label: row.text("label"),
            value: rich(&row, "value").unwrap_or("".into()),
            mono: row.bool("mono"),
        })
        .collect();
    ConnectFacts::new(props.id(), rows).into_any_element()
}

fn connect_clip(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut clip = ConnectClip::new(props.id(), props.text("what"), props.text("shown"))
        .busy(props.bool("busy"));
    if let Some(heard) = props.handler("onUse") {
        clip = clip.on_use(move |_, _| heard.call(()));
    }
    clip.into_any_element()
}

fn connect_field(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut field = ConnectField::new(props.id(), props.text("label"), props.text("value"))
        .busy(props.bool("busy"))
        .mono(props.bool("mono"))
        .focus(props.bool("focus"))
        .kind(props.get("type").unwrap_or(ConnectFieldType::Text));
    if let Some(submit) = props.get::<SharedString>("submit") {
        field = field.submit(submit);
    }
    if let Some(placeholder) = props.get::<SharedString>("placeholder") {
        field = field.placeholder(placeholder);
    }
    if let Some(error) = props.get::<SharedString>("error") {
        field = field.error(error);
    }
    if let Some(hint) = rich(props, "hint") {
        field = field.hint(hint);
    }
    if let Some(heard) = props.handler("onChange") {
        field = field.on_change(move |value, _, _| heard.call(value.to_string()));
    }
    if let Some(heard) = props.handler("onSubmit") {
        field = field.on_submit(move |_, _| heard.call(()));
    }
    field.into_any_element()
}

fn connect_checks(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ConnectChecks::new(
        props.id(),
        props.text("label"),
        props.get::<Vec<ConnectCan>>("items").unwrap_or_default(),
    )
    .into_any_element()
}
