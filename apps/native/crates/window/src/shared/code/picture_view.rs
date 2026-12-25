//! A markdown file's pictures drawn, each read from its thread's place as [`FilePicture`] reads it (the renderer's
//! `pictureOf`, `shared/code/FilePicture.tsx`): in what a task changed, and in the file beside its thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::Workspace;
use althar_contract::CodeText;
use althar_kit::css::El;
use althar_kit::foundations::picture::{Raster, raster};
use althar_kit_reads::markdown::{DrawImage, FileImage};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyElement, App, AppContext as _, AsyncApp, ElementId, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ParentElement as _, RenderImage, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};

use super::file_picture::FilePicture;
use crate::model::Scope;

/// How round a picture's corners are (`.md img`).
const CORNER: f32 = 6.;

/// A picture as it is drawn.
#[derive(Clone)]
enum Drawn {
    /// A drawing (SVG), which GPUI draws at the size it is shown.
    Drawing(Arc<Image>),
    /// One in pixels.
    Raster(Arc<RenderImage>),
}

/// A picture as it was last read, made ready to draw once for each read of it.
struct Decoded {
    of: Rc<CodeText>,
    src: SharedString,
    drawn: Drawn,
}

struct Kept {
    picture: FilePicture,
    decoded: RefCell<Option<Rc<Decoded>>>,
    /// The read being made ready.
    making: RefCell<Option<Rc<CodeText>>>,
}

/// How much of a picture's `data:` address is kept: what tells what it is of, where the whole is megabytes held again.
const ADDRESS: usize = 48;

/// What is drawn of a picture's own bytes, as text, and how its `data:` address starts.
fn made_of(media_type: &str, data: &str) -> Option<(SharedString, Drawn)> {
    let format = ImageFormat::from_mime_type(media_type)?;
    let bytes = STANDARD.decode(data).ok()?;
    let drawn = match format {
        ImageFormat::Svg => Drawn::Drawing(Arc::new(Image::from_bytes(format, bytes))),
        _ => Drawn::Raster(raster(&bytes)?),
    };
    let start = data.get(..ADDRESS).unwrap_or(data);
    Some((format!("data:{media_type};base64,{start}").into(), drawn))
}

impl Kept {
    /// The picture as last read, once it is ready to draw; until then, as it was before.
    fn decoded(self: &Rc<Self>, scope: &Scope, cx: &mut App) -> Option<Rc<Decoded>> {
        let read = self.picture.read()?;
        let decoded = self.decoded.borrow().clone();
        let ready = decoded.as_ref().is_some_and(|it| Rc::ptr_eq(&it.of, &read));
        let making = (self.making.borrow().as_ref()).is_some_and(|it| Rc::ptr_eq(it, &read));
        if !ready
            && !making
            && let Some(image) = &read.image
        {
            *self.making.borrow_mut() = Some(read.clone());
            let (media_type, data) = (image.r#type.clone(), image.data.clone());
            let made = cx.background_spawn(async move { made_of(&media_type, &data) });
            let (kept, scope) = (Rc::downgrade(self), scope.clone());
            cx.spawn(async move |cx: &mut AsyncApp| {
                let made = made.await;
                let (Some(kept), Some((src, drawn))) = (kept.upgrade(), made) else {
                    return;
                };
                cx.update(|cx| {
                    kept.drop_from(cx);
                    if let Drawn::Drawing(image) = &drawn {
                        image.claim_asset(cx);
                    }
                });
                let of = read;
                *kept.decoded.borrow_mut() = Some(Rc::new(Decoded { of, src, drawn }));
                scope.changed();
            })
            .detach();
        }
        decoded
    }

    /// Lets go of what the window holds of it.
    fn drop_from(&self, cx: &mut App) {
        match self.decoded.borrow_mut().take().map(|it| it.drawn.clone()) {
            Some(Drawn::Drawing(image)) => image.release_asset(cx),
            Some(Drawn::Raster(image)) => cx.drop_image(image, None),
            None => {}
        }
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
                    making: RefCell::default(),
                })
            })
            .clone()
    }
}

/// How wide the file says a picture is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wide {
    Px(f32),
    /// A share of the page.
    Share(f32),
}

fn width_of(said: &str) -> Option<Wide> {
    let said = said.trim();
    match said.strip_suffix('%') {
        Some(share) => Some(Wide::Share(share.trim().parse::<f32>().ok()? / 100.)),
        None => Some(Wide::Px(said.trim_end_matches("px").trim().parse().ok()?)),
    }
}

/// The picture, never past the page; its words while it is read and where it can't be.
fn drawn(kept: &Rc<Kept>, scope: &Scope, image: &FileImage, cx: &mut App) -> AnyElement {
    let Some(decoded) = kept.decoded(scope, cx) else {
        return div().child(image.alt.clone()).into_any_element();
    };
    let id = ElementId::Name(format!("picture:{}", image.path).into());
    let wide = image.width.as_deref().and_then(width_of);
    let mut shown = El::new()
        .tag("img")
        .attr("src", decoded.src.clone())
        .attr("alt", image.alt.clone())
        .on(match image.alt.is_empty() {
            // `alt=""`: a picture that only adorns is nothing to read.
            true => div().id(id),
            false => div().id(id).role(Role::Image).aria_label(image.alt.clone()),
        })
        .observed();
    let share = match wide {
        Some(Wide::Share(share)) => share.min(1.),
        _ => 1.,
    };
    // A line shrinks a box wider than its block to it, as far as its least width.
    shown = shown
        .style("min-width", "0px")
        .style("max-width", format!("{}%", share * 100.));
    match &decoded.drawn {
        Drawn::Drawing(drawing) => {
            let drawing = img(drawing.clone()).max_w_full().rounded(px(CORNER));
            shown.element(match wide {
                Some(Wide::Px(width)) => drawing.w(px(width)),
                _ => drawing,
            })
        }
        Drawn::Raster(picture) => shown.element(
            Raster::new(picture.clone())
                .wide(match wide {
                    Some(Wide::Px(width)) => Some(width),
                    _ => None,
                })
                .corner(px(CORNER)),
        ),
    }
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
    let kept = window.use_passing_state(id, cx, |_, cx| {
        // Gone, what the window holds of them goes too.
        cx.on_release(|pictures: &mut Rc<Pictures>, cx| {
            for kept in pictures.kept.borrow().values() {
                kept.drop_from(cx);
            }
        })
        .detach();
        Rc::new(made())
    });
    let mut held = kept.read(cx).clone();
    if held.thread_id != thread_id {
        held = Rc::new(made());
        kept.update(cx, |kept, _| *kept = held.clone());
    }
    Rc::new(move |image, _, cx| drawn(&held.at(&image.path), &held.scope, image, cx))
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::{Drawn, Wide, made_of, width_of};

    /// Two frames of one pixel, a red one then a blue one.
    const MOVING: &[u8] = b"GIF89a\x01\x00\x01\x00\x91\x00\x00\xff\x00\x00\x00\x00\xff\x00\x00\x00\x00\x00\x00\
        \x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\
        \x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x4c\x01\x00\x3b";

    #[test]
    fn one_that_moves_is_read_at_its_first_frame() {
        let (src, drawn) = made_of("image/gif", &STANDARD.encode(MOVING)).expect("read");
        assert!(src.starts_with("data:image/gif;base64,R0lGOD"));
        let Drawn::Raster(image) = drawn else {
            panic!("a frame of it");
        };
        assert_eq!(image.frame_count(), 1);
        assert_eq!(
            image.as_bytes(0).as_deref(),
            Some(&[0, 0, 0xff, 0xff][..]),
            "red, blue first"
        );
        assert!(made_of("image/gif", "not a picture").is_none());
    }

    #[test]
    fn a_width_is_px_or_a_share_of_the_page_as_the_file_says_it() {
        assert_eq!(width_of("48"), Some(Wide::Px(48.)));
        assert_eq!(width_of("48px"), Some(Wide::Px(48.)));
        assert_eq!(width_of("50%"), Some(Wide::Share(0.5)));
        assert_eq!(width_of("auto"), None);
    }
}
