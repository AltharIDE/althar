//! `outputs/WhatItMade`: `<WhatItMade story shots checked unverified looksAction? />`.

use althar_kit_outputs::{WhatItMade, WhatItMadeProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/WhatItMade/WhatItMade.tsx",
        "WhatItMade",
        what_it_made,
    );
}

fn what_it_made(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut made = WhatItMade::new(props.id(), props.de::<WhatItMadeProps>());
    if let Some(action) = props.node("looksAction") {
        made = made.looks_action(action);
    }
    made.into_any_element()
}
