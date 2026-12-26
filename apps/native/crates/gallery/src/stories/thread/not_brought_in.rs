//! `thread/NotBroughtIn`: `<NotBroughtIn title missed onTryAgain? tried? error? />`.

use althar_kit::css::El;
use althar_kit_thread::{
    not_brought_in::{Missed, NotBroughtIn, Tried},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

#[derive(serde::Deserialize)]
struct Story {
    name: String,
    why: String,
}

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/NotBroughtIn/NotBroughtIn.tsx",
        "NotBroughtIn",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let missed = props
        .get::<Vec<Story>>("missed")
        .unwrap_or_default()
        .into_iter()
        .map(|one| Missed {
            name: one.name,
            why: one.why,
        })
        .collect();
    let tried = props.str("tried").map(|tried| match tried {
        "trying" => Tried::Trying,
        _ => Tried::Tried,
    });
    let mut line = NotBroughtIn::new(props.id(), props.text("title"))
        .missed(missed)
        .tried(tried)
        .error(props.str("error").map(str::to_owned));
    if let Some(again) = props.handler("onTryAgain") {
        line = line.on_try_again(move |_, _| again.call(()));
    }
    line.into_el(window, cx)
}
