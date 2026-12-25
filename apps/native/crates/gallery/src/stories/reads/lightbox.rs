//! `thread/Lightbox`: `<Lightbox images index? defaultIndex? onIndexChange? onClose onOpen? />`.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    primitives::Button,
};
use althar_kit_reads::{
    lightbox::Lightbox,
    shell::{ImageRef, ImageView, PictureSaved},
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Task, Window, div};

use crate::tree::{Props, Registry};

static FIXTURES: Module = Module::new("fixtures/world/fixtures.module.css");

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Lightbox/Lightbox.tsx", "Lightbox", lightbox);
    registry.component("src/fixtures/world/Dash.tsx", "Dash", dash);
    registry.local("src/thread/Lightbox/Lightbox.stories.tsx", "Opened", opened);
}

/// `fixtures/world/Dash`: a partner dashboard, drawn for the screenshots the agent sends.
fn dash(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let row = |order: &'static str, amount: &'static str, when: &'static str| {
        // `.row`'s `1fr 5em 5em` in the dash's 11 px: the engine reads no em in a track list
        el(&FIXTURES, "row")
            .tag("span")
            .style("grid-template-columns", "1fr 55px 55px")
            .child(El::new().tag("b").text(order))
            .child(El::new().tag("span").text(amount))
            .child(El::new().tag("span").text(when))
    };
    let last = match props.bool("after") {
        true => el(&FIXTURES, "note")
            .tag("span")
            .child(El::new().tag("b").text("Too many refunds right now."))
            .text(" Sent again automatically in 12 s."),
        false => el(&FIXTURES, "toast")
            .tag("span")
            .text("Something went wrong. Try again."),
    };
    el(&FIXTURES, "dash")
        .tag("span")
        .child(
            el(&FIXTURES, "bar")
                .tag("span")
                .child(El::new().tag("i"))
                .text("Acme")
                .child(El::new().tag("span").text("Refunds")),
        )
        .child(
            el(&FIXTURES, "body")
                .tag("span")
                .child(el(&FIXTURES, "h").tag("span").text("Refunds"))
                .child(row("re_3Pq · order 88213", "€42.00", "just now"))
                .child(row("re_3Pp · order 88207", "€18.50", "1 min ago"))
                .child(last),
        )
        .into_any_element()
}

/// The stories' `Opened`: a lightbox that goes once it is closed, and comes again by a button.
fn opened(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| true);
    let set = |to: bool| {
        let open = open.clone();
        move |window: &mut Window, cx: &mut App| {
            open.update(cx, |open, _| *open = to);
            window.refresh();
        }
    };
    let (shows, closes) = (set(true), set(false));
    let images = props.get("images").unwrap_or_default();
    let lightbox = open
        .read(cx)
        .then(|| Lightbox::new((id.clone(), "lightbox"), images, closes));
    // The web's is a fragment, whose one element in the page is the button: as wide as it is.
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(
            Button::new((id, "again"), "Look again")
                .on_click(move |_, window, cx| shows(window, cx)),
        )
        .children(lightbox)
        .into_any_element()
}

fn lightbox(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut images: Vec<ImageRef> = props.get("images").unwrap_or_default();
    // A stand-in a story's image carries, made as the story is drawn, each frame.
    for (image, given) in images.iter_mut().zip(props.list("images")) {
        if let Some(view) = given.node("view") {
            let view = RefCell::new(Some(view));
            image.view = Some(ImageView::new(move |_, _| {
                view.borrow_mut()
                    .take()
                    .unwrap_or_else(|| div().into_any_element())
            }));
        }
    }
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
            save.call((serde_json::json!({ "name": image.name.to_string() }),));
            Task::ready(PictureSaved::Saved)
        }));
    }
    if let Some(open) = props.handler("onOpen") {
        // the image the handler is given, as far as a play reads it: its name
        lightbox = lightbox.on_open(move |image, _, _| {
            open.call((serde_json::json!({ "name": image.name.to_string() }),))
        });
    }
    lightbox.into_any_element()
}
