//! `composer/Comments`: `<CommentChip comment onOpen? onRemove? />` and `<CommentCard comment />`.

use althar_kit_composer::comments::{CommentCard, CommentChip, CommentChipProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Comments/Comments.tsx", "CommentChip", chip);
    registry.component("src/composer/Comments/Comments.tsx", "CommentCard", card);
}

fn chip(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let de = props.de::<CommentChipProps>();
    let mut chip = CommentChip::new(props.id(), de.comment);
    if let Some(on) = props.handler("onOpen") {
        chip = chip.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        chip = chip.on_remove(move |_, _| on.call(()));
    }
    chip.into_any_element()
}

fn card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    CommentCard::new(props.de::<CommentChipProps>().comment).into_any_element()
}
