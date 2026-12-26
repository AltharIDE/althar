//! `thread/Turn`: `<Turn model | voice mark? at? meta? copy? onQuote? bare?>{children}</Turn>` and
//! `<Prose dim?>{children}</Prose>`.

use althar_kit::{css::El, primitives::ModelInfo};
use althar_kit_thread::{
    part::IntoEl as _,
    turn::{Turn, prose},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{fill_parts, held};
use crate::tree::{Props, Registry};

const TURN: &str = "src/thread/Turn/Turn.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(TURN, "Turn", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(TURN, "Prose", |props, window, cx| {
        prose_part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut turn = match props.get::<ModelInfo>("model") {
        Some(model) => Turn::model(props.id(), model),
        None => {
            let turn = Turn::voice(props.id(), props.text("voice"));
            match props.node("mark") {
                Some(mark) => turn.mark(mark),
                None => turn,
            }
        }
    }
    .bare(props.bool("bare"))
    .held(held(props.nodes("children"), window, cx));
    if let Some(at) = props.str("at") {
        turn = turn.at(at.to_owned());
    }
    if let Some(meta) = props.node("meta") {
        turn = turn.meta(meta);
    }
    if let Some(copy) = props.str("copy") {
        turn = turn.copy(copy.to_owned());
    }
    if let Some(quote) = props.handler("onQuote") {
        turn = turn.on_quote(move |_, _| quote.call(()));
    }
    turn.into_el(window, cx)
}

pub fn prose_part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    fill_parts(
        prose(props.bool("dim")),
        props.nodes("children"),
        window,
        cx,
    )
}
