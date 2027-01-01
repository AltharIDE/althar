//! A text area's grip, at its bottom right corner, which pulls it taller and shorter (`resize: vertical`), drawn as
//! Chromium draws one: two strokes across the corner, black at 60% with white beside them, on whole device pixels.

use gpui_kit::{
    App, Bounds, DispatchPhase, Entity, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Styled as _, Window,
    black, canvas_again, div, fill, point, px, size, white,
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
            canvas_again(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    paint_strokes(bounds, window);
                    follow(pulled.clone(), least, window);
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

/// A run of device pixels in a row of a stroke: how far its left is from the corner's right, how far the row's top is from
/// its foot, and how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    left: usize,
    up: usize,
    wide: usize,
}

/// A stroke's rows from its top, down and left a pixel each, as Skia fills a line `thick` across with square ends: each
/// end has a corner of the line in it.
fn stroke(thick: usize, top: usize, foot: usize, right: usize) -> Vec<Run> {
    let rows = top + 1 - foot;
    (0..rows)
        .map(|row| {
            let below = rows - 1 - row;
            let (in_by, wide) = match thick {
                1 => (0, 1),
                2 if row == 0 => (0, 1),
                2 if below == 0 => (1, 2),
                2 => (0, 3),
                _ if below == 0 => (4, 1),
                _ if below == 1 => (2, 3),
                _ => (0, [2, 4, 5][row.min(2)]),
            };
            Run {
                left: right + row - in_by,
                up: top - row,
                wide,
            }
        })
        .collect()
}

/// The strokes of a grip on a display of this scale, each with whether it is a dark one: two dark, each with a light one
/// beside it that starts as far under it as it is thick. Chromium lays them out from the corner in device pixels
/// (`ScrollableAreaPainter::DrawPlatformResizerImage`), a pixel of CSS thick rounded up; how the ends are rounded was read
/// from what it draws at 1, 1.1, 1.25, 1.5, 1.75, 2 and 3.
fn strokes(scale: f32) -> Vec<(bool, Vec<Run>)> {
    let thick = (scale.ceil() as usize).clamp(1, 3);
    let margin = (2. * scale).round() as usize;
    let foot = margin + 1 - thick / 3;
    let right = margin + 1 + thick / 3;
    let long = (7. * scale - 1.).round();
    let short = (3.5 * scale - 1.5).ceil();
    let lined = |length: f32| {
        let top = foot + length as usize + thick - 1;
        [
            (true, stroke(thick, top, foot, right)),
            (
                false,
                stroke(thick, top.saturating_sub(thick).max(foot), foot, right),
            ),
        ]
    };
    [long, short].into_iter().flat_map(lined).collect()
}

/// Draws them in the corner, black and white at 60% in either theme.
fn paint_strokes(bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let corner = bounds.bottom_right();
    let length = |pixels: usize| px(pixels as f32 / scale);
    for (dark, rows) in strokes(scale) {
        let ink = if dark { black() } else { white() }.opacity(0.6);
        for run in rows {
            let at = corner - point(length(run.left), length(run.up));
            let of = size(length(run.wide), length(1));
            window.paint_quad(fill(Bounds::new(at, of), ink));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strokes;

    /// The corner as it is drawn, a row a line from the top one that has any: `#` dark, `o` light, `+` the one on the other.
    fn drawn(scale: f32) -> Vec<String> {
        let all = strokes(scale);
        let of = |dark: bool, up: usize, left: usize| {
            (all.iter().filter(|(is, _)| *is == dark))
                .flat_map(|(_, rows)| rows)
                .any(|run| run.up == up && (run.left + 1 - run.wide..=run.left).contains(&left))
        };
        let across = (all.iter().flat_map(|(_, rows)| rows))
            .map(|run| run.left)
            .max();
        let top = (all.iter().flat_map(|(_, rows)| rows))
            .map(|run| run.up)
            .max();
        (1..=top.unwrap())
            .rev()
            .map(|up| {
                let row: String = (1..=across.unwrap())
                    .rev()
                    .map(|left| match (of(true, up, left), of(false, up, left)) {
                        (true, true) => '+',
                        (true, false) => '#',
                        (false, true) => 'o',
                        (false, false) => '.',
                    })
                    .collect();
                row.trim_end_matches('.').to_owned()
            })
            .filter(|row| !row.is_empty())
            .collect()
    }

    /// As headless Chromium draws the grip of a text area on displays of these scales.
    #[test]
    fn it_is_drawn_as_chromium_draws_it_at_each_scale() {
        assert_eq!(
            drawn(1.),
            [
                "......#", ".....#o", "....#o", "...#o", "..#o..#", ".#o..#o", "#o..#o"
            ]
        );
        assert_eq!(
            drawn(1.25),
            [
                "........#",
                ".......###",
                "......##+",
                ".....##+oo",
                "....##+oo",
                "...##+oo#",
                "..##+oo###",
                ".##+oo##+",
                "##+oo##+oo",
                "##oo.##oo",
            ]
        );
        let half = drawn(1.5);
        assert_eq!(half.len(), 12);
        assert_eq!(half[6], "....##+oo.#");
        assert_eq!(half[11], "##oo..##oo");
        let double = drawn(2.);
        assert_eq!(double.len(), 15);
        assert_eq!(double[7], "......##+oo..#");
        assert_eq!(double[14], "##oo...##oo");
        let triple = drawn(3.);
        assert_eq!(triple.len(), 23);
        assert_eq!(triple[20], "###++ooo...###++ooo");
        assert_eq!(triple[22], "..#..o.......#..o");
    }
}
