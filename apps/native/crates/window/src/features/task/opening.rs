//! What opens a task's thread: what the person asked for, in their words, with the images and files they sent
//! (`TaskView.tsx`'s `openingOf`).

use althar_contract::{
    Product, ReviewBrief, ThreadSnapshot, Unfurl, UnfurlChange, UnfurlChangeState,
};
use althar_words::words;

use crate::shared::thread::blocks::{Block, Delivery, YouBlock};
use crate::shared::thread::rounds::RoundBlock;
use crate::shared::words::ago;

/// The id of what opens the thread.
pub const REQUEST: &str = "request";

/// The pull request a review reviews, unfurled under what the person asked. Open, as it was when the review began: Althar
/// doesn't listen to someone else's pull request.
fn reviewed(review: &ReviewBrief) -> Unfurl {
    let prefix = if review.product == Product::Gitlab {
        '!'
    } else {
        '#'
    };
    Unfurl::Change(UnfurlChange {
        key: words()
            .app
            .task
            .review_card
            .key(&format!("{prefix}{}", review.number)),
        kind: Default::default(),
        pasted: None,
        product: review.product,
        repository: review.repository.clone(),
        state: UnfurlChangeState::Open,
        title: review.title.clone(),
        url: review.url.clone(),
        extra: Default::default(),
    })
}

/// What the person asked for, once the thread's start is held; none for a task they asked nothing of.
pub fn opening_of(
    snapshot: &ThreadSnapshot,
    earlier: bool,
    now: jiff::Timestamp,
) -> Option<RoundBlock> {
    let task = &snapshot.task;
    let asked =
        task.request.is_some() || task.request_pictures.is_some() || task.request_files.is_some();
    if !asked || earlier {
        return None;
    }
    Some(RoundBlock::Block(Block::You(YouBlock {
        id: REQUEST.to_owned(),
        r#move: format!("message:{REQUEST}"),
        text: task.request.clone().unwrap_or_default(),
        at: task
            .started_at
            .as_deref()
            .map(|at| ago(at, now))
            .unwrap_or_default(),
        delivery: Delivery::Delivered,
        links: task.review.iter().map(reviewed).collect(),
        pictures: task.request_pictures.clone().unwrap_or_default(),
        files: task.request_files.clone().unwrap_or_default(),
        comments: None,
    })))
}
