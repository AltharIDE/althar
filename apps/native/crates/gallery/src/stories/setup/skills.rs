//! `setup/Skills`: `SkillInstall` and `SkillReview`.

use althar_kit_setup::{SkillInstall, SkillReview, SkillReviewModel, SkillsFound};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Skills/Skills.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SkillInstall", skill_install);
    registry.component(MODULE, "SkillReview", skill_review);
}

fn skill_install(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut install = SkillInstall::new(props.id())
        .found(props.get::<SkillsFound>("found"))
        .busy(props.bool("busy"))
        .error(props.get::<SharedString>("error"));
    if let Some(on) = props.handler("onFind") {
        install = install.on_find(move |source, _, _| on.call(source.to_string()));
    }
    if let Some(on) = props.handler("onReview") {
        install = install.on_review(move |path, _, _| on.call(path.to_string()));
    }
    install.into_any_element()
}

fn skill_review(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let card: SkillReviewModel = props.get("card").expect("a SkillReview is given its card");
    let mut review = SkillReview::new(props.id(), card).busy(props.bool("busy"));
    if let Some(on) = props.handler("onInstall") {
        review = review.on_install(move |replace, _, _| on.call(replace));
    }
    if let Some(on) = props.handler("onCancel") {
        review = review.on_cancel(move |_, _| on.call(()));
    }
    review.into_any_element()
}
