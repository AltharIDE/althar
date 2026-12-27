//! What waits on the main thread has its turn between frames, however long each takes. Only a real window's display link
//! and AppKit's own run loop show it, so this one is an app with a `main` of its own.

#[cfg(target_os = "macos")]
fn main() {
    use std::{
        rc::Rc,
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    use gpui::{
        AppContext as _, Application, Bounds, Context, IntoElement, Render, Window, WindowBounds,
        WindowOptions, div, point, px, size,
    };

    static FRAMES: AtomicUsize = AtomicUsize::new(0);

    /// Every frame asks for the next, and takes longer than a display shows one.
    struct Slow;

    impl Render for Slow {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            FRAMES.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(25));
            window.request_animation_frame();
            div()
        }
    }

    const LASTS: Duration = Duration::from_secs(4);
    const EVERY: Duration = Duration::from_millis(20);

    // What the app's own thread never comes to is said from another.
    std::thread::spawn(|| {
        std::thread::sleep(LASTS * 5);
        eprintln!(
            "a task never had its turn, over {} frames",
            FRAMES.load(Ordering::Relaxed)
        );
        std::process::exit(1);
    });
    Application::with_platform(Rc::new(gpui_platform_macos::MacPlatform::new(false))).run(|cx| {
        let bounds = Bounds::new(point(px(100.), px(100.)), size(px(400.), px(300.)));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Slow),
        )
        .detach();
        cx.activate(true);
        cx.spawn(async move |cx| {
            // The app's start is no part of it.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let (began, before) = (Instant::now(), FRAMES.load(Ordering::Relaxed));
            let (mut most, mut turns) = (0, 0);
            while began.elapsed() < LASTS {
                let frames = FRAMES.load(Ordering::Relaxed);
                cx.background_executor().timer(EVERY).await;
                most = most.max(FRAMES.load(Ordering::Relaxed) - frames);
                turns += 1;
            }
            let frames = FRAMES.load(Ordering::Relaxed) - before;
            println!("{turns} turns over {frames} frames, {most} at most before one");
            // Counted in frames, which take as long as the machine will: two, and some for the timer to end in. Without a
            // window, or with frames that don't follow each other, there would be hardly any.
            std::process::exit(if most <= 5 && frames > 15 { 0 } else { 1 });
        })
        .detach();
    });
}

#[cfg(not(target_os = "macos"))]
fn main() {}
