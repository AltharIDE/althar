//! `chrome/Finder`: `<Finder results searching? query? defaultQuery? onQueryChange? onOpen onClose text? />`.

use althar_kit_chrome::finder::{Finder, FinderProps, FinderWords};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/Finder/Finder.tsx", "Finder", finder);
}

fn finder(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let of: FinderProps = props.de();
    let open = props.handler("onOpen");
    let close = props.handler("onClose");
    let mut finder = Finder::new(
        props.id(),
        move |id, _, _| {
            if let Some(open) = &open {
                open.call(id);
            }
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .props(of);
    if let Some(text) = props.at("text") {
        finder = finder.text(FinderWords {
            search: text.get::<String>("search").map(Into::into),
            count: None,
        });
    }
    finder.into_any_element()
}
