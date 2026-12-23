//! `thread/You`: `<You at? attach? onOpenAttachment? delivery? unfurl? comments? onUndo? onSendAgain?>{said}</You>`.

use althar_kit::{css::El, foundations::vocabulary::Delivery};
use althar_kit_thread::{
    part::IntoEl as _,
    you::{MessageAttachment, You},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{pieces, put};
use crate::tree::{Props, Registry};

const YOU: &str = "src/thread/You/You.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(YOU, "You", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut you = You::new(props.id())
        .delivery(
            props
                .get::<Delivery>("delivery")
                .unwrap_or(Delivery::Delivered),
        )
        .attach(
            props
                .get::<Vec<MessageAttachment>>("attach")
                .unwrap_or_default(),
        );
    let said = props.nodes("children");
    let empty =
        said.is_empty() || (said.len() == 1 && said[0].text().is_some_and(|text| text.is_empty()));
    if !empty {
        let said = pieces(said, window, cx);
        you = you.said_with(move |p| put(p, said));
    }
    if let Some(at) = props.str("at") {
        you = you.at(at.to_owned());
    }
    you = you.unfurl(props.nodes("unfurl"));
    let comments = props.nodes("comments");
    if !comments.is_empty() {
        // Each beside the last, as their module spaces them.
        you = you.comments((comments.into_iter()).fold(El::new(), El::element));
    }
    if let Some(open) = props.handler("onOpenAttachment") {
        you = you.on_open_attachment(move |attachment, _, _| open.call(attachment.id.to_string()));
    }
    if let Some(undo) = props.handler("onUndo") {
        you = you.on_undo(move |_, _| undo.call(()));
    }
    if let Some(again) = props.handler("onSendAgain") {
        you = you.on_send_again(move |_, _| again.call(()));
    }
    you.into_el(window, cx)
}
