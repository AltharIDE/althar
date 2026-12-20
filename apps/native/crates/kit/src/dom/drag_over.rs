//! Files held over a part, and dropped on it (`useDragOver`). The web counts a drag's enters and leaves over what is in
//! the part to know whether files are over it; GPUI hit-tests the part the pointer is over itself, and styles one while
//! files are held over it by `drag_over::<ExternalPaths>`. What is left is taking them: [`takes_files`] gives a part
//! the files dropped on it, and with no `on_drop` it takes none.

use std::path::PathBuf;

use gpui_kit::{App, ExternalPaths, InteractiveElement, Window};

/// `element`, taking the files dropped on it, where there is an `on_drop`.
pub fn takes_files<E: InteractiveElement>(
    element: E,
    on_drop: Option<impl Fn(&[PathBuf], &mut Window, &mut App) + 'static>,
) -> E {
    match on_drop {
        Some(on_drop) => element.on_drop(move |paths: &ExternalPaths, window, cx| {
            if !paths.paths().is_empty() {
                on_drop(paths.paths(), window, cx);
            }
        }),
        None => element,
    }
}
