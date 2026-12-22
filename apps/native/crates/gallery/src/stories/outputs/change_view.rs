//! `outputs/ChangeView`: `<ChangeView branch base? files selected onSelect view onRetry onClose findings? finding?
//! onFinding? comments? comment? onComment? onEditComment? onRemoveComment? onSendComments? actions? lights? />`.

use althar_kit_outputs::{ChangeView, ChangeViewProps, CommentSide, QuotedKind};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::{Value, json};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/outputs/ChangeView/ChangeView.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ChangeView", change_view);
}

/// A comment as the web's `onComment` is given it.
fn written(comment: &althar_kit_outputs::NewComment) -> Value {
    let lines = &comment.lines;
    let code: Vec<Value> = lines
        .code
        .iter()
        .map(|line| {
            let kind = match line.kind {
                QuotedKind::Added => "added",
                QuotedKind::Removed => "removed",
                QuotedKind::Context => "context",
            };
            json!({ "kind": kind, "text": line.text.as_ref() })
        })
        .collect();
    let mut said = json!({
        "path": comment.path.as_ref(),
        "side": match lines.side { CommentSide::Old => "old", CommentSide::New => "new" },
        "start": lines.start,
        "end": lines.end,
        "code": code,
        "note": comment.note.as_ref(),
    });
    if let Some(under) = lines.under {
        said["under"] = under.into();
    }
    said
}

fn change_view(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = ChangeViewProps {
        under_lights: props.text("lights") == "space",
        ..props.de::<ChangeViewProps>()
    };
    let (on_select, on_close) = (props.handler("onSelect"), props.handler("onClose"));
    let mut view = ChangeView::new(
        props.id(),
        given,
        move |path, _, _| {
            if let Some(on) = &on_select {
                on.call(path.to_owned());
            }
        },
        move |_, _| {
            if let Some(on) = &on_close {
                on.call(());
            }
        },
    );
    if let Some(on) = props.handler("onRetry") {
        view = view.on_retry(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onFinding") {
        view = view.on_finding(move |id, _, _| on.call(id.to_owned()));
    }
    if let Some(on) = props.handler("onComment") {
        view = view.on_comment(move |comment, _, _| on.call(written(&comment)));
    }
    if let Some(on) = props.handler("onEditComment") {
        view = view.on_edit_comment(move |id, note, _, _| on.call((id, note)));
    }
    if let Some(on) = props.handler("onRemoveComment") {
        view = view.on_remove_comment(move |id, _, _| on.call(id.to_owned()));
    }
    if let Some(on) = props.handler("onSendComments") {
        view = view.on_send_comments(move |_, _| on.call(()));
    }
    if let Some(actions) = props.node("actions") {
        view = view.actions(actions);
    }
    view.into_any_element()
}
