//! `outputs/PostScreenshots`: `<PostScreenshots standing pullRequest shots leftOut … onPost? />`.

use althar_kit_outputs::{PostScreenshots, PostScreenshotsProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/PostScreenshots/PostScreenshots.tsx",
        "PostScreenshots",
        post_screenshots,
    );
}

fn post_screenshots(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut post = PostScreenshots::new(props.id(), props.de::<PostScreenshotsProps>());
    if let Some(on) = props.handler("onPost") {
        post = post.on_post(move |left_out, _, _| {
            on.call((left_out.iter().map(ToString::to_string).collect::<Vec<_>>(),))
        });
    }
    post.into_any_element()
}
