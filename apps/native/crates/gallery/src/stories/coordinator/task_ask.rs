//! `coordinator/TaskAsk`: `<TaskAsk title move to? why? state? said? onAnswer? busy? onOpen? />`, and the stories' own
//! `Answering`, which keeps what was answered.

use althar_kit_coordinator::{TaskAsk, TaskAskProps, TaskAskState};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/coordinator/TaskAsk/TaskAsk.tsx", "TaskAsk", task_ask);
    registry.local(
        "src/coordinator/TaskAsk/TaskAsk.stories.tsx",
        "Answering",
        answering,
    );
}

fn built(props: &Props, ask: TaskAsk) -> TaskAsk {
    let mut ask = ask;
    if let Some(on) = props.handler("onOpen") {
        ask = ask.on_open(move |_, _| on.call(()));
    }
    ask
}

fn task_ask(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut ask = built(props, TaskAsk::new(props.id(), props.de::<TaskAskProps>()));
    if let Some(on) = props.handler("onAnswer") {
        ask = ask.on_answer(move |yes, _, _| on.call(yes));
    }
    ask.into_any_element()
}

fn answering(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state((props.id(), "answering"), cx, |_, _| TaskAskState::Open);
    let mut data = props.de::<TaskAskProps>();
    data.state = *state.read(cx);
    built(props, TaskAsk::new(props.id(), data))
        .on_answer(move |yes, window, cx| {
            state.update(cx, |state, _| {
                *state = if yes {
                    TaskAskState::Done
                } else {
                    TaskAskState::Declined
                };
            });
            window.refresh();
        })
        .into_any_element()
}
