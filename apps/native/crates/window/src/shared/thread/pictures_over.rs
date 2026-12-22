//! A thread's pictures opened at full size, over the window, and saved on this computer (`ThreadHost.tsx`'s `openImage`
//! and `savePicture`).

use althar_kit_reads::lightbox::Lightbox;
use althar_kit_reads::shell::{ImageRef, PictureSaved, SavePicture, ThreadShell};
use althar_words::words;
use gpui_kit::{App, Task, Window};
use std::rc::Rc;

use crate::host::PictureKept;
use crate::model::{Scope, State};
use crate::views::host;

struct Showing {
    set: Vec<ImageRef>,
    at: usize,
}

/// The pictures open over a screen, if any are.
#[derive(Clone)]
pub struct PicturesOver(State<Option<Showing>>);

impl PicturesOver {
    pub fn new(scope: &Scope) -> PicturesOver {
        PicturesOver(State::new(None, scope))
    }

    /// What a thread's parts open a picture and save one with.
    pub fn give(&self, shell: &mut ThreadShell) {
        let showing = self.0.clone();
        shell.open_image = Some(Rc::new(move |image, set, _, _| {
            let set = set.unwrap_or_else(|| vec![image.clone()]);
            let at = set.iter().position(|one| *one == image).unwrap_or(0);
            showing.set(Some(Showing { set, at }));
        }));
        shell.save_picture = Some(saves());
    }

    /// The one open, over everything.
    pub fn over(&self) -> Option<Lightbox> {
        let showing = self.0.get();
        let Showing { set, at } = showing.as_ref()?;
        let (closes, moves) = (self.0.clone(), self.0.clone());
        let over = Lightbox::new("pictures", set.clone(), move |_, _| closes.set(None))
            .index(*at)
            .on_index_change(move |to, _, _| {
                moves.update(|showing| {
                    if let Some(showing) = showing {
                        showing.at = to;
                    }
                });
            })
            .on_save(saves());
        Some(over)
    }
}

/// Saves a picture's original, by Althar's address for it: what the window drew it from where that is its own copy.
fn saves() -> SavePicture {
    Rc::new(|image: ImageRef, _: &mut Window, cx: &mut App| {
        let Some(address) = image.original.or(image.src) else {
            let why = words().main.app.save_picture.cannot.into();
            return Task::ready(PictureSaved::Failed { why });
        };
        let kept = host(cx).save_picture(&address, &image.name);
        cx.spawn(async move |_| match kept.await {
            PictureKept::Kept => PictureSaved::Saved,
            PictureKept::Cancelled => PictureSaved::Cancelled,
            PictureKept::Failed(why) => PictureSaved::Failed { why: why.into() },
        })
    })
}
