//! `home/NeedLine`: `<NeedList bare? whose? headingLevel?>` of `<NeedLine kind project task? title command? brief?
//! actions? answer? focusOnMount? onOpen? headingLevel? />`.

use althar_kit_home::{Brief, NeedLine, NeedLineProps, NeedList, heading_level};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/NeedLine/NeedLine.tsx", "NeedLine", need_line);
    registry.component("src/home/NeedLine/NeedLine.tsx", "NeedList", need_list);
}

fn need_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = NeedLine::new(props.id(), props.de::<NeedLineProps>());
    if let Some(brief) = props.str("brief") {
        line = line.brief(Brief::Words(brief.to_owned().into()));
    } else if let Some(brief) = props.node("brief") {
        line = line.brief(Brief::Element(brief));
    }
    let actions = props.nodes("actions");
    if !actions.is_empty() {
        line = line.actions(actions.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        line = line.heading_level(heading_level(level));
    }
    if let Some(on_open) = props.handler("onOpen") {
        line = line.on_open(move |_, _| on_open.call(()));
    }
    line.into_any_element()
}

fn need_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = props
        .placed(NeedList::new(props.id(), props.children()))
        .bare(props.bool("bare"))
        .whose(props.get::<bool>("whose").unwrap_or(true));
    if let Some(level) = props.get::<u8>("headingLevel") {
        list = list.heading_level(heading_level(level));
    }
    list.into_any_element()
}
