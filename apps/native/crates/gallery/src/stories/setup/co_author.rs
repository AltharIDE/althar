//! `setup/CoAuthor`: Althar as co-author on a commit as the code host shows it, and the face alone. The stories' own
//! `Kept` keeps `on` as a consumer's page does, with its switch beside it.

use althar_kit::primitives::Switch;
use althar_kit_setup::{CoAuthor, CoAuthorCommit, CoAuthorFace};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::tree::{Props, Registry};

const COAUTHOR: &str = "src/setup/CoAuthor/CoAuthor.tsx";
const STORIES: &str = "src/setup/CoAuthor/CoAuthor.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(COAUTHOR, "CoAuthor", co_author);
    registry.component(COAUTHOR, "CoAuthorFace", co_author_face);
    registry.local(STORIES, "Kept", kept);
}

fn co_author(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let commit = props.get::<CoAuthorCommit>("commit").expect("a commit");
    let mut author = CoAuthor::new(
        props.id(),
        props.bool("on"),
        props.text("trailer"),
        props.text("author"),
        commit,
    );
    if let Some(asking) = props.get::<bool>("asking") {
        author = author.asking(asking);
    }
    if let Some(picture) = props.node("picture") {
        author = author.picture(picture);
    }
    if let Some(heard) = props.handler("onChange") {
        author = author.on_change(move |on, _, _| heard.call(on));
    }
    author.into_any_element()
}

fn co_author_face(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut face = CoAuthorFace::new().ghost(props.bool("ghost"));
    if let Some(size) = props.f32("size") {
        face = face.size(size);
    }
    if let Some(picture) = props.node("picture") {
        face = face.picture(picture);
    }
    face.into_any_element()
}

/// `Kept`: its switch beside it, as a page's head would hold it, and what is turned kept and told to `onChange`.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let first = props.bool("on");
    let on = window.use_keyed_state((id.clone(), "on"), cx, |_, _| first);
    let now = *on.read(cx);
    let turn = {
        let on = on.clone();
        move |next: bool, cx: &mut App| {
            on.update(cx, |on, cx| {
                *on = next;
                cx.notify();
            });
        }
    };
    // The story's meta args: its commit, trailer and author, and its `onChange: fn()`.
    let story = Props::new(&props.scope().drawing().args, props.scope().clone());
    let commit = story
        .get::<CoAuthorCommit>("commit")
        .expect("the story's commit");
    let heard = story.handler("onChange");
    let (switch_heard, author_heard) = (heard.clone(), heard);
    let (switch_turn, author_turn) = (turn.clone(), turn);
    div()
        .grid()
        .gap(gpui_kit::px(12.))
        .child(
            Switch::new((id.clone(), "switch"), now)
                .label("Althar as co-author")
                .on_change(move |next, _, cx| {
                    switch_turn(next, cx);
                    if let Some(heard) = &switch_heard {
                        heard.call(next);
                    }
                }),
        )
        .child(
            CoAuthor::new(
                (id, "coauthor"),
                now,
                story.text("trailer"),
                story.text("author"),
                commit,
            )
            .on_change(move |next, _, cx| {
                author_turn(next, cx);
                if let Some(heard) = &author_heard {
                    heard.call(next);
                }
            }),
        )
        .into_any_element()
}
