//! `home/Island`: `<Island notch waiting saying? open? defaultOpen? onOpenChange? onOpenApp?>{sheet}</Island>`, and
//! its stories' screen.

use althar_kit::foundations::picture::Picture;
use althar_kit_home::{Island, IslandProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px, relative,
};

use crate::tree::{Props, Registry};

/// `.screen`'s background: `radial-gradient(60% 50% at 20% 30%, rgba(126, 150, 214, 0.55) 0%, rgba(126, 150, 214, 0)
/// 70%)` over `linear-gradient(180deg, #27324b 0%, #3f4f72 45%, #8a8fa6 100%)`, each in the box's own units.
const SCREEN: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="880" height="600" viewBox="0 0 1 1" preserveAspectRatio="none">"##,
    r##"<defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">"##,
    r##"<stop offset="0" stop-color="#27324b"/><stop offset="0.45" stop-color="#3f4f72"/>"##,
    r##"<stop offset="1" stop-color="#8a8fa6"/></linearGradient>"##,
    r##"<radialGradient id="glow" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" "##,
    r##"gradientTransform="translate(0.2 0.3) scale(0.6 0.5)">"##,
    r##"<stop offset="0" stop-color="#7e96d6" stop-opacity="0.55"/>"##,
    r##"<stop offset="0.7" stop-color="#7e96d6" stop-opacity="0"/></radialGradient></defs>"##,
    r##"<rect width="1" height="1" fill="url(#sky)"/><rect width="1" height="1" fill="url(#glow)"/></svg>"##,
);

pub fn register(registry: &mut Registry) {
    registry.story("home-island--from-the-keyboard", from_the_keyboard);
    registry.component("src/home/Island/Island.tsx", "Island", island);
    // Its background is a radial gradient over a linear one of three stops, which the gallery's CSS reader can't say
    // and GPUI can't draw (one linear gradient of two stops): a picture of the two under what it holds, stretched to
    // its box.
    registry.class_with(
        "src/home/Island/Island.stories.module.css#screen",
        |part, _| {
            part.relative()
                .w(px(880.))
                .max_w(relative(1.))
                .h(px(600.))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .child(Picture::new(SCREEN)),
                )
        },
    );
    registry.class(
        "src/home/Island/Island.stories.module.css#menuBar",
        "position: absolute; inset: 0 0 auto; height: 32px; background: rgba(22, 24, 32, 0.38)",
    );
}

/// The story's own render keeps whether it is open.
fn from_the_keyboard(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let open = window.use_keyed_state((props.id(), "open"), cx, |_, _| false);
    let mut data = props.de::<IslandProps>();
    data.open = Some(*open.read(cx));
    let mut island = props.placed(Island::new(props.id(), data));
    let sheet = props.children();
    if !sheet.is_empty() {
        island = island.sheet(gpui_kit::div().children(sheet));
    }
    if let Some(on) = props.handler("onOpenApp") {
        island = island.on_open_app(move |_, _| on.call(()));
    }
    island
        .on_open_change(move |next, window, cx| {
            open.update(cx, |open, _| *open = next);
            window.refresh();
        })
        .into_any_element()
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
