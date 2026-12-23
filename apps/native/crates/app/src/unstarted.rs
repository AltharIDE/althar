//! Althar opened with nothing to run on: no Node, or no runtime, beside it (a broken or half-copied install). It says so
//! in a window of its own and ends, where an app opened from the desktop would otherwise end saying nothing (Electron's
//! main comes to the same box as its runtime keeps failing to start).

use althar_kit::ActiveTheme as _;
use althar_kit::theme::{Appearance, Theme, colour};
use althar_words::words;
use gpui_kit::{
    App, AppContext as _, AsyncApp, Bounds, Context, IntoElement, PromptButton, PromptLevel,
    Render, Styled as _, Window, WindowBounds, WindowOptions, div, px, size,
};

/// The window the box stands in: Althar's paper, no larger than the box needs.
struct Paper;

impl Render for Paper {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Paper>) -> impl IntoElement {
        div().size_full().bg(colour(cx.theme().tokens.n_1))
    }
}

/// Says that Althar can't start, and returns once the person has read it.
pub fn say() {
    gpui_kit::application().run(|cx: &mut App| {
        gpui_kit::base::init(cx);
        cx.set_app_identity(althar_shell::APP_ID, "Althar");
        althar_window::views::init(cx);
        Theme::set(Appearance::of(cx.window_appearance()), cx);
        crate::prompts::set_up(cx);
        let bounds = Bounds::centered(None, size(px(560.), px(260.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some(althar_shell::desktop_id().into()),
            ..Default::default()
        };
        let opening = cx.open_window(options, |_, cx| cx.new(|_| Paper));
        cx.activate(true);
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok(window) = opening.await {
                let said = words().main.app.runtime;
                let ok = [PromptButton::ok(words().main.app.updates.ok)];
                let detail = said.stopped(1.);
                let asked = window.update(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        said.stopped_title,
                        Some(&detail),
                        &ok,
                        cx,
                    )
                });
                if let Ok(asked) = asked {
                    let _ = asked.await;
                }
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
