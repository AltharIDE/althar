//! The comments waiting in a composer, each a chip after what is written (`DraftComposer.tsx`): what it says, a picture of
//! the spot, and taking it off; one on a page opens it again there.

use std::rc::Rc;

use althar_kit_composer::comments::{
    CommentChip, CommentCrop, CommentFact, ComposerComment as KitComment, FactKind as KitFact,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use super::comments::{CommentOn, Comments, ComposerComment, FactKind, composer_comment};

/// Opens a comment on a page again, by its id.
pub type Reopens = Rc<dyn Fn(&str, &mut Window, &mut App)>;

fn kit_comment(comment: ComposerComment) -> KitComment {
    KitComment {
        id: comment.id.into(),
        n: comment.n as u32,
        note: comment.note.into(),
        place: comment.place.into(),
        status: comment.status.map(Into::into),
        crop: comment.crop.map(|crop| CommentCrop {
            src: crop.src.into(),
            width: crop.width as f32,
            height: crop.height as f32,
        }),
        facts: comment
            .facts
            .into_iter()
            .map(|fact| CommentFact {
                label: fact.label.into(),
                value: fact.value.into(),
                kind: match fact.kind {
                    FactKind::Plain => None,
                    FactKind::Code => Some(KitFact::Code),
                    FactKind::Colour => Some(KitFact::Colour),
                    FactKind::Quote => Some(KitFact::Quote),
                },
            })
            .collect(),
    }
}

/// The chips of the comments waiting under `key`, in their order, each by its number.
pub fn comment_chips(comments: &Comments, key: &str, reopens: &Reopens) -> Vec<AnyElement> {
    let all = comments.comments_of(key);
    let chips = all.iter().enumerate().map(|(at, comment)| {
        let (dropping, of, id) = (comments.clone(), key.to_owned(), comment.id.clone());
        let mut chip = CommentChip::new(
            SharedString::from(format!("comment-{}", comment.id)),
            kit_comment(composer_comment(comment, at + 1)),
        )
        .on_remove(move |_, _| dropping.drop_comment(&of, &id));
        if matches!(comment.on, CommentOn::Page(_)) {
            let (reopens, id) = (reopens.clone(), comment.id.clone());
            chip = chip.on_open(move |window, cx| reopens(&id, window, cx));
        }
        chip.into_any_element()
    });
    chips.collect()
}
