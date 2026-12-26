//! `thread/Canvas`: `<CanvasPanel name title version latest onVersion? newer? onComment? commentAsked? selected?
//! comments? onReload? extra? bar? onBack? chip? onCommentPick? onClose fill? loading? error?>{children}</CanvasPanel>`,
//! `<CanvasLine canvas action note? />` and `<BoardsControls pages view page board zoom tool onView onPage onStep
//! onZoom onTool chip? />`.
//!
//! What is on a page canvas is a view of its own the window lays over its place (the web-content crate's): a story's
//! `<iframe>` there is the place alone, as the gallery draws an `<iframe>`, with nothing inside.

use althar_kit::foundations::picture::Picture;
use althar_kit_thread::{
    boards_controls::{BoardsControls, BoardsControlsProps, BoardsTool, BoardsView, BoardsZoom},
    canvas_line::{CanvasLine, CanvasLineProps},
    canvas_panel::{CanvasPagePlace, CanvasPanel, CanvasPanelProps},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Canvas/CanvasPanel.tsx",
        "CanvasPanel",
        canvas_panel,
    );
    registry.component(
        "src/thread/Canvas/CanvasPanel.tsx",
        "CanvasPagePlace",
        page_place,
    );
    registry.component(
        "src/thread/Canvas/CanvasLine.tsx",
        "CanvasLine",
        canvas_line,
    );
    registry.component(
        "src/thread/Canvas/BoardsControls.tsx",
        "BoardsControls",
        boards_controls,
    );
    registry.over("src/thread/Canvas/BoardsControls.tsx", "BoardsControls");
    #[cfg(feature = "chrome")]
    registry.local(
        "src/thread/Canvas/Canvas.stories.tsx",
        "InteractiveBoardsRoom",
        room::boards_room,
    );
    // where a page canvas is drawn, by a view the window lays over it
    registry.class(
        "src/thread/Canvas/Canvas.module.css#page",
        "flex: 1; min-height: 0; position: relative; background: var(--paper)",
    );
    // a picture, at its own size on the page's ground
    registry.class(
        "src/thread/Canvas/Canvas.module.css#picture",
        "flex: 1; min-height: 0; display: grid; place-items: center; padding: 20px; overflow: auto; \
         background: var(--n-2)",
    );
}

/// A panel as a story's props make it: its handlers recorded, and what is on it the story's children.
pub fn panel_of(props: &Props) -> CanvasPanel {
    let close = props.handler("onClose");
    let mut panel = CanvasPanel::new(props.id(), props.de::<CanvasPanelProps>(), move |_, _| {
        if let Some(close) = &close {
            close.call(());
        }
    });
    if let Some(on) = props.handler("onVersion") {
        panel = panel.on_version(move |version, _, _| on.call(version));
    }
    if let Some(on) = props.handler("onComment") {
        panel = panel.on_comment(move |body, aimed, _, _| {
            on.call((
                body.to_string(),
                aimed.map(|aimed| serde_json::Value::String(aimed.to_string())),
            ));
        });
    }
    if let Some(on) = props.handler("onReload") {
        panel = panel.on_reload(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onBack") {
        panel = panel.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCommentPick") {
        panel = panel.on_comment_pick(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.at("chip").and_then(|chip| chip.handler("onOpen")) {
        panel = panel.on_chip_open(move |_, _| on.call(()));
    }
    if let Some(extra) = props.node("extra") {
        panel = panel.extra(extra);
    }
    if let Some(bar) = props.node("bar") {
        panel = panel.bar(bar);
    }
    panel.children(props.children())
}

fn canvas_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    panel_of(props).into_any_element()
}

/// The place, with the picture its story stands in it.
fn page_place(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut place = CanvasPagePlace::new(props.id(), props.text("canvas"));
    let still = props
        .str("still")
        .and_then(althar_kit::foundations::picture::data_svg);
    if let Some(svg) = still {
        place = place.still(Picture::new(svg).image());
    }
    place.children(props.children()).into_any_element()
}

fn canvas_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .placed(CanvasLine::new(props.id(), props.de::<CanvasLineProps>()))
        .into_any_element()
}

/// The controls as a story's props make them, with their handlers recorded.
pub fn controls_of(props: &Props) -> BoardsControls {
    let mut controls = BoardsControls::new(props.id(), props.de::<BoardsControlsProps>());
    if let Some(on) = props.handler("onView") {
        controls = controls.on_view(move |view: BoardsView, _, _| on.call(view.value()));
    }
    if let Some(on) = props.handler("onPage") {
        controls = controls.on_page(move |page, _, _| on.call(page));
    }
    if let Some(on) = props.handler("onStep") {
        controls = controls.on_step(move |step, _, _| on.call(step));
    }
    if let Some(on) = props.handler("onZoom") {
        controls = controls.on_zoom(move |zoom, _, _| match zoom {
            BoardsZoom::To(to) => on.call(to),
            BoardsZoom::Fit => on.call("fit"),
            BoardsZoom::In => on.call("in"),
            BoardsZoom::Out => on.call("out"),
        });
    }
    if let Some(on) = props.handler("onTool") {
        controls = controls.on_tool(move |tool: BoardsTool, _, _| on.call(tool.value()));
    }
    if let Some(chip) = props.at("chip") {
        let (open, close) = (chip.handler("onOpen"), chip.handler("onClose"));
        controls = controls.chip(
            chip.text("title"),
            move |_, _| {
                if let Some(open) = &open {
                    open.call(());
                }
            },
            move |_, _| {
                if let Some(close) = &close {
                    close.call(());
                }
            },
        );
        if let Some(comment) = chip.handler("onComment") {
            controls = controls.on_chip_comment(move |_, _| comment.call(()));
        }
    }
    controls
}

fn boards_controls(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    controls_of(props).into_any_element()
}

/// `InteractiveBoardsRoom`, the story's own: a canvas of boards in an artifact's room. The room's one row is the
/// artifact's head, and the panel's versions and actions go at its end: the web portals them into the head's `end`
/// once it is laid out, which the export's first render is before. Here the panel gives them apart
/// ([`CanvasPanel::in_room`]) and the head takes them as its `end`. Its head is drawn where the chrome area is built.
#[cfg(feature = "chrome")]
mod room {
    use std::rc::Rc;

    use althar_kit::theme::colour;
    use gpui_kit::{
        AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px,
    };

    use crate::{
        data::{Data, ElementKind, Resolver, Value},
        tree::Props,
    };

    const STORY: &str = "thread-canvas--boards-in-room";

    thread_local! {
        /// What the story's component first renders, as the export followed it, resolved.
        static RENDERS: Option<Rc<Value>> = renders();
    }

    fn renders() -> Option<Rc<Value>> {
        let data = Data::new();
        let area = data.area("thread").ok()?;
        let story = area.stories.iter().find(|story| story.id == STORY)?;
        let render = Resolver::story(&data, &story.args)
            .value(&story.render)
            .ok()?;
        match &render.element()?.kind {
            ElementKind::Local(Some(renders)) => Some(Rc::new(renders.clone())),
            _ => None,
        }
    }

    /// An element's children, one by one.
    fn children(value: &Value) -> Vec<&Value> {
        match value
            .element()
            .and_then(|element| element.props.get("children"))
        {
            Some(Value::Array(children)) => children.iter().collect(),
            Some(child) => vec![child],
            None => Vec::new(),
        }
    }

    pub fn boards_room(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let Some(renders) = RENDERS.with(Clone::clone) else {
            return div().into_any_element();
        };
        // <div column, 100vh, paper><ArtifactHead … /><div flex: 1><CanvasPanel actionsIn … /></div></div>
        let parts = children(&renders);
        let (Some(head), Some(panel)) = (
            parts.first().and_then(|head| head.element()),
            parts
                .get(1)
                .and_then(|body| children(body).into_iter().next())
                .and_then(Value::element),
        ) else {
            return div().into_any_element();
        };
        let at = props.scope();
        let room =
            super::panel_of(&Props::new(&panel.props, at.child("panel"))).in_room(window, cx);
        // the head's `end`: <span style={{ display: 'inline-flex', alignItems: 'center' }} />
        let end = div().flex().items_center().child(room.actions);
        let head = super::super::artifact_head::head_of(
            &Props::new(&head.props, at.child("head")),
            Some(end.into_any_element()),
        );
        div()
            .flex()
            .flex_col()
            .h(props.frame().viewport.height)
            .bg(colour(props.theme().paper))
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .child(room.panel),
            )
            .into_any_element()
    }
}
