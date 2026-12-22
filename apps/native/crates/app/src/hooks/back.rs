//! What the specs read of a long conversation as it scrolls back (`earlierTurns.spec.ts`): how much of it is read, the
//! frame a scroll shows before what it asks for is heard, and a sweep up through all of it.

use std::time::Instant;

use althar_kit_thread::virtual_blocks::OVERSCAN;
use althar_window::views::WindowView;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AsyncApp, Entity, ListState, PlatformInput, ScrollDelta, ScrollEvent, point,
    px,
};
use serde_json::{Value, json};

use super::{next_frame, tree};

fn list_of(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<ListState, String> {
    cx.update(|cx| view.read(cx).shown_list(cx))
        .ok_or_else(|| "no conversation on show".to_owned())
}

/// `back`: how many rows the conversation on show has read, how far down it is, and its box in the window.
pub(super) fn standing(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    let list = list_of(view, cx)?;
    let bounds = list.viewport_bounds();
    Ok(json!({
        "rows": list.item_count(),
        "scrolled": f32::from(-list.scroll_px_offset_for_scrollbar().y),
        "top": f32::from(bounds.top()),
        "height": f32::from(bounds.size.height),
    }))
}

/// `back to <px>`: turns the wheel over the conversation until it is `to` px down, and what the window draws then
/// (`tree`), before anything the scroll asked for is heard: an earlier page read lands in a later turn of the app's. The
/// list knows the height of what it has drawn alone, and draws no further beyond the view than `OVERSCAN`: `to` is less
/// than that, and the wheel turns until all there is above has been drawn.
pub(super) fn to(
    to: f32,
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    if to >= OVERSCAN {
        return Err(format!("where it is can be told under {OVERSCAN} px alone"));
    }
    let list = list_of(view, cx)?;
    let at = list.viewport_bounds().center();
    let scrolled = || f32::from(-list.scroll_px_offset_for_scrollbar().y);
    for _ in 0..TURNS {
        let up = scrolled() - to;
        // The wheel's own event and the one frame after it: the driver's `scroll` draws the window four times around it.
        cx.update(|cx| {
            window.update(cx, |_, window, cx| {
                let turned = ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(0.), px(up))),
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::Scroll(turned), cx);
                // Drawn, it knows the height of more of what is above.
                window.render_frame(cx);
            })
        })
        .map_err(|_| "the window has closed".to_owned())?;
        if (scrolled() - to).abs() < 1. {
            return tree(window, cx);
        }
    }
    Err(format!("the conversation didn't come to {to} px"))
}

/// How many times the wheel turns on the way there, at most.
const TURNS: usize = 200;

/// `back sweep <step>`: from its end up to its start, `step` px a frame; each frame's time, in ms.
pub(super) async fn sweep(
    step: f32,
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let list = list_of(view, cx)?;
    list.scroll_to_end();
    next_frame(window, cx, |cx| cx.refresh_windows()).await?;
    let mut times = Vec::new();
    let mut last = Instant::now();
    loop {
        let (moved, view) = (list.clone(), view.clone());
        next_frame(window, cx, move |cx| {
            moved.scroll_by(px(-step));
            // The conversation alone is drawn again, as a wheel's turn draws it.
            match view.read(cx).shown_thread() {
                Some(thread) => thread.update(cx, |_, cx| cx.notify()),
                None => view.update(cx, |_, cx| cx.notify()),
            }
        })
        .await?;
        times.push(last.elapsed().as_secs_f64() * 1000.);
        last = Instant::now();
        let top = list.logical_scroll_top();
        if top.item_ix == 0 && top.offset_in_item <= px(0.) {
            return Ok(json!({ "times": times }));
        }
    }
}
