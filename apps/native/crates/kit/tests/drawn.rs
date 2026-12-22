//! What Windows draws, read back from a real window, drawn through Direct3D: its shaders are written apart from the other
//! platforms' and hear of a change to what GPUI paints only where it is brought to them (vendor/README.md, 54 on). Several
//! shadows in a row, a box that cuts what it holds to its round corners, a dashed border and what is under a box blurred,
//! each at the pixels that say whether it was.
//!
//! It opens a real window, so it runs where it is asked for by name (`-- --ignored`), on its own step in CI, which keeps
//! the picture (`ALTHAR_DRAWN`, a file to write it to).

#![cfg(windows)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{
    App, AppContext, AsyncApp, BackdropFilter, Bounds, BoxShadow, Context, Corners, IntoElement,
    ParentElement, Render, Styled, Window, WindowBounds, WindowKind, WindowOptions, canvas, div,
    hsla, point, px, rgb, size,
};

struct Drawn;

/// The stripes a blur mixes: black and white by turns, this wide.
const STRIPE: usize = 4;

impl Render for Drawn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ink = |alpha: f32| hsla(0., 0., 0., alpha);
        // A button's edge, and what it casts, as the kit's say it.
        let button = |left: f32| {
            div()
                .absolute()
                .left(px(left))
                .top(px(80.))
                .w(px(60.))
                .h(px(24.))
                .rounded(px(7.))
                .bg(rgb(0xffffff))
                .shadow(vec![
                    BoxShadow {
                        color: ink(0.2),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(1.),
                        inset: true,
                    },
                    BoxShadow {
                        color: ink(0.3),
                        offset: point(px(0.), px(2.)),
                        blur_radius: px(4.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                ])
        };
        let stripes = (0..50).map(|at| {
            let colour = if at % 2 == 0 { 0x000000 } else { 0xffffff };
            div()
                .absolute()
                .top(px(0.))
                .left(px((at * STRIPE) as f32))
                .w(px(STRIPE as f32))
                .h(px(60.))
                .bg(rgb(colour))
        });
        let blurred = canvas(
            |_, _, _| (),
            |bounds, _, window, _| {
                let backdrop = BackdropFilter {
                    blur: px(12.),
                    saturation: 1.,
                };
                window.paint_backdrop(bounds, Corners::all(px(12.)), backdrop);
            },
        );
        div()
            .size_full()
            .relative()
            .bg(rgb(0xffffff))
            .children(stripes)
            .child(
                blurred
                    .absolute()
                    .left(px(40.))
                    .top(px(10.))
                    .w(px(100.))
                    .h(px(40.)),
            )
            // Over the blur, drawn after it.
            .child(
                div()
                    .absolute()
                    .left(px(84.))
                    .top(px(24.))
                    .w(px(12.))
                    .h(px(12.))
                    .bg(rgb(0x00ff00)),
            )
            .children([button(20.), button(110.)])
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(130.))
                    .w(px(40.))
                    .h(px(40.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(div().size_full().bg(rgb(0xff0000))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(80.))
                    .top(px(130.))
                    .w(px(90.))
                    .h(px(40.))
                    .border_2()
                    .border_dashed()
                    .border_color(rgb(0x000000)),
            )
    }
}

#[test]
#[ignore = "opens a real window on the desktop: run by name, alone"]
fn direct3d_draws_what_the_other_platforms_do() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90));
        eprintln!("the window wasn't drawn within 90s");
        std::process::exit(1);
    });
    let read = Arc::new(Mutex::new(None));
    let kept = read.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        cx.spawn(async move |cx: &mut AsyncApp| {
            let window = cx
                .update(|cx| {
                    cx.open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                                point(px(100.), px(100.)),
                                size(px(320.), px(240.)),
                            ))),
                            titlebar: None,
                            kind: WindowKind::PopUp,
                            ..Default::default()
                        },
                        |_, cx| cx.new(|_| Drawn),
                    )
                })
                .await
                .expect("the window");
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let taken = window.update(cx, |_, window, _| {
                (window.scale_factor(), window.render_to_image())
            });
            *kept.lock().unwrap() = Some(taken.expect("the window is open"));
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    let (scale, picture) = read.lock().unwrap().take().expect("a picture was taken");
    let picture = picture.expect("the window's picture");
    if let Some(path) = std::env::var_os("ALTHAR_DRAWN") {
        picture.save(path).expect("the picture is kept");
    }
    // The pixel at a place of the window's.
    let at = |x: f32, y: f32| -> [i32; 3] {
        let pixel = picture.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        [pixel[0].into(), pixel[1].into(), pixel[2].into()]
    };
    let grey = |[r, g, b]: [i32; 3]| (r - g).abs() <= 3 && (g - b).abs() <= 3;

    // Every edge is ink on white, the first button's and those after, and what they cast is under them.
    for left in [20., 110.] {
        for (x, y) in [
            (left + 30.5, 80.5),
            (left + 0.5, 92.5),
            (left + 30.5, 103.5),
        ] {
            let edge = at(x, y);
            assert!(
                grey(edge) && (190..=215).contains(&edge[0]),
                "{edge:?} at {x}, {y}"
            );
        }
        assert_eq!(
            at(left + 30.5, 92.5),
            [255; 3],
            "inside the button at {left}"
        );
        let cast = at(left + 30.5, 105.5);
        assert!(
            grey(cast) && (150..=250).contains(&cast[0]),
            "{cast:?} under {left}"
        );
    }
    // Cut to its round corners, and whole inside them.
    assert_eq!(at(21., 131.), [255; 3], "past the corner");
    assert_eq!(at(40., 150.), [255, 0, 0], "inside");
    // Dashes, with gaps between.
    let top: Vec<i32> = (84..166).map(|x| at(x as f32 + 0.5, 131.)[0]).collect();
    assert!(
        top.iter().any(|&red| red < 40) && top.iter().any(|&red| red > 215),
        "{top:?}"
    );
    // The stripes as they were beside the blur and past its corners, and one grey within it, but for what is over it.
    assert_eq!(
        (at(10., 30.), at(14., 30.)),
        ([0; 3], [255; 3]),
        "the stripes"
    );
    assert_eq!(
        (at(41., 11.), at(45., 11.)),
        ([0; 3], [255; 3]),
        "past its corner"
    );
    for x in [70., 74., 110., 114.] {
        let mixed = at(x, 30.);
        assert!(
            grey(mixed) && (100..=155).contains(&mixed[0]),
            "{mixed:?} at {x}"
        );
    }
    assert_eq!(at(90., 30.), [0, 255, 0], "what is drawn over it");
}
