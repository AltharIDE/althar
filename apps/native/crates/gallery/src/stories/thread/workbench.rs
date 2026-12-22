//! `thread/Workbench`: `<Workbench width min max edge? onWidth …>{children}</Workbench>`. No story of its own: it
//! shows inside others' (`Code`, `TaskFace`).

use althar_kit::{css::El, primitives::Edge};
use althar_kit_reads::markdown::Markdown;
use althar_kit_thread::{
    part::{Held, IntoEl as _},
    task_face::TaskFace,
    workbench::Workbench,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use super::flow::held;
use crate::{
    stories::reads::code,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Workbench/Workbench.tsx",
        "Workbench",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    registry.story("thread-code--on-the-workbench", on_the_workbench);
}

/// `OnTheWorkbench`: a file beside the thread, as wide as its edge is dragged, which the story keeps.
fn on_the_workbench(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let kept = window.use_keyed_state((id.clone(), "width"), cx, |_, _| 460_f32);
    let width = *kept.read(cx);
    let panel = code::the_panel(
        (id.clone(), "panel").into(),
        code::fixture("limitsFound"),
        Some(code::task()),
        Some(code::fixture("limitsRead")),
        code::fixture("limitsChange"),
        false,
        window,
        cx,
    );
    let bench = Workbench::new((id.clone(), "bench"), width, 360., 760.)
        .on_width(move |width, _, cx| {
            kept.update(cx, |kept, cx| {
                *kept = width;
                cx.notify();
            })
        })
        .held([Held::any(panel)])
        .into_el(window, cx);
    let said = Markdown::new((id.clone(), "said"), code::SAID);
    let face = TaskFace::new((id, "face"))
        .composer(div().h(px(80.)))
        .panel_width(width)
        .panel(bench)
        .held([Held::any(div().px(px(8.)).child(said))])
        .into_el(window, cx);
    div()
        .w_full()
        .h(window.viewport_size().height)
        .child(face)
        .into_any_element()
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
