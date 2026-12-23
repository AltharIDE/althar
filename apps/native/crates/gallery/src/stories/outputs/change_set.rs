//! `outputs/ChangeSet`: `<ChangeSet state host? prs branch? remote? uncommitted? push? note? checks? went? needs?
//! target? needActions? review? actions? error? onReviewDiff? diffKey? onOpenFile? folders? />`.

use althar_kit_outputs::{ChangeSet, ChangeSetProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::stories::primitives::problem::problem_words;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/ChangeSet/ChangeSet.tsx",
        "ChangeSet",
        change_set,
    );
}

fn change_set(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = props.placed(ChangeSet::new(props.id(), props.de::<ChangeSetProps>()));
    if let Some(push) = props.node("push") {
        card = card.push(push);
    }
    if let Some(note) = props.node("note") {
        card = card.note(note);
    }
    let actions = props.nodes("actions");
    if !actions.is_empty() {
        card = card.actions(actions.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(error) = problem_words(props, "error") {
        card = card.error(error);
    }
    if let Some(actions) = props.at("needActions")
        && let Some(entries) = actions.value().entries()
    {
        for (kind, _) in entries.iter() {
            if let Some(action) = actions.node(kind) {
                card = card.need_action(kind.to_string(), action);
            }
        }
    }
    if let Some(on) = props.handler("onReviewDiff") {
        card = card.on_review_diff(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenFile") {
        card = card.on_open_file(move |path, _, _| on.call(path.to_owned()));
    }
    card.into_any_element()
}
