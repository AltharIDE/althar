//! The comments waiting in a composer, each a chip after what is written (`DraftComposer.tsx`): what it says, a picture of
//! the spot, and taking it off; one on a page opens it again there.

use std::rc::Rc;

use althar_kit_composer::comments::CommentChip;
use gpui_kit::{App, Window};

use super::comments::{CommentOn, Comments, GatheredComment};
use super::kit;

/// Opens a comment on a page again, by its id.
pub type Reopens = Rc<dyn Fn(&GatheredComment, &mut Window, &mut App)>;

/// The chips of the comments waiting under `key`, in their order, each by its number.
pub fn comment_chips(comments: &Comments, key: &str, reopens: &Reopens) -> Vec<CommentChip> {
    // A draft kept from before has its crops read as it shows, or it could never be sent.
    comments.load_crops(key);
    let all = comments.comments_of(key);
    let chips = all.iter().enumerate().map(|(at, comment)| {
        let (dropping, of, id) = (comments.clone(), key.to_owned(), comment.id.clone());
        let mut chip =
            kit::comment(comment, at + 1).on_remove(move |_, _| dropping.take_off(&of, &id));
        if !matches!(comment.on, CommentOn::Diff(_)) {
            let (reopens, on) = (reopens.clone(), comment.clone());
            chip = chip.on_open(move |window, cx| reopens(&on, window, cx));
        }
        chip
    });
    chips.collect()
}
