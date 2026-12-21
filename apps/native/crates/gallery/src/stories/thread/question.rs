//! `thread/Question`: `<Question title? parts answer? defaultAnswer? answeredFrom? onAnswer? answering? error?
//! withdrawn? onUndo? defaultPick? focusOnMount? />`.

use std::time::Duration;

use althar_kit_thread::question::{Question, QuestionAnswer, QuestionProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Question/Question.tsx", "Question", question);
}

/// What a story that holds its answer itself keeps (SentThenAnswered's `sent` and `answer`).
#[derive(Default)]
struct Held {
    sent: Option<QuestionAnswer>,
    answer: Option<QuestionAnswer>,
}

fn question(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<QuestionProps>();
    // A story that holds the answer in its own state (SentThenAnswered) writes a handler of its own, not a mock:
    // busy while it sends, then answered 400 ms on, as its `useState`s and its timeout have it.
    let held = props
        .function("onAnswer")
        .filter(|answer| !answer.mock)
        .map(|_| window.use_keyed_state((props.id(), "held"), cx, |_, _| Held::default()));
    if let Some(held) = &held {
        let held = held.read(cx);
        given.answering = held.sent.is_some() && held.answer.is_none();
        given.answer = Some(held.answer.clone());
    }
    let mut question = Question::new(props.id(), given);
    if let Some(answer) = props.handler("onAnswer") {
        question = question.on_answer(move |given, window, cx| {
            answer.call(given);
            let Some(held) = &held else { return };
            let sent = given.clone();
            held.update(cx, |held, cx| {
                held.sent = Some(sent.clone());
                cx.notify();
            });
            let held = held.downgrade();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    let Some(held) = held.upgrade() else { return };
                    let _ = cx.update(|window, cx| {
                        held.update(cx, |held, cx| {
                            held.answer = Some(sent);
                            cx.notify();
                        });
                        window.refresh();
                    });
                })
                .detach();
        });
    }
    if let Some(undo) = props.handler("onUndo") {
        question = question.on_undo(move |given, _, _| undo.call(given));
    }
    question.into_any_element()
}
