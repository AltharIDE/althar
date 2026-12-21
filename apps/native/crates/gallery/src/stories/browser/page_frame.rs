//! `browser/PageFrame`: `<PageFrame page? still? empty? placeRef? onStill?>{children}</PageFrame>`, `<PageEmpty>`, and
//! `<CommentBox at room n element size defaultValue? existing? onSubmit onCancel onRemove? />`.

use althar_kit_browser::{CommentBox, CommentBoxProps, PageEmpty, PageFrame, PageFrameProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

const FRAME: &str = "src/browser/PageFrame/PageFrame.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(FRAME, "PageFrame", page_frame);
    registry.component(FRAME, "PageEmpty", page_empty);
    registry.component(FRAME, "CommentBox", comment_box);
}

fn page_frame(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut frame = PageFrame::new(props.de::<PageFrameProps>());
    if let Some(empty) = props.node("empty") {
        frame = frame.empty(empty);
    }
    props
        .placed(frame.children(props.children()))
        .into_any_element()
}

fn page_empty(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    PageEmpty::new()
        .children(props.children())
        .into_any_element()
}

fn comment_box(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut comment = CommentBox::new(props.id(), props.de::<CommentBoxProps>());
    if let Some(on) = props.handler("onSubmit") {
        comment = comment.on_submit(move |note, _, _| on.call(note.to_string()));
    }
    if let Some(on) = props.handler("onCancel") {
        comment = comment.on_cancel(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        comment = comment.on_remove(move |_, _| on.call(()));
    }
    comment.into_any_element()
}
