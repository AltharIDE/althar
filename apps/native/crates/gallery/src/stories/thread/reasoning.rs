//! `thread/Reasoning`: `<Reasoning took? source? summary? live? defaultOpen?>{words}</Reasoning>` and
//! `<Thinking took? slow?>{doing}</Thinking>`.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    reasoning::{Reasoning, thinking},
};
use gpui_kit::{App, IntoElement, Task, Window};

use crate::tree::{Props, Registry};

const REASONING: &str = "src/thread/Reasoning/Reasoning.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(REASONING, "Reasoning", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(REASONING, "Thinking", |props, window, cx| {
        thinking_part(props, window, cx).into_any_element()
    });
    registry.story(
        "thread-reasoning--thinking-then-folding",
        |props, window, cx| thinking_then_folding(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut reasoning = Reasoning::new(props.id())
        .live(props.bool("live"))
        .default_open(props.bool("defaultOpen"));
    if let Some(took) = props.str("took") {
        reasoning = reasoning.took(took.to_owned());
    }
    if let Some(source) = props.str("source") {
        reasoning = reasoning.source(source.to_owned());
    }
    if let Some(summary) = props.str("summary") {
        reasoning = reasoning.summary(summary.to_owned());
    }
    for child in props.children() {
        reasoning = reasoning.child(child);
    }
    reasoning.into_el(window, cx)
}

pub fn thinking_part(props: &Props, _: &mut Window, _: &mut App) -> El {
    thinking(
        props.id(),
        props.str("children").map(|doing| doing.to_owned().into()),
        props.str("took").map(|took| took.to_owned().into()),
        props.bool("slow"),
    )
}

/// Thinking as Codex gives it, the stories' `SUMMARY`.
const SUMMARY: &str = "**Checking how the refund router is wrapped**

The charge router wraps its handler in `withPartnerLimit`; the refund router, added later, doesn't.

**Tracing the limiter's bucket to the partner id**

The limiter keys by partner id, so refunds can share the charge bucket without a second budget.";

/// The stories' `useFakeStream`, whose bursts and waits come by chance: the web's capture rolls the middle of each.
const CHARS: usize = 15;
const STEP: u64 = 105;
/// Whole, it folds, and a while later it thinks again: the other thought.
const FOLDS: u64 = 400;
const AGAIN: u64 = 3600;

/// When a story began, and the wait for its next change.
#[derive(Default)]
struct Streamed {
    began: Option<Instant>,
    next: Option<(u64, Task<()>)>,
}

/// `ThinkingThenFolding`: its line says what it is on as it thinks, then how long it thought, and it starts again.
fn thinking_then_folding(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let thought = props.str("source").unwrap_or_default().to_owned();
    let texts = [SUMMARY.to_owned(), thought];
    let whole = |text: &str| (text.chars().count().div_ceil(CHARS) as u64).saturating_sub(1) * STEP;
    let kept = window.use_keyed_state((props.id(), "streamed"), cx, |_, _| {
        Rc::new(RefCell::new(Streamed::default()))
    });
    let state = kept.read(cx).clone();
    let now = cx.background_executor().now();
    let since = *state.borrow_mut().began.get_or_insert(now);
    let run = now.duration_since(since).as_millis() as u64;

    let (mut round, mut from) = (0, 0);
    while run >= from + whole(&texts[round % 2]) + AGAIN {
        from += whole(&texts[round % 2]) + AGAIN;
        round += 1;
    }
    let text = &texts[round % 2];
    let (into, done) = (run - from, whole(text));
    let held = into >= done + FOLDS;
    let wait = match into {
        into if into < done => STEP - into % STEP,
        into if !held => done + FOLDS - into,
        into => done + AGAIN - into,
    };
    let due = run + wait;
    if (state.borrow().next.as_ref()).is_none_or(|(when, _)| *when != due) {
        let task = window.spawn(cx, async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
            cx.update(|window, _| window.refresh()).ok();
        });
        state.borrow_mut().next = Some((due, task));
    }
    let said = (into / STEP + 1) as usize * CHARS;
    let mut reasoning = Reasoning::new((props.id(), format!("round-{round}")))
        .source(text.chars().take(said).collect::<String>())
        .live(!held);
    if held {
        reasoning = reasoning.took("9s");
    }
    reasoning.into_el(window, cx)
}
