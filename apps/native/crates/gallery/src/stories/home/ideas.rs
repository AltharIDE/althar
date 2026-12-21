//! `home/Ideas`: `<Ideas ideas resting every? start? onTake? />`.

use althar_kit_home::{Ideas, IdeasProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/Ideas/Ideas.tsx", "Ideas", ideas);
}

fn ideas(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut ideas = Ideas::new(props.id(), props.de::<IdeasProps>());
    if let Some(on_take) = props.handler("onTake") {
        ideas = ideas.on_take(move |idea, _, _| on_take.call(idea.to_string()));
    }
    ideas.into_any_element()
}
