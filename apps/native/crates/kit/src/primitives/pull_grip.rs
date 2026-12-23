//! A text area's grip, at its bottom right corner, which pulls it taller and shorter (`resize: vertical`), drawn as
//! Chromium draws one: two strokes across the corner, black at 60% with white at
//! 60% beside each, on whole device pixels.

use gpui_kit::{
    App, Bounds, DispatchPhase, Entity, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Styled as _, Window,
    black, canvas, div, fill, point, px, size, white,
};

/// The corner that takes the pointer, as wide and as tall as a scrollbar is.
const CORNER: f32 = 15.;

/// How tall a text area was pulled, and where the pointer took its grip.
#[derive(Default)]
pub(super) struct Pulled {
    pub height: Option<f32>,
    from: Option<(Pixels, f32)>,
}

/// The grip of an area that stands `tall` now and is never pulled shorter than `least`.
pub(super) fn pull_grip(pulled: Entity<Pulled>, tall: f32, least: f32) -> impl IntoElement {
    let taken = pulled.clone();
    div()
        .absolute()
        .right_0()
        .bottom_0()
        .size(px(CORNER))
        .cursor_ns_resize()
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            // The words under it keep their selection, and the focus stays where it was.
            cx.stop_propagation();
            taken.update(cx, |pulled, _| {
                pulled.from = Some((event.position.y, pulled.height.unwrap_or(tall)));
            });
        })
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    strokes(bounds, window);
                    follow(pulled, least, window);
                },
            )
            .size_full(),
        )
}

/// While it is pulled, the pointer anywhere moves it and letting go anywhere ends it.
fn follow(pulled: Entity<Pulled>, least: f32, window: &mut Window) {
    let moving = pulled.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx: &mut App| {
        let Some((y, tall)) = moving
            .read(cx)
            .from
            .filter(|_| phase == DispatchPhase::Capture)
        else {
            return;
        };
        let held = event.pressed_button == Some(MouseButton::Left);
        moving.update(cx, |pulled, _| match held {
            true => pulled.height = Some((tall + f32::from(event.position.y - y)).max(least)),
            false => pulled.from = None,
        });
        window.refresh();
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx: &mut App| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            pulled.update(cx, |pulled, _| pulled.from = None);
        }
    });
}

/// The two strokes: each a step left and down for every device pixel, a pixel of CSS wide.
fn strokes(bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let corner = bounds.bottom_right();
    // The same in both themes.
    let ink = black().opacity(0.6);
    let wide = scale.round().max(1.);
    for across in [6.5, 2.5_f32] {
        for step in 0..(across * scale).round() as usize {
            let (left, up) = (
                3. * scale + step as f32,
                (across + 2.5) * scale - step as f32,
            );
            let at = point(px(-left / scale), px(-up.round() / scale));
            let stroke = size(px(wide / scale), px(1. / scale));
            window.paint_quad(fill(Bounds::new(corner + at, stroke), ink));
            // A lit edge beside it, white at 60%, which shows on the dark theme's grounds.
            let lit = corner + at + point(px(wide / scale), px(0.));
            window.paint_quad(fill(Bounds::new(lit, stroke), white().opacity(0.6)));
        }
    }
}
