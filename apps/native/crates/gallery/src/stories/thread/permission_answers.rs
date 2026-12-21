//! `thread/Permission/PermissionAnswers`: `<PermissionAnswers request project onAnswer />`.

use althar_kit_thread::permission_answers::{PermissionAnswers, PermissionAnswersProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Permission/PermissionAnswers.tsx",
        "PermissionAnswers",
        permission_answers,
    );
}

fn permission_answers(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut answers = PermissionAnswers::new(props.id(), props.de::<PermissionAnswersProps>());
    if let Some(answer) = props.handler("onAnswer") {
        answers = answers.on_answer(move |given, _, _| answer.call(given));
    }
    answers.into_any_element()
}
