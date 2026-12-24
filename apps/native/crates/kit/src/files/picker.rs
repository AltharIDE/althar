//! The system's file picker, as a page's file input opens it: files and folders, several at once.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{App, Global, PathPromptOptions, Task, Window};

use crate::css::El;

/// What the picker answers in its place in a test build, once a spec has said.
pub struct FilesPicked(pub Vec<PathBuf>);

impl Global for FilesPicked {}

/// The files and folders the person picks; none where they cancel.
pub fn pick_files(cx: &App) -> Task<Vec<PathBuf>> {
    if let Some(picked) = cx.try_global::<FilesPicked>() {
        return Task::ready(picked.0.clone());
    }
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: true,
        multiple: true,
        ..Default::default()
    });
    cx.foreground_executor().spawn(async move {
        let answered = picked.await.ok().and_then(Result::ok).flatten();
        answered.unwrap_or_default()
    })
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
