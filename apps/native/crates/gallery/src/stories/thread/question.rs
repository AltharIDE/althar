//! `thread/Question`: `<Question title? parts answer? defaultAnswer? answeredFrom? onAnswer? answering? error?
//! withdrawn? onUndo? defaultPick? focusOnMount? />`.

use althar_kit_thread::question::{Question, QuestionProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Question/Question.tsx", "Question", question);
}

fn question(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut question = Question::new(props.id(), props.de::<QuestionProps>());
    if let Some(answer) = props.handler("onAnswer") {
        question = question.on_answer(move |given, _, _| answer.call(given));
    }
    if let Some(undo) = props.handler("onUndo") {
        question = question.on_undo(move |given, _, _| undo.call(given));
    }
    question.into_any_element()
}
