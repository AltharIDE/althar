//! `thread/Shots`: `<Shots items shown?>`, and `<ThreadShellProvider value>` for the story that has the thread
//! without a lightbox.

use std::cell::RefCell;

use althar_kit::css::El;
use althar_kit_reads::shell::{ImageRef, ImageView, ThreadShell, ThreadShellProvider};
use althar_kit_thread::{
    part::IntoEl as _,
    shots::{Shot, Shots},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window, div};

use crate::tree::{Props, Registry};

const SHOTS: &str = "src/thread/Shots/Shots.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(SHOTS, "Shots", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component("src/thread/Shell/Shell.tsx", "ThreadShellProvider", shell);
}

/// A story's pictures, each with the stand-in its `view` is, made as the story is drawn.
pub fn shots_of(props: &Props, key: &str) -> Vec<Shot> {
    let images: Vec<ImageRef> = props.get(key).unwrap_or_default();
    images
        .into_iter()
        .zip(props.list(key))
        .map(|(mut image, given)| {
            if let Some(view) = given.node("view") {
                let view = RefCell::new(Some(view));
                image.view = Some(ImageView::new(move |_, _| {
                    view.borrow_mut()
                        .take()
                        .unwrap_or_else(|| div().into_any_element())
                }));
            }
            Shot {
                id: given.text("id").into(),
                image,
            }
        })
        .collect()
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut shots = Shots::new(props.id(), shots_of(props, "items"));
    if let Some(shown) = props.get::<usize>("shown") {
        shots = shots.shown(shown);
    }
    shots.into_el(window, cx)
}

/// What the host gives the thread, as a story says it: an empty shell offers nothing.
fn shell(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut holder = div();
    for child in props.children() {
        holder = holder.child(child);
    }
    ThreadShellProvider::new(ThreadShell::default(), holder).into_any_element()
}
