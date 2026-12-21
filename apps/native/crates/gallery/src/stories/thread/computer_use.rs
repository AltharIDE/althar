//! `thread/ComputerUse`: `<ComputerUse phase activity ask? answered? latest? pending? error? stopKeys? onAnswer?
//! onTakeOver? onResume? onStop?>`.

use althar_kit::{css::El, foundations::vocabulary::ComputerPhase};
use althar_kit_thread::{
    computer_use::{ComputerAnswer, ComputerAsk, ComputerLatest, ComputerUse},
    part::IntoEl as _,
};
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::tree::{Props, Registry};

const COMPUTER_USE: &str = "src/thread/ComputerUse/ComputerUse.tsx";
const STORIES: &str = "src/thread/ComputerUse/ComputerUse.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(COMPUTER_USE, "ComputerUse", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.local(STORIES, "Playing", |props, _, _| {
        Playing { id: props.id() }.into_any_element()
    });
}

/// `Playing`: as the window drives it, an answer folds the ask at once, and the session takes it a moment later.
#[derive(IntoElement)]
struct Playing {
    id: ElementId,
}

/// What the story keeps: how it was answered, and where the session stands.
struct Kept {
    answered: Option<ComputerAnswer>,
    phase: ComputerPhase,
}

impl RenderOnce for Playing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state((self.id.clone(), "playing"), cx, |_, _| Kept {
            answered: None,
            phase: ComputerPhase::Asking,
        });
        let (answered, phase) = {
            let kept = kept.read(cx);
            (kept.answered.clone(), kept.phase)
        };
        let set = move |phase: ComputerPhase, answered: Option<ComputerAnswer>| {
            let kept = kept.clone();
            move |window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| {
                    kept.phase = phase;
                    if answered.is_some() {
                        kept.answered = answered.clone();
                    }
                });
                window.refresh();
            }
        };
        let ask = ComputerAsk {
            id: "ask-1".into(),
            reason:
                "Copy the reviewed note from Writer into Reader, and check that Reader shows it."
                    .into(),
            display: true,
        };
        let computer = if phase == ComputerPhase::Asking || answered.is_none() {
            ComputerUse::new(
                (self.id.clone(), "use"),
                phase,
                SharedString::from("Waiting for you to approve computer use."),
            )
            .ask(ask)
            .on_answer(move |given, window, cx| set(ComputerPhase::Active, Some(given))(window, cx))
        } else {
            ComputerUse::new(
                (self.id.clone(), "use"),
                phase,
                SharedString::from("Computer access approved."),
            )
            .on_take_over(set(ComputerPhase::Paused, None))
            .on_resume(set(ComputerPhase::Active, None))
            .on_stop(set(ComputerPhase::Stopped, None))
        };
        computer
    }
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let phase = props
        .get::<ComputerPhase>("phase")
        .unwrap_or(ComputerPhase::Active);
    let mut computer = ComputerUse::new(props.id(), phase, props.text("activity"));
    if let Some(ask) = props.get::<ComputerAsk>("ask") {
        computer = computer.ask(ask);
    }
    if let Some(answered) = props.get::<ComputerAnswer>("answered") {
        computer = computer.answered(answered);
    }
    if let Some(latest) = props.get::<ComputerLatest>("latest") {
        computer = computer.latest(latest);
    }
    if let Some(pending) = props.str("pending") {
        computer = computer.pending(pending.to_owned());
    }
    if let Some(error) = props.str("error") {
        computer = computer.error(error.to_owned());
    }
    if let Some(keys) = props.str("stopKeys") {
        computer = computer.stop_keys(keys.to_owned());
    }
    if let Some(on) = props.handler("onAnswer") {
        computer = computer.on_answer(move |answer, _, _| on.call(answer));
    }
    if let Some(on) = props.handler("onTakeOver") {
        computer = computer.on_take_over(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onResume") {
        computer = computer.on_resume(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStop") {
        computer = computer.on_stop(move |_, _| on.call(()));
    }
    computer.into_el(window, cx)
}
