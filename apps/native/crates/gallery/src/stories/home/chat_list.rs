//! `home/ChatList`: `<ChatList chats archived? open? onOpen? onNew? onPin? onArchive? text? />`.

use althar_kit_home::{ChatList, ChatListProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/ChatList/ChatList.tsx", "ChatList", chat_list);
}

fn chat_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = ChatList::new(props.id(), props.de::<ChatListProps>());
    if let Some(on_open) = props.handler("onOpen") {
        list = list.on_open(move |id, _, _| on_open.call(id.to_string()));
    }
    if let Some(on_new) = props.handler("onNew") {
        list = list.on_new(move |_, _| on_new.call(()));
    }
    if let Some(on_pin) = props.handler("onPin") {
        list = list.on_pin(move |id, pinned, _, _| on_pin.call((id.to_string(), pinned)));
    }
    if let Some(on_archive) = props.handler("onArchive") {
        list = list.on_archive(move |id, _, _| on_archive.call(id.to_string()));
    }
    list.into_any_element()
}
