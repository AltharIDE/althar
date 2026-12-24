//! Asides (docs/decisions/tasks.md, "Asides"; the renderer's `features/project/Asides.tsx`): the project's chats, the tasks
//! on Scratch, a pill's menu away over the coordinator's conversation, the open one with an × that clears it. One open
//! shows its own conversation in the coordinator's place, with the composer every task has, its runs over it and its move
//! to the board (Make it a task). Clearing one and making one a task show at once, held over the board in the window's
//! store until what they caused arrives, and one the runtime refuses comes back with a line saying why (`useAsideMoves`).
//! A new one starts as + is pressed, by an id the window makes, so its worktree and its lead get ready while the person
//! writes and its one pill is keyed by that id from the first frame; the coordinator's composer sends its first words to
//! it, which name it. Words the coordinator said, selected, start one about them, its Ask in an aside beside Quote
//! (shared/conversation/QuoteSelected). Make it a task takes the person to the task. One that leaves Scratch by its
//! agent's work flies to its card on the board. The coordinator's conversation keeps a line of either.
//!
//! Here are the rules the file's view model and its views stand on, worked out of what the board says; the hooks
//! (`useAsideMoves`, `useAsides`) and the components (`AsideMoveFailed`, `AsidesPill`, `AsideConversation`,
//! `AsideQuote`, and the flight of a pill to its card) are the view model's and the views'.
//!
//! The hooks, for the view model's author:
//!
//! - `useAsideMoves(board)`: keeps `moving` (the ids being moved, from the press until the store lets it go) and `failed`
//!   (the line over the composer). `clear`/`makeTask` each make a command id and press on the store's card
//!   (`synced.press` with a `card` edit made of [`moved_aside`] and, for a clear, held `until` [`left_scratch`]), send
//!   `MarkTaskDone` or `ShelveTask { shelf: null }`, then read the settled card (`settledCard`) and say [`asides_text`]'s
//!   `still_open` / the refusal where an aside still sits on Scratch; a refusal also calls the caller's `refused`.
//!   `startFailed` and `dismiss` only set `failed`.
//! - `useAsides(..)`: keeps the open pane ([`AsideOpen`]), the id sent (`sent`), what was said while a start is held
//!   (`said`), the ids being said, each start's promise of a thread and the lead it started on, and the lead picked for a
//!   new one. It calls `StartTask { chat: true }` for +, `Send`, `SwitchAgent`, `SetModel`, `SetEffort` and `RenameTask`
//!   for the first words, reads the thread (`prefetchQuery`, `ensureQueryData`, `fetchQuery`), merges the words into the
//!   thread's read and takes them back where sending fails (`mergeItems`, `unsent`), and clears and makes tasks
//!   through `useAsideMoves`.

use std::sync::Arc;

use althar_contract::{
    AttentionRequestKind, BoardSnapshot, BoardTask, CardObject, CheckoutWait, FinderQueryKind,
    HeardBoardCall, PlanStep, SearchDocument, TaskPhase, ThreadItem,
};
use althar_store::wire::{KeptObject, ObjectKind};
use althar_words::{types::AppProjectsAsides, words};
use indexmap::IndexMap;
use jiff::Timestamp;
use serde_json::Value;

use crate::features::board::lanes::Task;
use crate::shared::{composer::history::as_quote, words::ago};

/// The words an aside says.
pub fn asides_text() -> &'static AppProjectsAsides {
    &words().app.projects.asides
}

/// An aside the person moved, before the board says so: cleared, made a task, or, cleared before it began while it waits for
/// its checkout, held on the board, Up next, as the runtime holds it rather than throw it away (DEV-322).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Clear,
    Task,
    Hold,
}

/// An aside a move is made on: as the board has it, or, for the one open that it doesn't have yet, its id and title alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub task_id: String,
    pub title: String,
    pub waits_for_checkout: Option<CheckoutWait>,
}

impl From<&BoardTask> for Moved {
    fn from(task: &BoardTask) -> Moved {
        Moved {
            task_id: task.task_id.clone(),
            title: task.title.clone(),
            waits_for_checkout: task.waits_for_checkout.clone(),
        }
    }
}

/// Whether an aside waits for its checkout before it starts: a card asking about it, or a wait the person chose or Althar
/// keeps.
pub fn waits_to_start(task: &Moved, board: Option<&BoardSnapshot>) -> bool {
    task.waits_for_checkout.is_some()
        || board.is_some_and(|board| {
            board.calls.iter().any(|call| match call {
                HeardBoardCall::BoardCall(call) => {
                    call.task_id.as_deref() == Some(task.task_id.as_str())
                        && call.kind == AttentionRequestKind::Checkout
                }
                _ => false,
            })
        })
}

/// An aside's card as a move shows it: cleared, gone; made a task, on the board as work; held, Up next and off Scratch, its
/// card about its checkout withdrawn with it.
pub fn moved_aside(shown: Move, card: &CardObject) -> Option<CardObject> {
    if shown == Move::Clear {
        return None;
    }
    let Some(task) = &card.task else {
        return Some(card.clone());
    };
    let mut work = task.clone();
    work.scratch = None;
    if shown == Move::Task {
        return Some(CardObject {
            task: Some(work),
            ..card.clone()
        });
    }
    work.phase = TaskPhase::Held;
    work.waits_for_checkout = None;
    Some(CardObject {
        task: Some(work),
        calls: card
            .calls
            .iter()
            .filter(|call| {
                !matches!(call, HeardBoardCall::BoardCall(call) if call.kind == AttentionRequestKind::Checkout)
            })
            .cloned()
            .collect(),
        ..card.clone()
    })
}

/// Where a clear goes, as the workspace says the aside's card: off Scratch, held, or settled; or, where the clear left
/// something of it open, still open. A card the workspace worked out as the clear settled it, before its lead stopped,
/// says it is at work: not there yet.
pub fn left_scratch(card: &KeptObject) -> bool {
    if card.kind() != ObjectKind::Card {
        return true;
    }
    let Some(task) = card.task() else {
        return true;
    };
    task.get("scratch").and_then(Value::as_bool) != Some(true)
        || task.get("phase").and_then(Value::as_str) == Some("settled")
        || task.get("state").and_then(Value::as_str) == Some("open")
}

/// What the coordinator's pane shows: its own conversation, a new aside waiting for its first words (its thread once the
/// runtime has made it), or an aside.
#[derive(Clone, Debug, PartialEq)]
pub enum AsideOpen {
    Coordinator,
    New {
        task_id: String,
        thread_id: Option<String>,
        quote: Option<String>,
    },
    Aside {
        task_id: String,
        thread_id: String,
    },
}

impl AsideOpen {
    /// The open aside's id; none for the coordinator's conversation.
    pub fn task_id(&self) -> Option<&str> {
        match self {
            AsideOpen::Coordinator => None,
            AsideOpen::New { task_id, .. } | AsideOpen::Aside { task_id, .. } => Some(task_id),
        }
    }

    /// Whether it is the aside on `thread`, whose own prompts (a computer-use permission) show where it is open.
    pub fn is_on(&self, thread: &str) -> bool {
        match self {
            AsideOpen::Coordinator => false,
            AsideOpen::New { thread_id, .. } => thread_id.as_deref() == Some(thread),
            AsideOpen::Aside { thread_id, .. } => thread_id == thread,
        }
    }
}

pub const COORDINATOR: AsideOpen = AsideOpen::Coordinator;

/// An aside left untouched this long folds into "N older", which clears them together (docs/open-questions.md).
const OLDER: i64 = 7 * 24 * 60 * 60 * 1000;

/// An aside's pill.
// kit: thread/Aside once the kit is the model's to name
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aside {
    pub id: String,
    pub title: String,
    /// What was last said in it.
    pub said: Option<String>,
    pub running: bool,
}

fn aside_of(task: &BoardTask) -> Aside {
    Aside {
        id: task.task_id.clone(),
        title: task.title.clone(),
        said: task.latest.as_ref().map(|latest| latest.said.clone()),
        // Its lead waiting for the person's first words isn't at work.
        running: task.phase == TaskPhase::Running && task.unsaid != Some(true),
    }
}

/// An aside that opens over the coordinator's conversation: on Scratch and not cleared, whether or not it waits on the
/// person.
pub fn opens_in_place(task: &BoardTask) -> bool {
    task.scratch == Some(true) && task.phase != TaskPhase::Settled
}

/// The asides over the conversation: Scratch's, and the one open where it waits on the person, which the board lists under
/// Needs you rather than on Scratch, so its pill shows while it is open.
pub fn with_open_aside(scratch: &[Task], open: &AsideOpen, tasks: &[Task]) -> Vec<Task> {
    let Some(open_id) = open.task_id() else {
        return scratch.to_vec();
    };
    if scratch.iter().any(|one| one.task_id == open_id) {
        return scratch.to_vec();
    }
    let waiting = tasks
        .iter()
        .find(|one| one.task_id == open_id && opens_in_place(one));
    match waiting {
        None => scratch.to_vec(),
        Some(waiting) => std::iter::once(Arc::clone(waiting))
            .chain(scratch.iter().cloned())
            .collect(),
    }
}

/// What keeps an aside's pill: the one open, the one just started and what it is titled meanwhile.
#[derive(Clone, Debug, Default)]
pub struct Keep<'a> {
    pub open: Option<&'a str>,
    pub first: Option<&'a str>,
    pub title: Option<&'a str>,
}

/// The asides as the pills show them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asides {
    pub recent: Vec<Aside>,
    pub older: Vec<Aside>,
}

/// `Date.parse` of an ISO time, in milliseconds; none where it doesn't read (`NaN`, which is older than nothing).
fn millis(iso: &str) -> Option<i64> {
    iso.parse::<Timestamp>()
        .ok()
        .map(|time| time.as_millisecond())
}

/// The asides, the latest first, and those left a week, apart. The open one always has its pill; one left unsaid shows
/// only while it is open. The one just started (`first`) comes first, under the id it keeps, before the board has it, and
/// after, until the board has its first exchange: however the board's reads land, its one pill never moves or goes.
pub fn asides_of(scratch: &[Task], now: i64, keep: &Keep<'_>) -> Asides {
    let kept = |task: &BoardTask| {
        Some(task.task_id.as_str()) == keep.open || Some(task.task_id.as_str()) == keep.first
    };
    let shown: Vec<&Task> = scratch
        .iter()
        .filter(|task| task.unsaid != Some(true) || kept(task))
        .collect();
    let old = |task: &BoardTask| {
        !kept(task)
            && millis(
                task.latest
                    .as_ref()
                    .map_or(task.created_at.as_str(), |latest| latest.at.as_str()),
            )
            .is_some_and(|at| now - at > OLDER)
    };
    let recent: Vec<Aside> = shown
        .iter()
        .filter(|task| !old(task))
        .map(|task| aside_of(task))
        .collect();
    let ahead = match keep.first {
        None => None,
        Some(first) => {
            let mut one = recent
                .iter()
                .find(|one| one.id == first)
                .cloned()
                .unwrap_or_else(|| Aside {
                    id: first.to_owned(),
                    title: String::new(),
                    ..Aside::default()
                });
            if let Some(title) = keep.title {
                one.title = title.to_owned();
            }
            Some(one)
        }
    };
    Asides {
        recent: ahead
            .into_iter()
            .chain(
                recent
                    .iter()
                    .filter(|one| Some(one.id.as_str()) != keep.first)
                    .cloned(),
            )
            .collect(),
        older: shown
            .iter()
            .filter(|task| old(task))
            .map(|task| aside_of(task))
            .collect(),
    }
}

/// The person's words to start an aside with, under what they quoted of the coordinator, quoted as a composer quotes it.
pub fn aside_words(words: &str, quote: Option<&str>) -> String {
    match quote {
        None => words.to_owned(),
        Some(quote) => format!("{}\n\n{words}", as_quote(quote)),
    }
}

/// Whether two leads are the same agent, model and effort.
pub fn same_lead(a: &PlanStep, b: &PlanStep) -> bool {
    a.agent_id == b.agent_id
        && a.model == b.model
        && a.effort.clone().flatten() == b.effort.clone().flatten()
}

/// What was said in a project's matching conversations, latest first, by the aside's id, or none for the coordinator's.
pub fn passages_of(
    documents: &[SearchDocument],
    project_id: Option<&str>,
) -> IndexMap<Option<String>, Vec<String>> {
    let mut said: Vec<&SearchDocument> = documents
        .iter()
        .filter(|one| {
            one.kind == FinderQueryKind::Said && Some(one.project_id.as_str()) == project_id
        })
        .collect();
    said.sort_by(|a, b| b.changed_at.cmp(&a.changed_at));
    let mut found: IndexMap<Option<String>, Vec<String>> = IndexMap::new();
    for one in said {
        let passages = found.entry(one.task_id.clone()).or_default();
        for text in [&one.title, &one.body] {
            if !text.trim().is_empty() {
                passages.push(text.clone());
            }
        }
    }
    found
}

/// What stands beside an open aside's move to the board: when the person first asked, or that it quotes the coordinator.
/// What they first asked is its request or, started with + or brought in from another agent, its first message.
pub fn note_of(
    request: Option<&str>,
    started_at: Option<&str>,
    items: &[ThreadItem],
    now: Timestamp,
) -> Option<String> {
    let first = items.iter().find_map(|item| match item {
        ThreadItem::UserMessageItem(said) => Some(said),
        _ => None,
    });
    let asked = request.or(first.map(|said| said.content.text.as_str()));
    if asked.is_some_and(|asked| asked.starts_with("> ")) {
        return Some(asides_text().quoting.to_owned());
    }
    let at = first.map(|said| said.created_at.as_str()).or(started_at)?;
    Some(asides_text().asked(&ago(at, now)))
}

/// A quote's words as its few lines over the composer read them: its code's fences, its backticks and its quote marks left
/// out.
pub fn glimpse_of(quote: &str) -> String {
    let is_fence = |line: &str| {
        let rest = line.trim_start_matches('`');
        line.len() - rest.len() >= 3 && rest.chars().all(char::is_whitespace)
    };
    let unquoted = |line: &str| {
        let mut rest = line;
        while let Some(after) = rest.strip_prefix('>') {
            rest = match after.chars().next() {
                Some(next) if next.is_whitespace() => &after[next.len_utf8()..],
                _ => after,
            };
        }
        rest.to_owned()
    };
    quote
        .split('\n')
        .filter(|line| !is_fence(line))
        .map(unquoted)
        .collect::<Vec<_>>()
        .join("\n")
        .replace('`', "")
}
