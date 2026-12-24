//! Dragging in a page and into it. A page that isn't in a window of the system's has nobody to drag for it: CEF asks the
//! helper to ([`start`]), and the helper carries what is dragged with the pointer the window passes on, over the page it
//! came from, until it is let go ([`mouse`]). Its picture is drawn over the page's frame, as the system would draw it
//! under the pointer. What of it another app could take is said as it starts ([`FromHelper::Dragging`]): dragged out of the
//! window, it is the window's to hand to the system, and over for the page.
//!
//! Files dragged over the page from the person's desktop come from the window ([`files`]), which hears them.
//!
//! What a page doesn't take falls where Electron's pages let it: nowhere. Chromium would open it in the page's place
//! (a file, a link), so the address it would go to is refused without a word ([`fell_here`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use althar_web::protocol::{DragKind, FromHelper, MouseKind};
use cef::*;

use crate::cef_page::{Floating, Held, Shared, redraw};
use crate::say;

/// What is dragged over the page now.
pub struct Drag {
    data: Held<DragData>,
    /// What its source lets be done with it.
    allowed: DragOperationsMask,
    /// What the page under it would do with it, as it last said.
    would: DragOperationsMask,
    /// The page has been told it is over it.
    entered: bool,
    /// Dragged from the page itself, which waits to hear how it ended.
    own: bool,
}

/// What fell on the page last, and when.
pub struct Fell {
    at: Instant,
    /// The dropped link's address, where it is a link.
    link: String,
}

/// How long after something fell Chromium may still open it in the page's place.
const FALLING: Duration = Duration::from_secs(2);

fn nothing() -> DragOperationsMask {
    DragOperationsMask::from(sys::cef_drag_operations_mask_t::DRAG_OPERATION_NONE)
}

fn drag(shared: &Shared) -> std::sync::MutexGuard<'_, Option<Drag>> {
    shared
        .drag
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

/// The page starts dragging something of its own: whether the helper carries it.
pub fn start(shared: &Shared, data: Option<&mut DragData>, allowed: DragOperationsMask) -> bool {
    // A copy: CEF keeps its own only for the call.
    let Some(data) = data.and_then(|data| ImplDragData::clone(data)) else {
        return false;
    };
    let scale = shared.view().scale;
    let picture = picture(&data, scale);
    shared.view().dragged = picture;
    say(&for_others(shared, &data));
    // A page can't be handed a file's contents back (an image dragged): it takes the drag without them.
    data.reset_file_contents();
    *drag(shared) = Some(Drag {
        data: Held(data),
        allowed,
        would: nothing(),
        entered: false,
        own: true,
    });
    true
}

/// What of a drag another app could take. A page says what it drags, so only a web address is a link, never a file's, and a
/// file is one written here, of the picture dragged.
fn for_others(shared: &Shared, data: &DragData) -> FromHelper {
    let link = CefString::from(&data.link_url()).to_string();
    let web = link.starts_with("https://") || link.starts_with("http://");
    FromHelper::Dragging {
        page: shared.page,
        text: CefString::from(&data.fragment_text()).to_string(),
        html: CefString::from(&data.fragment_html()).to_string(),
        link: if web { link } else { String::new() },
        file: picture_file(shared, data).map(|path| path.to_string_lossy().into_owned()),
    }
}

/// The picture dragged, written to a file of its own name, in a folder of the page's that its next takes the place of.
fn picture_file(shared: &Shared, data: &DragData) -> Option<PathBuf> {
    if data.file_contents(None) == 0 {
        return None;
    }
    // The name is the page's word: no more of it than a name.
    let said = CefString::from(&data.file_name()).to_string();
    let name = Path::new(&said).file_name()?.to_owned();
    let own = std::env::temp_dir().join(format!("althar-dragged-{}", std::process::id()));
    althar_web::frames::own_folder(&own).ok()?;
    let folder = own.join(shared.page.to_string());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(name);
    let mut writer =
        stream_writer_create_for_file(Some(&CefString::from(path.to_string_lossy().as_ref())))?;
    let written = data.file_contents(Some(&mut writer));
    drop(writer);
    (written > 0).then_some(path)
}

/// The picture Chromium made of what is dragged, to draw under the pointer.
fn picture(data: &DragData, scale: f32) -> Option<Floating> {
    if data.has_image() == 0 {
        return None;
    }
    let image = data.image()?;
    let (mut width, mut height) = (0, 0);
    let bytes = image.as_bitmap(
        scale,
        ColorType::BGRA_8888,
        AlphaType::PREMULTIPLIED,
        Some(&mut width),
        Some(&mut height),
    )?;
    let mut pixels = vec![0u8; bytes.size()];
    let read = bytes.data(Some(&mut pixels), 0);
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if read < width as usize * height as usize * 4 {
        return None;
    }
    let grip = data.image_hotspot();
    Some(Floating {
        width,
        height,
        pixels,
        grip: (grip.x, grip.y),
        // Nowhere until the pointer moves.
        at: None,
    })
}

/// What the page under the drag would do with it, which the pointer says.
pub fn would(shared: &Shared, operation: DragOperationsMask) {
    if let Some(drag) = drag(shared).as_mut() {
        drag.would = operation;
    }
    let raw = operation.as_ref().0;
    let has = |one: sys::cef_drag_operations_mask_t| raw & one.0 != 0;
    let cursor = if has(sys::cef_drag_operations_mask_t::DRAG_OPERATION_COPY) {
        "copy"
    } else if has(sys::cef_drag_operations_mask_t::DRAG_OPERATION_LINK) {
        "alias"
    } else if raw == 0 {
        "no-drop"
    } else {
        "grabbing"
    };
    say(&FromHelper::Cursor {
        page: shared.page,
        cursor: cursor.into(),
    });
}

/// The pointer while the page drags something of its own: whether it was the drag's, and so not the page's.
pub fn mouse(
    shared: &Arc<Shared>,
    host: &BrowserHost,
    kind: MouseKind,
    event: &MouseEvent,
) -> bool {
    if !drag(shared).as_ref().is_some_and(|drag| drag.own) {
        return false;
    }
    match kind {
        MouseKind::Move => over(shared, host, event),
        MouseKind::Leave => out(shared, host),
        // Another button pressed meanwhile is nothing.
        MouseKind::Down => {}
        MouseKind::Up => fall(shared, host, event),
    }
    true
}

/// Files, or words, dragged over the page from outside Althar. A link's address is words, or the page would go there.
pub fn from_outside(
    shared: &Arc<Shared>,
    host: &BrowserHost,
    kind: DragKind,
    paths: &[String],
    text: &str,
    event: &MouseEvent,
) {
    match kind {
        DragKind::Over | DragKind::Drop => {
            if drag(shared).is_none() {
                let Some(data) = drag_data_create() else {
                    return;
                };
                for path in paths {
                    let name = std::path::Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    data.add_file(
                        Some(&CefString::from(path.as_str())),
                        Some(&CefString::from(name.as_str())),
                    );
                }
                if !text.is_empty() {
                    data.set_fragment_text(Some(&CefString::from(text)));
                }
                *drag(shared) = Some(Drag {
                    data: Held(data),
                    allowed: DragOperationsMask::from(
                        sys::cef_drag_operations_mask_t::DRAG_OPERATION_COPY,
                    ),
                    would: nothing(),
                    entered: false,
                    own: false,
                });
            }
            if kind == DragKind::Over {
                over(shared, host, event);
            } else {
                fall(shared, host, event);
            }
        }
        DragKind::Out => {
            give_up(shared, host);
        }
        DragKind::Leave => {
            out(shared, host);
            *drag(shared) = None;
        }
    }
}

/// The page hears of the drag over it, and its picture is where the pointer is. What the page does as it is told calls
/// back into this module, so nothing is held meanwhile.
fn over(shared: &Shared, host: &BrowserHost, event: &MouseEvent) {
    let Some((mut entering, allowed)) = drag(shared).as_mut().map(|drag| {
        let entering = (!std::mem::replace(&mut drag.entered, true))
            .then(|| ImplDragData::clone(&drag.data.0))
            .flatten();
        (entering, drag.allowed)
    }) else {
        return;
    };
    if entering.is_some() {
        host.drag_target_drag_enter(entering.as_mut(), Some(event), allowed);
    }
    host.drag_target_drag_over(Some(event), allowed);
    let shown = {
        let mut view = shared.view();
        let shown = view.dragged.as_mut().map(|dragged| {
            dragged.at = Some((event.x, event.y));
        });
        shown.is_some()
    };
    if shown {
        redraw(shared);
    }
}

/// The drag left the page: it may come back, or be let go elsewhere, which does nothing.
fn out(shared: &Shared, host: &BrowserHost) {
    let left = drag(shared).as_mut().is_some_and(|drag| {
        drag.would = nothing();
        std::mem::take(&mut drag.entered)
    });
    if left {
        host.drag_target_drag_leave();
    }
    let hidden = shared
        .view()
        .dragged
        .as_mut()
        .is_some_and(|dragged| dragged.at.take().is_some());
    if hidden {
        redraw(shared);
    }
}

/// Let go: the page takes it where it said it would, and its source hears what came of it.
fn fall(shared: &Shared, host: &BrowserHost, event: &MouseEvent) {
    over(shared, host, event);
    let Some(drag) = drag(shared).take() else {
        return;
    };
    *shared
        .fell
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Some(Fell {
        at: Instant::now(),
        link: CefString::from(&drag.data.0.link_url()).to_string(),
    });
    // Whether the page takes it is asked of it over again as it falls: what it last said may not have come back yet.
    host.drag_target_drop(Some(event));
    ended(shared, host, drag, (event.x, event.y));
}

/// The drag is given up, as Escape does.
pub fn give_up(shared: &Shared, host: &BrowserHost) -> bool {
    out(shared, host);
    let Some(mut drag) = drag(shared).take_if(|drag| drag.own) else {
        return false;
    };
    drag.would = nothing();
    ended(shared, host, drag, (0, 0));
    true
}

fn ended(shared: &Shared, host: &BrowserHost, drag: Drag, at: (i32, i32)) {
    if drag.own {
        host.drag_source_ended_at(at.0, at.1, drag.would);
        host.drag_source_system_drag_ended();
    }
    if shared.view().dragged.take().is_some() {
        redraw(shared);
    }
    say(&FromHelper::Cursor {
        page: shared.page,
        cursor: "default".into(),
    });
}

/// Whether an address the page goes to is only what fell on it just now: a file, or the link dropped.
pub fn fell_here(shared: &Shared, url: &str) -> bool {
    shared
        .fell
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .as_ref()
        .is_some_and(|fell| {
            fell.at.elapsed() < FALLING
                && (url.starts_with("file:") || (!fell.link.is_empty() && fell.link == url))
        })
}
