//! `--composer-floats` (`Composer.tsx`, `TaskFace.module.css`): what floats on a composer's top edge takes no room, so
//! it says how tall it is to the face it stands in (the nearest `data-floats-host` on the web), which keeps the end of
//! the thread, and the pill that goes back to it, clear of it. The composer and the face are of two areas that never
//! import each other, so what passes between them is here.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{AnyElement, App, ElementId, IntoElement, Styled as _, Window, canvas};

use crate::primitives::{Provide, provided};

/// A face something may float in.
#[derive(Default)]
pub struct FloatsHost {
    height: Cell<f32>,
    /// Whether something said its height in the last frame: what is gone says nothing.
    told: Cell<bool>,
}

/// The face `id`'s host, and how tall what floats in it was in the last frame: 0 with nothing there.
pub fn floats_host(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> (Rc<FloatsHost>, f32) {
    let host = window
        .use_keyed_state(id, cx, |_, _| Rc::new(FloatsHost::default()))
        .read(cx)
        .clone();
    if !host.told.replace(false) {
        host.height.set(0.);
    }
    let height = host.height.get();
    (host, height)
}

/// `child`, with what floats in it telling `host`.
pub fn hosting(host: Rc<FloatsHost>, child: impl IntoElement) -> Provide {
    Provide::new(host, child)
}

/// What tells the face around it how tall what holds it is, put in what floats (placed, so that it fills it); none
/// where nothing hosts it.
pub fn telling_floats() -> Option<AnyElement> {
    let host = provided::<FloatsHost>()?;
    let measure = canvas(
        move |bounds, window, _| {
            let height = f32::from(bounds.size.height).round();
            host.told.set(true);
            if host.height.replace(height) != height {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    );
    Some(
        measure
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
    )
}
