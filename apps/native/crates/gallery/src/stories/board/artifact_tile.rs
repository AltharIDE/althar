//! `board/ArtifactTile`: `<ArtifactTile title asks word picture question? doing? current? onOpen? />`.

use std::rc::Rc;

use althar_kit_board::{ArtifactTile, Choice, Question};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/board/ArtifactTile/ArtifactTile.tsx",
        "ArtifactTile",
        artifact_tile,
    );
}

fn artifact_tile(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut tile = ArtifactTile::new(
        props.id(),
        props.text("title"),
        props.bool("asks"),
        props.text("word"),
    )
    .picture(props.str("picture").map(SharedString::from))
    .current(props.bool("current"));
    if let Some(words) = props.str("question") {
        tile = tile.question(Question::Words(words.to_string().into()));
    } else if let Some(question) = props.at("question") {
        let options = question
            .list("options")
            .iter()
            .map(|one| Choice {
                value: one.text("value"),
                label: one.text("label"),
            })
            .collect();
        let on_answer = question.handler("onAnswer");
        tile = tile.question(Question::Choices {
            text: question.text("text"),
            options,
            on_answer: Rc::new(move |value| {
                if let Some(on_answer) = &on_answer {
                    on_answer.call(value.to_string());
                }
            }),
        });
    }
    if let Some(doing) = props.str("doing") {
        tile = tile.doing(doing.to_string());
    }
    if let Some(on_open) = props.handler("onOpen") {
        tile = props.placed(tile).on_open(move |_, _| on_open.call(()));
        return tile.into_any_element();
    }
    props.placed(tile).into_any_element()
}
