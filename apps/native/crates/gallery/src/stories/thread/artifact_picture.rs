//! `thread/Canvas/ArtifactPicture`: `<ArtifactPicture title version drawing asks? when? picture? kind? note? arrived?
//! folded? onBeside? onOpen />`.

use althar_kit_thread::artifact_picture::{ArtifactPicture, ArtifactPictureProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Canvas/ArtifactPicture.tsx",
        "ArtifactPicture",
        artifact_picture,
    );
}

fn artifact_picture(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut picture = ArtifactPicture::new(props.id(), props.de::<ArtifactPictureProps>());
    if let Some(beside) = props.handler("onBeside") {
        picture = picture.on_beside(move |_, _| beside.call(()));
    }
    if let Some(open) = props.handler("onOpen") {
        picture = picture.on_open(move |_, _| open.call(()));
    }
    picture.into_any_element()
}
