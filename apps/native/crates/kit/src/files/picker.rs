//! The system's file picker, as a page's file input opens it: files and folders, several at once.

use std::path::PathBuf;

use gpui_kit::{App, Global, PathPromptOptions, Task};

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
        prompt: None,
        ..PathPromptOptions::default()
    });
    cx.foreground_executor().spawn(async move {
        let answered = picked.await.ok().and_then(Result::ok).flatten();
        answered.unwrap_or_default()
    })
}
