//! `thread/Lightbox/SavePicture`: Download, over a picture in the thread: in its top corner, shown as the pointer comes
//! over what holds it (which is `position: relative`) or as it takes focus, and always where nothing hovers. It saves
//! the full-size original through the shell's `save_picture`. Without that, or for a picture there is none of, nothing
//! shows.
//!
//! The web's `useSaving` is [`Saving`], kept by [`saving`] and moved by [`start`]: busy from the press (the save
//! dialog opens with it), Downloaded for a moment once it is kept, back at rest where the person cancelled, and why
//! where it wasn't kept, until it is pressed again. A press while one is under way does nothing.

use std::time::Duration;

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{Align, IconButton, IconButtonSize, IconButtonTone},
};
use althar_words::{types::SavePictureText, words};
use gpui_kit::{App, ElementId, Entity, SharedString, Window};

use crate::shell::{self, ImageRef, PictureSaved, thread_shell};

static STYLES: Module = Module::new("thread/Lightbox/SavePicture.module.css");

/// How long Downloaded shows on the button before it is Download again.
pub const SAID: Duration = Duration::from_millis(2000);

/// A picture there is an original of to save: one with its address, neither still coming nor lost.
pub fn savable(image: &ImageRef) -> bool {
    image.src.is_some() && image.status.is_none()
}

/// Saving one picture, as its button shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Saving {
    #[default]
    Idle,
    Busy,
    Saved,
    Failed {
        why: SharedString,
    },
}

impl Saving {
    /// Where a save that went as `done` says leaves the button.
    pub fn after(done: PictureSaved) -> Saving {
        match done {
            PictureSaved::Saved => Saving::Saved,
            PictureSaved::Cancelled => Saving::Idle,
            PictureSaved::Failed { why } => Saving::Failed { why },
        }
    }

    /// Its `data-state`: none at rest.
    pub fn state(&self) -> Option<&'static str> {
        match self {
            Saving::Idle => None,
            Saving::Busy => Some("busy"),
            Saving::Saved => Some("saved"),
            Saving::Failed { .. } => Some("failed"),
        }
    }

    /// The icon and the words of a save as it stands.
    pub fn looks(&self, t: &SavePictureText) -> (IconName, SharedString) {
        match self {
            Saving::Saved => (IconName::Check, t.saved.into()),
            Saving::Failed { why } => (IconName::Problem, t.failed(why).into()),
            Saving::Busy => (IconName::Download, t.busy.into()),
            Saving::Idle => (IconName::Download, t.label.into()),
        }
    }
}

/// What a button keeps of its save: how it stands, and which press it stands for, so a save that ends late says
/// nothing of a later one.
#[derive(Default)]
pub struct Kept {
    pub saving: Saving,
    press: u64,
}

impl Kept {
    /// Another picture stands where this one did: at rest, whatever becomes of a save under way.
    pub fn rest(&mut self) {
        self.saving = Saving::Idle;
        self.press += 1;
    }
}

/// The save kept under `id`, from frame to frame.
pub fn saving(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<Kept> {
    window.use_keyed_state((id.into(), "saving"), cx, |_, _| Kept::default())
}

/// Starts saving `image` with the shell's `save`; nothing while one is under way.
pub fn start(
    kept: &Entity<Kept>,
    save: &shell::SavePicture,
    image: ImageRef,
    window: &mut Window,
    cx: &mut App,
) {
    if kept.read(cx).saving == Saving::Busy {
        return;
    }
    let press = kept.update(cx, |kept, cx| {
        kept.saving = Saving::Busy;
        kept.press += 1;
        cx.notify();
        kept.press
    });
    let done = save(image, window, cx);
    let kept = kept.downgrade();
    cx.spawn(async move |cx| {
        let next = Saving::after(done.await);
        let saved = next == Saving::Saved;
        let stands = kept
            .update(cx, |kept, cx| {
                if kept.press != press {
                    return false;
                }
                kept.saving = next;
                cx.notify();
                true
            })
            .unwrap_or(false);
        if !(stands && saved) {
            return;
        }
        cx.background_executor().timer(SAID).await;
        let _ = kept.update(cx, |kept, cx| {
            if kept.press == press && kept.saving == Saving::Saved {
                kept.saving = Saving::Idle;
                cx.notify();
            }
        });
    })
    .detach();
}

/// Download, over a picture.
pub struct SavePicture {
    id: ElementId,
    image: ImageRef,
    text: Option<SavePictureText>,
}

impl SavePicture {
    pub fn new(id: impl Into<ElementId>, image: ImageRef) -> SavePicture {
        SavePicture {
            id: id.into(),
            image,
            text: None,
        }
    }

    pub fn text(mut self, text: SavePictureText) -> SavePicture {
        self.text = Some(text);
        self
    }

    /// The button, as an element of what holds it; nothing without a save, or for a picture there is none of.
    pub fn into_el(self, window: &mut Window, cx: &mut App) -> Option<El> {
        let t = self.text.unwrap_or(words().kit.thread.save_picture);
        let save = thread_shell().save_picture.clone()?;
        if !savable(&self.image) {
            return None;
        }
        let kept = saving(self.id.clone(), window, cx);
        let now = kept.read(cx).saving.clone();
        let (icon, label) = now.looks(&t);
        let image = self.image;
        let button = IconButton::new(self.id, icon, label)
            .size(IconButtonSize::Small)
            .tone(match now {
                Saving::Failed { .. } => IconButtonTone::Danger,
                _ => IconButtonTone::Default,
            })
            .busy(now == Saving::Busy)
            .tooltip_align(Align::End)
            // The picture under it opens on a press of its own, not on this one.
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                start(&kept, &save, image.clone(), window, cx)
            });
        let mut part = el(&STYLES, "save").tag("button");
        if let Some(state) = now.state() {
            part = part.attr("data-state", state);
        }
        Some(part.styling(button))
    }
}

#[cfg(test)]
mod tests {
    use althar_words::words;

    use super::{Saving, savable};
    use crate::shell::{ImageRef, ImageStatus, PictureSaved};

    #[test]
    fn it_is_at_rest_again_where_the_person_cancels_and_says_why_where_it_wasnt_kept() {
        assert_eq!(Saving::after(PictureSaved::Cancelled), Saving::Idle);
        assert_eq!(Saving::after(PictureSaved::Saved), Saving::Saved);
        let failed = Saving::after(PictureSaved::Failed {
            why: "The disk is full.".into(),
        });
        let t = words().kit.thread.save_picture;
        assert_eq!(failed.state(), Some("failed"));
        assert!(failed.looks(&t).1.contains("The disk is full."));
    }

    #[test]
    fn it_says_saving_from_the_press_and_downloaded_once_kept() {
        let t = words().kit.thread.save_picture;
        assert_eq!(Saving::Idle.looks(&t).1, t.label);
        assert_eq!(Saving::Idle.state(), None);
        assert_eq!(Saving::Busy.looks(&t).1, t.busy);
        assert_eq!(Saving::Saved.looks(&t).1, t.saved);
    }

    #[test]
    fn it_is_offered_on_a_picture_with_its_address_and_not_on_one_lost_or_still_coming() {
        let sent = ImageRef {
            name: "a.png".into(),
            src: Some("althar://a.png".into()),
            ..ImageRef::default()
        };
        assert!(savable(&sent));
        assert!(!savable(&ImageRef {
            src: None,
            ..sent.clone()
        }));
        assert!(!savable(&ImageRef {
            status: Some(ImageStatus::Failed),
            ..sent.clone()
        }));
        assert!(!savable(&ImageRef {
            status: Some(ImageStatus::Loading),
            ..sent
        }));
    }
}
