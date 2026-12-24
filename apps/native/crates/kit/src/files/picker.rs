//! The system's file picker, as a page's file input opens it: files, several at once.

use std::{path::PathBuf, rc::Rc};

use althar_words::words;
use gpui_kit::{App, AsyncApp, Global, PathPromptOptions, PromptButton, PromptLevel, Task, Window};

use crate::css::El;

/// What the picker answers in its place in a test build, once a spec has said.
pub struct FilesPicked(pub Vec<PathBuf>);

impl Global for FilesPicked {}

/// The files the person picks; none where they cancel, or where the system has no picker, which is said.
pub fn pick_files(cx: &App) -> Task<Vec<PathBuf>> {
    if let Some(picked) = cx.try_global::<FilesPicked>() {
        return Task::ready(picked.0.clone());
    }
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        // Beside files, Linux and Windows would ask for folders instead.
        multiple: true,
        ..Default::default()
    });
    cx.spawn(async move |cx| {
        let answered = answered(picked.await.ok(), cx);
        answered.unwrap_or_default()
    })
}

/// What the system's picker answered: none where the person cancelled, or where it couldn't open, which is said.
pub fn answered<T, E: std::fmt::Display>(
    said: Option<Result<Option<T>, E>>,
    cx: &AsyncApp,
) -> Option<T> {
    match said? {
        Ok(picked) => picked,
        Err(error) => {
            eprintln!("the file picker didn't open: {error}");
            cx.update(|cx| {
                let main = &words().main.app;
                let said = main.folders;
                let ok = [PromptButton::ok(main.updates.ok)];
                let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied())
                else {
                    return;
                };
                let _ = window.update(cx, |_, window, cx| {
                    let (level, why) = (PromptLevel::Critical, Some(said.unopened_detail));
                    drop(window.prompt(level, said.unopened, why, &ok, cx));
                });
            });
            None
        }
    }
}

/// What a page does with the files picked for it.
pub type Took = Rc<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;

#[cfg(feature = "test-support")]
thread_local! {
    /// What each window's file input does with its files, as it was last drawn.
    static INPUTS: std::cell::RefCell<std::collections::HashMap<gpui_kit::WindowId, Took>> = Default::default();
}

/// The file input the web has, hidden, beside the button that opens the picker: nothing is drawn of it, and a play that
/// gives it files ([`give_files`]) has them taken as the picker's are.
pub fn file_input(took: Took, window: &Window) -> El {
    #[cfg(feature = "test-support")]
    INPUTS.with_borrow_mut(|inputs| inputs.insert(window.window_handle().window_id(), took));
    #[cfg(not(feature = "test-support"))]
    let _ = (took, window);
    El::new()
        .tag("input")
        .attr("type", "file")
        .style("display", "none")
}

/// Gives the window's file input `paths`, as picking them in the system's dialog does: false where it has none.
#[cfg(feature = "test-support")]
pub fn give_files(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) -> bool {
    let took =
        INPUTS.with_borrow(|inputs| inputs.get(&window.window_handle().window_id()).cloned());
    match took {
        Some(took) => {
            took(paths, window, cx);
            true
        }
        None => false,
    }
}
