//! `thread/Thread/TaskThread.stories.tsx`'s `<PlayedTurn played foldAt />`: a turn as it runs, again and again: its work's
//! header, what it said on the way and does now, and its answer. The export gives it at its first moment; here it goes
//! on from there on the clock. The web's words come with a stall now and then, by chance; here they come evenly.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::foundations::vocabulary::{ToolKind, ToolState};
use althar_kit_reads::markdown::Markdown;
use althar_kit_thread::{
    part::Held,
    reasoning::{Reasoning, thinking},
    tool::{Tool, glyph_of},
    work_line::WorkSaid,
    worked_for::{WorkedFor, work_now},
};
use gpui_kit::{App, SharedString, Task, Window};
use serde::Deserialize;

use crate::tree::Props;

/// The stories' file.
pub const STORIES: &str = "src/thread/Thread/TaskThread.stories.tsx";

/// What the turn goes through, one after another.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Beat {
    Think {
        think: SharedString,
        ms: u64,
    },
    Tool {
        tool: SharedString,
        kind: ToolKind,
        verb: (SharedString, SharedString),
        ms: u64,
    },
    Say {
        say: SharedString,
    },
    Answer {
        answer: SharedString,
    },
    Wait {
        wait: u64,
    },
}

/// So many characters of what is written come each `STEP`, and it stands `WRITTEN` once whole; the turn over, it starts
/// again after `AGAIN`.
const CHARS: usize = 15;
const STEP: u64 = 50;
const WRITTEN: u64 = 500;
const AGAIN: u64 = 4000;

impl Beat {
    /// How long it takes, in ms.
    fn lasts(&self) -> u64 {
        match self {
            Beat::Wait { wait } => *wait,
            Beat::Think { ms, .. } | Beat::Tool { ms, .. } => *ms,
            Beat::Say { say: words } | Beat::Answer { answer: words } => {
                words.chars().count().div_ceil(CHARS) as u64 * STEP + WRITTEN
            }
        }
    }
}

/// `7s`, `2m 5s`.
fn clock(ms: u64) -> String {
    match ms / 1000 {
        all if all < 60 => format!("{all}s"),
        all => format!("{}m {}s", all / 60, all % 60),
    }
}

/// Where the play stands: when it began, and the wait for its next change.
#[derive(Default)]
struct Played {
    began: Option<Instant>,
    next: Option<(u64, Task<()>)>,
}

/// The first `count` characters of `words`.
fn first(words: &SharedString, count: usize) -> SharedString {
    words.chars().take(count).collect::<String>().into()
}

pub fn played_turn(props: &Props, window: &mut Window, cx: &mut App) -> Vec<Held> {
    let beats: Vec<Beat> = props
        .at("played")
        .and_then(|played| played.get("beats"))
        .unwrap_or_default();
    let folds_at_answer = props.str("foldAt") == Some("answer");
    let id = props.id();
    let kept = window.use_keyed_state((id.clone(), "played"), cx, |_, _| {
        Rc::new(RefCell::new(Played::default()))
    });
    let state = kept.read(cx).clone();
    let now = cx.background_executor().now();
    let whole: u64 = beats.iter().map(Beat::lasts).sum::<u64>() + AGAIN;
    let since = *state.borrow_mut().began.get_or_insert(now);
    let run = now.duration_since(since).as_millis() as u64;
    let at_ms = run % whole;

    // The beat it is at, and when it and the first after the wait began.
    let (mut at, mut began, mut worked_from) = (0, 0, None);
    while let Some(beat) = beats.get(at)
        && at_ms >= began + beat.lasts()
    {
        began += beat.lasts();
        at += 1;
        worked_from.get_or_insert(began);
    }
    let current = beats.get(at);
    let into = at_ms - began;
    let chars = (into / STEP) as usize * CHARS;
    let worked = at_ms - worked_from.unwrap_or(at_ms);

    // Its next change: the beat's end, the next words, or the next second of its work.
    let mut wait = match current {
        Some(beat) => beat.lasts() - into,
        None => whole - at_ms,
    };
    if let Some(Beat::Say { say: words } | Beat::Answer { answer: words }) = current
        && chars < words.chars().count()
    {
        wait = wait.min(STEP - into % STEP);
    }
    if worked_from.is_some() {
        wait = wait.min(1000 - worked % 1000);
    }
    let due = run + wait;
    if state
        .borrow()
        .next
        .as_ref()
        .is_none_or(|(when, _)| *when != due)
    {
        let task = window.spawn(cx, async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
            cx.update(|window, _| window.refresh()).ok();
        });
        state.borrow_mut().next = Some((due, task));
    }

    let child = |what: String| (id.clone(), what);
    if let Some(Beat::Wait { .. }) = current {
        return vec![Held::El(thinking(
            child("thinking".into()),
            None,
            None,
            false,
        ))];
    }
    let shown = &beats[..beats.len().min(at + 1)];
    let answering = !matches!(
        current,
        Some(Beat::Think { .. } | Beat::Tool { .. } | Beat::Say { .. } | Beat::Wait { .. })
    );
    let writing = matches!(current, Some(Beat::Say { .. } | Beat::Answer { .. }));
    let live = current.is_some() && !(folds_at_answer && answering);
    // Answering, its work stops where the answer began.
    let took = match live {
        true => worked,
        false => {
            let answer = beats
                .iter()
                .position(|beat| matches!(beat, Beat::Answer { .. }))
                .unwrap_or(beats.len());
            let answer_from: u64 = beats[..answer].iter().map(Beat::lasts).sum();
            answer_from.saturating_sub(worked_from.unwrap_or_default())
        }
    };

    let (mut said, mut trail) = (Vec::new(), Vec::new());
    for (index, beat) in shown.iter().enumerate() {
        let going = index == at;
        match beat {
            Beat::Say { say } if !going => {
                let words = Markdown::new(child(format!("said-{index}")), say.clone());
                said.push(Held::any(words));
                let line = WorkSaid::new(child(format!("say-{index}")), say.clone());
                trail.push(Held::part(line, window, cx));
            }
            Beat::Think { think, ms } => {
                let thought = Reasoning::new(child(format!("think-{index}")))
                    .source(think.clone())
                    .live(going)
                    .took(clock(*ms));
                trail.push(Held::part(thought, window, cx));
            }
            Beat::Tool {
                tool, kind, verb, ..
            } => {
                let (verb, state) = match going {
                    true => (&verb.0, ToolState::Running),
                    false => (&verb.1, ToolState::Done),
                };
                let call = Tool::new(
                    child(format!("tool-{index}")),
                    *kind,
                    verb.clone(),
                    tool.clone(),
                )
                .state(state);
                trail.push(Held::part(call, window, cx));
            }
            _ => {}
        }
    }
    let step = (shown.iter().rev())
        .find(|beat| matches!(beat, Beat::Tool { .. } | Beat::Think { .. }))
        .filter(|_| !writing);
    let doing = match step {
        Some(Beat::Tool {
            tool, kind, verb, ..
        }) => Some(work_now(
            Some(glyph_of(*kind)),
            format!("{} {tool}", verb.0),
        )),
        // The heading it opens with, where it has one.
        Some(Beat::Think { think, .. }) => {
            let heading = think
                .strip_prefix("**")
                .and_then(|it| it.split("**").next());
            Some(work_now(None, heading.unwrap_or("Thinking").to_owned()))
        }
        _ => None,
    };
    let worked = WorkedFor::new(child("worked".into()), clock(took))
        .live(live)
        .said(said)
        .now(doing.map(Held::El))
        .held(trail);
    let mut held = vec![Held::part(worked, window, cx)];
    if let Some(Beat::Say { say }) = current {
        let words = Markdown::new(child(format!("saying-{at}")), first(say, chars)).streaming(true);
        held.push(Held::El(words.into_el(window, cx)));
    }
    if answering && let Some(Beat::Answer { answer }) = beats.last() {
        let words = match current {
            Some(_) => first(answer, chars),
            None => answer.clone(),
        };
        let words = Markdown::new(child("answer".into()), words).streaming(current.is_some());
        held.push(Held::El(words.into_el(window, cx)));
    }
    held
}
