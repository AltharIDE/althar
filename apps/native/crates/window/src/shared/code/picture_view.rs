//! A markdown file's pictures drawn, each read from its thread's place as [`FilePicture`] reads it (the renderer's
//! `pictureOf`, `shared/code/FilePicture.tsx`): in what a task changed, and in the file beside its thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::Workspace;
use althar_contract::CodeText;
use althar_kit::css::El;
use althar_kit_reads::markdown::{DrawImage, FileImage};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyElement, App, ElementId, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, img, px, relative,
};

use super::file_picture::{FilePicture, Pictured};
use crate::model::Scope;

/// How round a picture's corners are (`.md img`).
const CORNER: f32 = 6.;

/// A picture as it was last read, decoded once for each read of it.
struct Decoded {
    of: Rc<CodeText>,
    src: SharedString,
    image: Arc<Image>,
}

struct Kept {
    picture: FilePicture,
    decoded: RefCell<Option<Rc<Decoded>>>,
}

impl Kept {
    fn decoded(&self) -> Option<Rc<Decoded>> {
        let read = self.picture.read()?;
        if let Some(decoded) = self.decoded.borrow().as_ref()
            && Rc::ptr_eq(&decoded.of, &read)
        {
            return Some(decoded.clone());
        }
        let format = ImageFormat::from_mime_type(&read.image.as_ref()?.r#type)?;
        let bytes = STANDARD.decode(&read.image.as_ref()?.data).ok()?;
        let Pictured::Image { src, .. } = self.picture.shown() else {
            return None;
        };
        let decoded = Rc::new(Decoded {
            of: read,
            src: src.into(),
            image: Arc::new(Image::from_bytes(format, bytes)),
        });
        *self.decoded.borrow_mut() = Some(decoded.clone());
        Some(decoded)
    }
}

/// The pictures of a markdown file on show, read as long as it is.
struct Pictures {
    workspace: Rc<Workspace>,
    scope: Scope,
    thread_id: String,
    kept: RefCell<HashMap<SharedString, Rc<Kept>>>,
}

impl Pictures {
    fn at(&self, path: &SharedString) -> Rc<Kept> {
        let mut kept = self.kept.borrow_mut();
        kept.entry(path.clone())
            .or_insert_with(|| {
                let picture = FilePicture::new(
                    &self.workspace,
                    &self.scope,
                    &self.thread_id,
                    path,
                    "",
                    None,
                    None,
                );
                Rc::new(Kept {
                    picture,
                    decoded: RefCell::default(),
                })
            })
            .clone()
    }
}

/// How wide the file says a picture is: a number of px, or a share of the page.
fn width_of(said: &str) -> Option<gpui_kit::DefiniteLength> {
    let said = said.trim();
    match said.strip_suffix('%') {
        Some(share) => Some(relative(share.trim().parse::<f32>().ok()? / 100.)),
        None => Some(px(said.trim_end_matches("px").trim().parse().ok()?).into()),
    }
}

/// The picture, never past the page; its words while it is read and where it can't be.
fn drawn(kept: &Kept, image: &FileImage) -> AnyElement {
    let Some(decoded) = kept.decoded() else {
        return div().child(image.alt.clone()).into_any_element();
    };
    let id = ElementId::Name(format!("picture:{}", image.path).into());
    let mut picture = img(decoded.image.clone()).max_w_full().rounded(px(CORNER));
    if let Some(width) = image.width.as_deref().and_then(width_of) {
        picture = picture.w(width);
    }
    El::new()
        .tag("img")
        .attr("src", decoded.src.clone())
        .attr("alt", image.alt.clone())
        .on(div().id(id).role(Role::Image).aria_label(image.alt.clone()))
        .observed()
        .style("max-width", "100%")
        .element(picture)
        .into_any_element()
}

/// Draws the pictures a markdown file of the thread's place names, kept under `id` while it is on show.
pub fn pictures(
    id: impl Into<ElementId>,
    workspace: &Rc<Workspace>,
    scope: &Scope,
    thread_id: &str,
    window: &mut Window,
    cx: &mut App,
) -> DrawImage<FileImage> {
    let made = || Pictures {
        workspace: workspace.clone(),
        scope: scope.clone(),
        thread_id: thread_id.to_owned(),
        kept: RefCell::default(),
    };
    let kept = window.use_keyed_state(id, cx, |_, _| Rc::new(made()));
    let mut held = kept.read(cx).clone();
    if held.thread_id != thread_id {
        held = Rc::new(made());
        kept.update(cx, |kept, _| *kept = held.clone());
    }
    Rc::new(move |image, _, _| drawn(&held.at(&image.path), image))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, relative};

    use super::width_of;

    #[test]
    fn a_width_is_px_or_a_share_of_the_page_as_the_file_says_it() {
        assert_eq!(width_of("48"), Some(px(48.).into()));
        assert_eq!(width_of("48px"), Some(px(48.).into()));
        assert_eq!(width_of("50%"), Some(relative(0.5)));
        assert_eq!(width_of("auto"), None);
    }
}
