//! `home/Island`: `<Island notch waiting saying? open? defaultOpen? onOpenChange? onOpenApp?>{sheet}</Island>`, and
//! its stories' screen.

use althar_kit_home::{Island, IslandProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, linear_color_stop,
    linear_gradient, px, relative, rgb,
};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/Island/Island.tsx", "Island", island);
    // Its background is a radial gradient over a linear one of three stops, which the gallery's CSS reader can't say
    // and GPUI can't draw (one linear gradient of two stops): the linear one's ends stand in for it, so the screen's
    // pixels differ from the web's while its layout, tree and words are held.
    registry.class_with(
        "src/home/Island/Island.stories.module.css#screen",
        |part, _| {
            part.relative()
                .w(px(880.))
                .max_w(relative(1.))
                .h(px(600.))
                .overflow_hidden()
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(0x27324b), 0.),
                    linear_color_stop(rgb(0x8a8fa6), 1.),
                ))
        },
    );
    registry.class(
        "src/home/Island/Island.stories.module.css#menuBar",
        "position: absolute; inset: 0 0 auto; height: 32px; background: rgba(22, 24, 32, 0.38)",
    );
}

fn island(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut island = props.placed(Island::new(props.id(), props.de::<IslandProps>()));
    let sheet = props.children();
    if !sheet.is_empty() {
        island = island.sheet(gpui_kit::div().children(sheet));
    }
    if let Some(on) = props.handler("onOpenChange") {
        island = island.on_open_change(move |open, _, _| on.call([open]));
    }
    if let Some(on) = props.handler("onOpenApp") {
        island = island.on_open_app(move |_, _| on.call(()));
    }
    island.into_any_element()
}
