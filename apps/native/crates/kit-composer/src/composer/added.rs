//! What is added to the composer, dropped, pasted or picked: each file's name, size and kind, read off the thread that
//! answers the person.

use std::rc::Rc;

use gpui_kit::{App, ClipboardEntry, SharedString, Window};

/// How a file came to the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedBy {
    Drop,
    Paste,
    Pick,
}

/// A file or folder added to the composer, as read from where it is: the web's `File`, which a browser reads for the
/// page, is here its path, its name and size as the file system says them, and, pasted as a picture with no file
/// behind it, the picture itself.
#[derive(Clone, Debug)]
pub struct AddedFile {
    pub path: Option<std::path::PathBuf>,
    pub name: SharedString,
    pub size: u64,
    pub folder: bool,
    /// A picture pasted with no file behind it.
    pub image: Option<std::sync::Arc<gpui_kit::Image>>,
}

impl AddedFile {
    /// Whether the host would draw it as an image: by its extension, as a drop's type says it on the web.
    pub fn is_picture(&self) -> bool {
        self.image.is_some()
            || self
                .path
                .as_ref()
                .and_then(|path| path.extension())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_string_lossy().to_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp"
                    )
                })
    }
}

/// What takes the files added: dropped, pasted or picked.
pub type OnAddFiles = Rc<dyn Fn(Vec<AddedFile>, AddedBy, &mut Window, &mut App)>;

/// Reads each path's name, size and kind off the thread that answers the person, then hands them to `on`.
pub(super) fn read_paths(
    paths: Vec<std::path::PathBuf>,
    by: AddedBy,
    on: OnAddFiles,
    window: &mut Window,
    cx: &mut App,
) {
    if paths.is_empty() {
        return;
    }
    let read = cx.background_executor().spawn(async move {
        paths
            .into_iter()
            .map(|path| {
                let meta = std::fs::metadata(&path).ok();
                AddedFile {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default()
                        .into(),
                    size: meta.as_ref().map_or(0, |meta| meta.len()),
                    folder: meta.as_ref().is_some_and(|meta| meta.is_dir()),
                    path: Some(path),
                    image: None,
                }
            })
            .collect::<Vec<_>>()
    });
    window
        .spawn(cx, async move |cx| {
            let added = read.await;
            cx.update(|window, cx| on(added, by, window, cx)).ok();
        })
        .detach();
}

/// What is pasted as files or a picture is added; words are the field's to paste.
pub(super) fn pasted(add: &OnAddFiles, window: &mut Window, cx: &mut App) {
    let Some(clipboard) = cx.read_from_clipboard() else {
        cx.propagate();
        return;
    };
    let mut paths = Vec::new();
    let mut pictures = Vec::new();
    for entry in clipboard.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(external) => {
                paths.extend(external.paths().iter().cloned())
            }
            ClipboardEntry::Image(image) => pictures.push(AddedFile {
                path: None,
                name: "image.png".into(),
                size: image.bytes().len() as u64,
                folder: false,
                image: Some(std::sync::Arc::new(image.clone())),
            }),
            _ => {}
        }
    }
    if paths.is_empty() && pictures.is_empty() {
        cx.propagate();
        return;
    }
    // An action heard on its way down goes on to the field unless it is stopped.
    cx.stop_propagation();
    if !pictures.is_empty() {
        add(pictures, AddedBy::Paste, window, cx);
    }
    read_paths(paths, AddedBy::Paste, add.clone(), window, cx);
}
