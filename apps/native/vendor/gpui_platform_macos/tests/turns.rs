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

    if std::env::var_os("TRIAL_CHILD").is_none() {
        for unmended in [true, false, true, false] {
            let mut own = std::process::Command::new(std::env::current_exe().unwrap());
            own.env("TRIAL_CHILD", "1");
            if unmended { own.env("ALTHAR_TRIAL_UNMENDED", "1"); }
            eprintln!("RUN unmended {unmended}");
            let _ = own.status();
        }
        return;
    }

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
            let (began, frames) = (Instant::now(), FRAMES.load(Ordering::Relaxed));
            let (mut worst, mut turns) = (Duration::ZERO, 0);
            while began.elapsed() < LASTS {
                let due = Instant::now() + EVERY;
                cx.background_executor().timer(EVERY).await;
                worst = worst.max(due.elapsed());
                turns += 1;
            }
            let frames = FRAMES.load(Ordering::Relaxed) - frames;
            println!("{turns} turns over {frames} frames, the latest {worst:?} late");
            let fair = worst < Duration::from_millis(250);
            // Without a window, or with frames that don't follow each other, nothing would be shown by it.
            let drawn = frames > 80;
            std::process::exit(if fair && drawn { 0 } else { 1 });
        })
        .detach();
    });
}

#[cfg(not(target_os = "macos"))]
fn main() {}
