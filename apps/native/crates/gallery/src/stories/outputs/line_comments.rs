//! `outputs/LineComments`: `<LineCommentBox lines n defaultValue? existing? onSubmit onCancel onRemove? />`,
//! `<LineCommentNote comment current? showPath? onEdit? onRemove? />` and `<CommentExcerpt comment onOpen? most? />`,
//! with the stories' own `Commenting`: the Changes view, its comments kept as the app keeps them.

use althar_kit_outputs::{
    ChangeViewProps, CommentExcerpt, CommentState, LineCommentBox, LineCommentNote, NewComment,
    ShownComment, ViewedComment,
};
use gpui_kit::{AnyElement, App, Entity, IntoElement, Window};
use serde_json::json;

use super::change_view::{finding, selecting, view};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/outputs/LineComments/LineComments.tsx";
const STORIES: &str = "src/outputs/LineComments/LineComments.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "LineCommentBox", line_comment_box);
    registry.component(MODULE, "LineCommentNote", line_comment_note);
    registry.component(MODULE, "CommentExcerpt", comment_excerpt);
    registry.local(STORIES, "Commenting", commenting);
}

/// Numbers those waiting to go in their order.
fn renumber(all: &mut [ViewedComment]) {
    let waiting = all
        .iter_mut()
        .filter(|one| one.state == CommentState::Draft);
    for (one, n) in waiting.zip(1..) {
        one.n = Some(n);
    }
}

/// Changes the story's comments and draws the view again.
fn change(
    kept: &Entity<Vec<ViewedComment>>,
    window: &mut Window,
    cx: &mut App,
    how: impl FnOnce(&mut Vec<ViewedComment>),
) {
    kept.update(cx, |comments, _| how(comments));
    window.refresh();
}

fn commenting(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut data = props.de::<ChangeViewProps>();
    let first = data.comments.clone();
    let kept = window.use_keyed_state((props.id(), "comments"), cx, |_, _| first);
    data.comments = kept.read(cx).clone();
    let on_comment = props.handler("onComment");
    let on_edit = props.handler("onEditComment");
    let on_remove = props.handler("onRemoveComment");
    let on_send = props.handler("onSendComments");
    let (added, edited, removed, sent) = (kept.clone(), kept.clone(), kept.clone(), kept);
    view(props, data, selecting(props), finding(props))
        .on_comment(move |made: NewComment, window, cx| {
            if let Some(on) = &on_comment {
                on.call([json!({
                    "path": made.path,
                    "side": made.lines.side,
                    "start": made.lines.start,
                    "end": made.lines.end,
                    "under": made.lines.under,
                    "code": made.lines.code,
                    "note": made.note,
                })]);
            }
            change(&added, window, cx, |comments| {
                let id = format!("comment-{}", comments.len() + 1);
                comments.push(ViewedComment {
                    id: id.into(),
                    line: Some(made.lines.end),
                    lines: made.lines,
                    path: made.path,
                    note: made.note,
                    state: CommentState::Draft,
                    n: None,
                    sent_at: None,
                });
                renumber(comments);
            });
        })
        .on_edit_comment(move |id, note, window, cx| {
            if let Some(on) = &on_edit {
                on.call((id.to_string(), note));
            }
            change(&edited, window, cx, |comments| {
                for one in comments.iter_mut().filter(|one| one.id == *id) {
                    one.note = note.to_owned().into();
                }
            });
        })
        .on_remove_comment(move |id, window, cx| {
            if let Some(on) = &on_remove {
                on.call(id.to_string());
            }
            change(&removed, window, cx, |comments| {
                comments.retain(|one| one.id != *id);
                renumber(comments);
            });
        })
        .on_send_comments(move |window, cx| {
            if let Some(on) = &on_send {
                on.call(());
            }
            change(&sent, window, cx, |comments| {
                for one in comments.iter_mut() {
                    one.n = None;
                    if one.state == CommentState::Draft {
                        one.state = CommentState::Sent;
                        one.sent_at = Some("now".into());
                    }
                }
            });
        })
        .into_any_element()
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
