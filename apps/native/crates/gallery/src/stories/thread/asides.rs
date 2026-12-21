//! `thread/Asides`: `<AsidePill mark asides older? current onPick onNew onClear? onClearOlder? coordinatorWords? newKbd?
//! searchKbd? searching? onSearchingChange? onSearch?>` and `<AsideMoves onMakeTask note?>`.

use althar_kit::{css::El, foundations::HalftoneMark};
use althar_kit_thread::{
    asides::{Aside, AsideMoves, AsidePill},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, SharedString, Styled as _, Window, px};
use serde::Deserialize;

use crate::tree::{Props, Registry};

const ASIDES: &str = "src/thread/Asides/Asides.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(ASIDES, "AsidePill", |props, window, cx| {
        pill(props, window, cx).into_any_element()
    });
    registry.component(ASIDES, "AsideMoves", |props, window, cx| {
        moves(props, window, cx).into_any_element()
    });
}

/// What the pill's `style` places: where a story floats it over a column.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Floated {
    position: Option<String>,
    top: Option<f32>,
    left: Option<f32>,
    right: Option<f32>,
}

pub fn pill(props: &Props, window: &mut Window, cx: &mut App) -> El {
    // The coordinator's mark, as the story gives it: a halftone mark, made as often as the pill draws one.
    let nodes = props.nodes("mark");
    let (size, rise) = nodes
        .first()
        .and_then(|node| node.props())
        .map(|mark| (mark.f32("size").unwrap_or(15.), mark.bool("rise")))
        .unwrap_or((15., false));
    let id = props.id();
    let mark_id = id.clone();
    let on_pick = props.handler("onPick");
    let on_new = props.handler("onNew");
    let mut pill = AsidePill::new(
        id,
        move |_, _| {
            HalftoneMark::new((mark_id.clone(), "mark"))
                .size(size)
                .rise(rise)
                .into_any_element()
        },
        props.get::<Vec<Aside>>("asides").unwrap_or_default(),
        props.get::<SharedString>("current"),
        move |picked, _, _| {
            if let Some(on) = &on_pick {
                on.call((picked.map(|id| id.to_string()),));
            }
        },
        move |_, _| {
            if let Some(on) = &on_new {
                on.call(());
            }
        },
    )
    .older(props.get::<Vec<Aside>>("older").unwrap_or_default())
    .coordinator_words(
        props
            .get::<Vec<SharedString>>("coordinatorWords")
            .unwrap_or_default(),
    );
    if let Some(on) = props.handler("onClear") {
        pill = pill.on_clear(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onClearOlder") {
        pill = pill.on_clear_older(move |ids, _, _| {
            // One argument, the ids: a list alone would be read as an argument each.
            on.call((ids.iter().map(ToString::to_string).collect::<Vec<_>>(),))
        });
    }
    if let Some(keys) = props.str("newKbd") {
        pill = pill.new_kbd(keys.to_owned());
    }
    if let Some(keys) = props.str("searchKbd") {
        pill = pill.search_kbd(keys.to_owned());
    }
    if let Some(searching) = props.get::<bool>("searching") {
        pill = pill.searching(searching);
    }
    if let Some(on) = props.handler("onSearchingChange") {
        pill = pill.on_searching_change(move |open, _, _| on.call(open));
    }
    if let Some(on) = props.handler("onSearch") {
        pill = pill.on_search(move |text, _, _| on.call(text.to_string()));
    }
    let floated = props.get::<Floated>("style").unwrap_or_default();
    if floated.position.as_deref() == Some("absolute") {
        pill = pill.absolute();
        if let Some(top) = floated.top {
            pill = pill.top(px(top));
        }
        if let Some(left) = floated.left {
            pill = pill.left(px(left));
        }
        if let Some(right) = floated.right {
            pill = pill.right(px(right));
        }
    }
    props.placed(pill).into_el(window, cx)
}

pub fn moves(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let on = props.handler("onMakeTask");
    let mut moves = AsideMoves::new(props.id(), move |_, _| {
        if let Some(on) = &on {
            on.call(());
        }
    });
    if let Some(note) = props.str("note") {
        moves = moves.note(note.to_owned());
    }
    props.placed(moves).into_el(window, cx)
}
