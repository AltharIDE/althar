//! `thread/Lightbox`: `<Lightbox images index? defaultIndex? onIndexChange? onClose onOpen? />`.

use std::rc::Rc;

use althar_kit_reads::{
    lightbox::Lightbox,
    shell::{ImageRef, PictureSaved},
};
use gpui_kit::{AnyElement, App, IntoElement, Task, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Lightbox/Lightbox.tsx", "Lightbox", lightbox);
}

fn lightbox(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let images: Vec<ImageRef> = props.get("images").unwrap_or_default();
    let close = props.handler("onClose");
    let mut lightbox = Lightbox::new(props.id(), images, move |_, _| {
        if let Some(close) = &close {
            close.call(());
        }
    });
    if let Some(index) = props.get::<usize>("index") {
        lightbox = lightbox.index(index);
    }
    if let Some(index) = props.get::<usize>("defaultIndex") {
        lightbox = lightbox.default_index(index);
    }
    if let Some(change) = props.handler("onIndexChange") {
        lightbox = lightbox.on_index_change(move |at, _, _| change.call((at,)));
    }
    if let Some(save) = props.handler("onSave") {
        lightbox = lightbox.on_save(Rc::new(move |image, _, _| {
            save.call((image.name.to_string(),));
            Task::ready(PictureSaved::Saved)
        }));
    }
    if let Some(open) = props.handler("onOpen") {
        lightbox = lightbox.on_open(move |image, _, _| open.call((image.name.to_string(),)));
    }
    lightbox.into_any_element()
}
