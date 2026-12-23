//! The comments made on a page beside a conversation (`PageView.tsx`): they wait in that conversation's composer with the
//! others, numbered by their place there, each with its element and a picture of it.

use std::collections::BTreeMap;
use std::rc::Rc;

use althar_web::commenting::{PagePin, Pinned, Pointed};
use althar_web::picked::BoxRect;
use althar_web_view::{PageComment, PageComments};
use althar_window::shared::composer::comments::{CommentOn, Comments, GatheredComment, PageSpot};
use althar_window::shared::composer::picked::Viewport;
use gpui_kit::App;

use crate::pages::{crop_of, page_viewport, picked_as, picked_of};

/// Those of one conversation's draft.
struct OfDraft {
    comments: Comments,
    draft: String,
}

/// The page comments of `draft`.
pub fn of_draft(comments: Comments, draft: String) -> Rc<dyn PageComments> {
    Rc::new(OfDraft { comments, draft })
}

fn spot_of(comment: &GatheredComment) -> Option<&PageSpot> {
    match &comment.on {
        CommentOn::Page(spot) => Some(spot),
        _ => None,
    }
}

impl PageComments for OfDraft {
    fn next(&self) -> u32 {
        self.comments.comments_of(&self.draft).len() as u32 + 1
    }

    fn all(&self) -> Vec<PageComment> {
        let all = self.comments.comments_of(&self.draft);
        let on_pages = all.iter().enumerate().filter_map(|(at, comment)| {
            let spot = spot_of(comment)?;
            Some(PageComment {
                id: comment.id.clone(),
                note: comment.note.clone(),
                pin: PagePin {
                    n: at as u32 + 1,
                    selector: spot.picked.selector.clone(),
                    address: spot.address.clone(),
                },
                on: Pointed {
                    picked: picked_of(spot.picked.clone()),
                    at: BoxRect::default(),
                    crop: None,
                    address: spot.address.clone(),
                    viewport: page_viewport(spot.viewport.as_str()),
                },
            })
        });
        on_pages.collect()
    }

    fn save(&self, id: Option<&str>, note: &str, pointed: &Pointed, _: &mut App) {
        let on = CommentOn::Page(PageSpot {
            picked: picked_as(pointed.picked.clone()),
            address: pointed.address.clone(),
            viewport: Viewport::of(pointed.viewport.as_str()).unwrap_or(Viewport::Fit),
        });
        let crop = pointed.crop.as_deref().map(crop_of);
        (self.comments).save_page_comment(&self.draft, id, note, on, crop);
    }

    fn remove(&self, id: &str) {
        self.comments.drop_comment(&self.draft, id);
    }

    /// Those on the page as it is now, laid out as they were made, that it no longer has are from an earlier page.
    fn pinned(&self, pinned: &Pinned, viewport: &str) {
        let all = self.comments.comments_of(&self.draft);
        let states: BTreeMap<String, bool> = all
            .iter()
            .enumerate()
            .filter_map(|(at, comment)| {
                let spot = spot_of(comment)?;
                let here = spot.address == pinned.address && spot.viewport.as_str() == viewport;
                let found = pinned.found.contains(&(at as u32 + 1));
                here.then(|| (comment.id.clone(), !found))
            })
            .collect();
        if !states.is_empty() {
            self.comments.mark_earlier(&self.draft, &states);
        }
    }

    fn hears(&self, changed: Rc<dyn Fn()>) -> Box<dyn std::any::Any> {
        Box::new(self.comments.subscribe(&self.draft, move || changed()))
    }
}
