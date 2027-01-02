//! `primitives/MergeButton`: `<MergeButton onMerge? onBypassQueue? queued? standing? strip? whenGreen? onLeave? variant?
//! size? busy? disabled?>{words?}</MergeButton>`.

use althar_kit::primitives::{ButtonSize, ButtonVariant, MergeButton, MergeStanding};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/MergeButton/MergeButton.tsx", "MergeButton");
    registry.component(
        "src/primitives/MergeButton/MergeButton.tsx",
        "MergeButton",
        merge_button,
    );
}

fn merge_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut merge = MergeButton::new(props.id())
        .queued(props.bool("queued"))
        .standing(props.get::<MergeStanding>("standing"))
        .strip(props.bool("strip"))
        .when_green(props.bool("whenGreen"))
        .variant(
            props
                .get::<ButtonVariant>("variant")
                .unwrap_or(ButtonVariant::Signal),
        )
        .size(props.get::<ButtonSize>("size").unwrap_or_default())
        .busy(props.bool("busy"))
        .disabled(props.bool("disabled"));
    let words = props.text("children");
    if !words.is_empty() {
        merge = merge.words(words);
    }
    if let Some(label) = props.str("aria-label") {
        merge = merge.label(label.to_owned());
    }
    if let Some(on_merge) = props.handler("onMerge") {
        merge = merge.on_merge(move |_, _| on_merge.call(()));
    }
    if let Some(on_bypass) = props.handler("onBypassQueue") {
        merge = merge.on_bypass_queue(move |_, _| on_bypass.call(()));
    }
    if let Some(on_leave) = props.handler("onLeave") {
        merge = merge.on_leave(move |_, _| on_leave.call(()));
    }
    merge.into_any_element()
}
