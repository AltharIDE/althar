//! `primitives/Notice`: `<Notice icon? title>{line under it?}</Notice>`.

use althar_kit::primitives::{Notice, NoticeProps};
use gpui_kit::{AnyElement, App, IntoElement, Window, div, prelude::*};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Notice/Notice.tsx", "Notice", notice);
}

fn notice(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut notice = Notice::new(props.id(), props.text("title")).props(props.de::<NoticeProps>());
    let body = props.children();
    if !body.is_empty() {
        notice = notice.body(div().children(body));
    }
    notice.into_any_element()
}
