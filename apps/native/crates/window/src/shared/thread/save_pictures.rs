//! A thread's pictures saved on this computer (`ThreadHost.tsx`'s `savePicture`).

use std::rc::Rc;

use althar_kit_reads::shell::{ImageRef, PictureSaved, SavePicture};
use althar_words::words;
use gpui_kit::{App, Task, Window};

use crate::host::PictureKept;
use crate::views::host;

/// Saves a picture's original, by Althar's address for it: what the window drew it from where that is its own copy.
pub fn saves() -> SavePicture {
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
