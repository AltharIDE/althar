//! `--composer-floats` (`Composer.tsx`, `TaskFace.module.css`): what floats on a composer's top edge takes no room, so
//! it says how tall it is to the face it stands in (the nearest `data-floats-host` on the web), which keeps the end of
//! the thread, and the pill that goes back to it, clear of it. The composer and the face are of two areas that never
//! import each other, so what passes between them is here.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{AnyElement, App, ElementId, EntityId, IntoElement, Styled as _, Window, canvas};

use crate::primitives::{Provide, provided};

/// A face something may float in.
#[derive(Default)]
pub struct FloatsHost {
    height: Cell<f32>,
    /// What said its height last: gone, nothing floats there.
    told_by: Cell<Option<EntityId>>,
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
    let height = host.height.get();
    (host, height)
}

/// `child`, with what floats in it telling `host`.
pub fn hosting(host: Rc<FloatsHost>, child: impl IntoElement) -> Provide {
    Provide::new(host, child)
}

/// Kept for as long as what floats is there, in a frame it is drawn anew in or not: a composer may come from the last one
/// while the face around it is drawn.
struct Telling;

/// What tells the face around it how tall what holds it is, put in what floats (placed, so that it fills it) under `id`;
/// none where nothing hosts it.
pub fn telling_floats(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let host = provided::<FloatsHost>()?;
    let telling = window.use_keyed_state(id, cx, |_, cx| {
        let (host, me) = (host.clone(), cx.entity_id());
        cx.on_release(move |_, cx| {
            if host.told_by.get() == Some(me) {
                host.told_by.set(None);
                host.height.set(0.);
                cx.refresh_windows();
            }
        })
        .detach();
        Telling
    });
    let me = telling.entity_id();
    let measure = canvas(
        move |bounds, window, _| {
            let height = f32::from(bounds.size.height).round();
            host.told_by.set(Some(me));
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
