//! `outputs/LineComments`: `<LineCommentBox lines n defaultValue? existing? onSubmit onCancel onRemove? />`,
//! `<LineCommentNote comment current? showPath? onEdit? onRemove? />` and `<CommentExcerpt comment onOpen? most? />`.

use althar_kit_outputs::{
    CommentExcerpt, LineCommentBox, LineCommentNote, ShownComment, ViewedComment,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/outputs/LineComments/LineComments.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "LineCommentBox", line_comment_box);
    registry.component(MODULE, "LineCommentNote", line_comment_note);
    registry.component(MODULE, "CommentExcerpt", comment_excerpt);
}

fn line_comment_box(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let (on_submit, on_cancel) = (props.handler("onSubmit"), props.handler("onCancel"));
    let mut one = LineCommentBox::new(
        props.id(),
        props.text("lines"),
        props.get::<u32>("n").unwrap_or(1),
        move |note, _, _| {
            if let Some(on) = &on_submit {
                on.call(note.to_owned());
            }
        },
        move |_, _| {
            if let Some(on) = &on_cancel {
                on.call(());
            }
        },
    )
    .default_value(props.text("defaultValue"))
    .existing(props.bool("existing"));
    if let Some(on) = props.handler("onRemove") {
        one = one.on_remove(move |_, _| on.call(()));
    }
    one.into_any_element()
}

fn line_comment_note(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut one = LineCommentNote::new(
        props.id(),
        props.get::<ViewedComment>("comment").expect("a comment"),
    )
    .current(props.bool("current"))
    .show_path(props.bool("showPath"));
    if let Some(on) = props.handler("onEdit") {
        one = one.on_edit(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        one = one.on_remove(move |_, _| on.call(()));
    }
    one.into_any_element()
}

fn comment_excerpt(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut one = CommentExcerpt::new(
        props.id(),
        props.get::<ShownComment>("comment").expect("a comment"),
    );
    if let Some(most) = props.get::<usize>("most") {
        one = one.most(most);
    }
    if let Some(on) = props.handler("onOpen") {
        one = one.on_open(move |_, _| on.call(()));
    }
    one.into_any_element()
}
