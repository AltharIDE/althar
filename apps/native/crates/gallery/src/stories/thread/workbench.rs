//! `thread/Workbench`: `<Workbench width min max edge? onWidth …>{children}</Workbench>`. No story of its own: it
//! shows inside others' (`Code`, `TaskFace`).

use althar_kit::{css::El, primitives::Edge};
use althar_kit_thread::{part::IntoEl as _, workbench::Workbench};
use gpui_kit::{App, IntoElement, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Workbench/Workbench.tsx",
        "Workbench",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let children = held(props.nodes("children"), window, cx);
    let mut bench = Workbench::new(
        props.id(),
        props.f32("width").unwrap_or_default(),
        props.f32("min").unwrap_or_default(),
        props.f32("max").unwrap_or_default(),
    )
    .held(children);
    if props.str("edge") == Some("end") {
        bench = bench.edge(Edge::End);
    }
    if let Some(on) = props.handler("onWidth") {
        bench = bench.on_width(move |width, _, _| on.call(width));
    }
    if let Some(on) = props.handler("onCommit") {
        bench = bench.on_commit(move |width, _, _| on.call(width));
    }
    if let Some(on) = props.handler("onReset") {
        bench = bench.on_reset(move |_, _| on.call(()));
    }
    bench.into_el(window, cx)
}
