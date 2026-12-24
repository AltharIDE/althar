//! Althar opened with nothing to run on: no Node, or no runtime, beside it (a broken or half-copied install). It says so
//! in a window of its own and ends, where an app opened from the desktop would otherwise end saying nothing (Electron's
//! main comes to the same box as its runtime keeps failing to start).

use std::io::ErrorKind::{PermissionDenied, QuotaExceeded, ReadOnlyFilesystem, StorageFull};
use std::path::Path;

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

/// What stops the runtime, by its exit code where nothing more is known: a disk that is full or a folder it may not write in
/// stops it each time, and opening Althar again, which is all the code says to do, mends neither.
pub fn why(profile: &Path, code: i32) -> String {
    said(keeps(profile), &profile.to_string_lossy(), code)
}

fn said(kept: std::io::Result<()>, folder: &str, code: i32) -> String {
    let said = words().main.app.runtime;
    match kept.map_err(|error| error.kind()) {
        Err(StorageFull | QuotaExceeded) => said.no_room(folder),
        Err(ReadOnlyFilesystem | PermissionDenied) => said.no_writing(folder),
        _ => said.stopped(f64::from(code)),
    }
}

/// As much as the runtime writes as it makes its store.
const ROOM: usize = 4 << 20;

/// Whether the folder takes what is written in it.
fn keeps(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let tried = folder.join(format!(".room-{}", std::process::id()));
    let kept = std::fs::write(&tried, vec![1; ROOM]);
    let _ = std::fs::remove_file(&tried);
    kept
}

/// Says that Althar can't start, and returns once the person has read it.
pub fn say(profile: &Path) {
    let detail = why(profile, 1);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_takes_nothing_is_named_and_one_that_does_is_left_as_it_was() {
        let runtime = words().main.app.runtime;
        let finds = |kind: std::io::ErrorKind| said(Err(kind.into()), "/home/kim", 1);
        assert_eq!(finds(StorageFull), runtime.no_room("/home/kim"));
        assert_eq!(finds(ReadOnlyFilesystem), runtime.no_writing("/home/kim"));
        assert_eq!(finds(PermissionDenied), runtime.no_writing("/home/kim"));
        let folder = std::env::temp_dir().join(format!("althar-unstarted-{}", std::process::id()));
        assert_eq!(why(&folder, 7), runtime.stopped(7.));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir(&folder).unwrap();
    }
}
